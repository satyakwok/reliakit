//! Resumable, event-based JSON scanner.
//!
//! Strings and numbers are validated by the same walks `parse` uses, but
//! are reported as opaque tokens and only materialized on request. Keys are
//! decoded eagerly so duplicates can be rejected exactly like `parse`;
//! memory is therefore bounded by `JsonLimits`, not constant.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::error::{JsonError, JsonErrorKind, JsonLimitKind, JsonPathSegment};
use crate::limits::JsonLimits;
use crate::number::JsonNumber;
use crate::parse::{self, Parser};
use crate::value::JsonValue;

/// One step of a streamed JSON document, produced by [`Streamer::next_event`].
///
/// Structural events carry the byte offset of their token in the input.
/// Strings and numbers are validated during the scan and returned as opaque
/// tokens holding their input slices, so nothing is allocated until you call
/// [`Streamer::decode_string`] or [`Streamer::decode_number`]. Object keys
/// are the exception: they are decoded eagerly so duplicate keys can be
/// rejected exactly like [`parse`](crate::parse::parse) does.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonEvent<'a> {
    /// A `[`, with its byte offset.
    ArrayStart(usize),
    /// A `]`, with its byte offset.
    ArrayEnd(usize),
    /// A `{`, with its byte offset.
    ObjectStart(usize),
    /// A `}`, with its byte offset.
    ObjectEnd(usize),
    /// An object key, with escapes already decoded.
    Key(String),
    /// A string value, as an opaque token holding its validated input slice.
    /// Decode it with [`Streamer::decode_string`].
    String(StringToken<'a>),
    /// A number value, as an opaque token holding its validated input slice. Decode it with
    /// [`Streamer::decode_number`].
    Number(NumberToken<'a>),
    /// A `true` or `false` literal.
    Bool(bool),
    /// A `null` literal.
    Null,
    /// The document is complete and only whitespace remains. Calling
    /// [`Streamer::next_event`] again keeps returning `Eof`.
    Eof,
}

/// An opaque, validated JSON string token borrowed from the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StringToken<'a> {
    raw: &'a [u8],
    start: usize,
}

impl<'a> StringToken<'a> {
    /// Byte range of this string token (including both quotes) in the input.
    #[inline]
    pub fn span(&self) -> Range<usize> {
        self.start..self.start + self.raw.len()
    }
}

/// An opaque, validated JSON number token borrowed from the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumberToken<'a> {
    raw: &'a str,
    start: usize,
}

impl<'a> NumberToken<'a> {
    /// Byte range of this number token in the input.
    #[inline]
    pub fn span(&self) -> Range<usize> {
        self.start..self.start + self.raw.len()
    }
}

enum Container {
    Obj,
    Arr,
}

#[derive(PartialEq, Debug)]
enum State {
    ExpectValue,        // root · after : · after , in arr
    AfterArrOpen,       // value-start  or  ]
    AfterObjOpen,       // "  or  }
    AfterObjComma,      // "  only
    AfterKey,           // :  only
    AfterObjValue,      // ,  or  }
    AfterArrValue,      // ,  or  ]
    Done,               // EOF only
    Invalid(JsonError), // invalid json
}

enum Expecting {
    Value,           // "  {  [  -0-9  t  f  n
    ValueOrArrClose, // value-start  or  ]
    KeyOrObjClose,   // "  or  }
    Key,             // "
    Colon,           // :
    CommaOrObjClose, // ,  or  }
    CommaOrArrClose, // ,  or  ]
    Eof,             // (no byte is legal; EOF only)
    None,            // expecting nothing on invallid state
}

impl From<&State> for Expecting {
    fn from(s: &State) -> Self {
        match s {
            State::ExpectValue => Expecting::Value,
            State::AfterArrOpen => Expecting::ValueOrArrClose,
            State::AfterObjOpen => Expecting::KeyOrObjClose,
            State::AfterObjComma => Expecting::Key,
            State::AfterKey => Expecting::Colon,
            State::AfterObjValue => Expecting::CommaOrObjClose,
            State::AfterArrValue => Expecting::CommaOrArrClose,
            State::Done => Expecting::Eof,
            State::Invalid(_err) => Expecting::None,
        }
    }
}

impl Expecting {
    /// Cheap precheck: is `b` in the legal set for this expectation?
    /// `false` means the byte is a grammar error.
    fn expected(self, b: &u8) -> bool {
        use Expecting::*;
        match self {
            Value => matches!(
                b,
                b'"' | b'{' | b'[' | b'-' | b'0'..=b'9' | b't' | b'f' | b'n'
            ),
            ValueOrArrClose => {
                matches!(
                    b,
                    b'"' | b'{' | b'[' | b'-' | b'0'..=b'9' | b't' | b'f' | b'n' | b']'
                )
            }
            KeyOrObjClose => matches!(b, b'"' | b'}'),
            Key => *b == b'"',
            Colon => *b == b':',
            CommaOrObjClose => matches!(b, b',' | b'}'),
            CommaOrArrClose => matches!(b, b',' | b']'),
            Eof | None => false,
        }
    }
}

/// Pull-based streaming JSON parser that yields [`JsonEvent`] values incrementally.
///
/// `Streamer` validates input against [`JsonLimits`] and matches
/// [`parse`](crate::parse::parse) error behavior, positions, and limit checks
/// while advancing event by event via [`Streamer::next_event`].
pub struct Streamer<'a> {
    parser: Parser<'a>,
    seen_keys: Vec<BTreeSet<String>>,
    /// The key whose value has not started yet. It becomes a path segment
    /// when the value starts, the same point at which `parse` records it.
    pending_key: Option<String>,
    state: State,
    /// Open containers. The count is only used for arrays (items so far).
    containers: Vec<(Container, usize)>,
}

impl<'a> Streamer<'a> {
    /// Creates a streamer over `input`. Runs the same whole-input checks as
    /// `parse` (size limit, UTF-8, no BOM) up front.
    ///
    /// # Errors
    ///
    /// Returns a [`JsonError`] if `input` fails upfront validation (such as
    /// size limits, invalid UTF-8, or a leading BOM).
    pub fn new(input: &'a [u8], limits: JsonLimits) -> Result<Self, JsonError> {
        parse::validate_input(input, &limits)?;
        Ok(Self {
            parser: Parser::new(input, limits),
            seen_keys: Vec::new(),
            pending_key: None,
            containers: Vec::new(),
            state: State::ExpectValue,
        })
    }

    /// Decodes a validated token from [`JsonEvent::String`].
    pub fn decode_string(&self, token: StringToken<'_>) -> String {
        parse::decode_string(token.raw)
    }

    /// Decodes a validated token from [`JsonEvent::Number`].
    pub fn decode_number(&self, token: NumberToken<'_>) -> JsonNumber {
        parse::decode_number(token.raw)
    }

    #[inline]
    fn is_event_byte(&self, b: &u8) -> bool {
        matches!(
            b,
            b'"' | b'{' | b'}' | b'[' | b']' | b'-' | b'0'..=b'9' | b't' | b'f' | b'n'
        )
    }

    #[inline]
    fn handle_eof(&self) -> Result<JsonEvent<'a>, JsonError> {
        if self.state == State::Done {
            Ok(JsonEvent::Eof)
        } else {
            // Out of bytes but the document isn't finished.
            Err(self.parser.error(JsonErrorKind::UnexpectedEof))
        }
    }

    #[inline]
    fn handle_invalid_byte(&self) -> JsonError {
        if self.state == State::Done {
            // The document is complete but more bytes follow.
            self.parser.error(JsonErrorKind::TrailingData)
        } else {
            // The byte breaks the grammar for the current state.
            self.parser.error(JsonErrorKind::UnexpectedByte)
        }
    }

    /// True when the next token is a value. `parse` counts a value (array
    /// items, then total nodes) before it looks at the value's first byte, so
    /// the streamer has to count at the same point.
    fn at_value_start(&self) -> bool {
        match self.state {
            State::ExpectValue => true,
            State::AfterArrOpen => self.parser.peek() != Some(b']'),
            _ => false,
        }
    }

    /// Runs at the first byte of every value, in the same order as
    /// `parse`: array item limit, then the path segment of the value, then
    /// total nodes. Counts the value.
    fn begin_value(&mut self) -> Result<(), JsonError> {
        match self.containers.last() {
            Some((Container::Arr, items)) => {
                if *items >= self.parser.limits().max_array_items() {
                    return Err(self.parser.limit(JsonLimitKind::ArrayItems));
                }
                self.parser.push_path(JsonPathSegment::Index(*items));
            }
            Some((Container::Obj, _)) => {
                let key = self.pending_key.take().unwrap_or_default();
                self.parser.push_path(JsonPathSegment::Key(key));
            }
            // The root value has no segment.
            None => {}
        }
        self.parser.add_node();
        if self.parser.nodes() > self.parser.limits().max_total_nodes() {
            return Err(self.parser.limit(JsonLimitKind::TotalNodes));
        }
        if let Some((Container::Arr, items)) = self.containers.last_mut() {
            *items += 1;
        }
        Ok(())
    }

    /// Runs after a value is complete; the parent container decides what
    /// may follow.
    fn finish_value(&mut self) {
        // Leave the segment pushed by `begin_value`. The root pushed none,
        // and popping an empty path does nothing.
        self.parser.pop_path();
        self.state = match self.containers.last() {
            Some((Container::Obj, _)) => State::AfterObjValue,
            Some((Container::Arr, _)) => State::AfterArrValue,
            None => State::Done,
        };
    }

    /// Returns the next event, or an error if the input is not valid JSON.
    ///
    /// Each call scans just far enough to produce one event, skipping
    /// whitespace and the `,` and `:` separators, which have no event of
    /// their own. Validation matches [`parse`](crate::parse::parse) exactly:
    /// the same errors, at the same offset, line, column and path, and under the
    /// same [`JsonLimits`]. Limits that accumulate across the document (total
    /// nodes, total decoded string bytes) are enforced here, during the scan,
    /// so they trip even if you never decode a string or number.
    ///
    /// Once the root value is complete this returns [`JsonEvent::Eof`], and
    /// keeps returning it on further calls. If the input continues after the
    /// root value, it returns a `TrailingData` error instead.
    ///
    /// # Errors
    ///
    /// Returns a [`JsonError`] on malformed input, truncated input, or an
    /// exceeded limit. Once an error is returned, the streamer latches into
    /// a failed state and subsequent calls to `next_event` return the same
    /// error.
    pub fn next_event(&mut self) -> Result<JsonEvent<'a>, JsonError> {
        if let State::Invalid(err) = &self.state {
            return Err(err.clone());
        }
        self.get_next_event().inspect_err(|err| {
            self.state = State::Invalid(err.clone());
        })
    }

    /// Advances the scanner by one event without latching errors.
    fn get_next_event(&mut self) -> Result<JsonEvent<'a>, JsonError> {
        let byte = loop {
            self.parser.skip_ws();

            if self.at_value_start() {
                self.begin_value()?;
            }

            let Some(byte) = self.parser.peek() else {
                return self.handle_eof();
            };

            if !Expecting::from(&self.state).expected(&byte) {
                return Err(self.handle_invalid_byte());
            }

            if self.is_event_byte(&byte) {
                break byte;
            }
            self.state = match (&self.state, byte) {
                (State::AfterObjValue, b',') => State::AfterObjComma,
                (State::AfterArrValue, b',') | (State::AfterKey, b':') => State::ExpectValue,
                _ => return Err(self.handle_invalid_byte()),
            };
            self.parser.bump();
        };

        match byte {
            b'{' => self.on_object_start(),
            b'[' => self.on_array_start(),
            b'}' => self.on_object_end(),
            b']' => self.on_array_end(),
            b'"' if self.state == State::AfterObjComma || self.state == State::AfterObjOpen => {
                self.on_key()
            }
            b'"' => self.on_string_value(),
            b't' => self.on_literal_value(b"true", JsonEvent::Bool(true)),
            b'f' => self.on_literal_value(b"false", JsonEvent::Bool(false)),
            b'n' => self.on_literal_value(b"null", JsonEvent::Null),
            b'-' | b'0'..=b'9' => self.on_number_value(),
            _ => Err(self.handle_invalid_byte()),
        }
    }

    fn on_array_start(&mut self) -> Result<JsonEvent<'a>, JsonError> {
        let pos = self.parser.position();
        if self.containers.len() + 1 > self.parser.limits().max_depth() {
            return Err(self.parser.limit(JsonLimitKind::Depth));
        }
        self.parser.bump();
        self.containers.push((Container::Arr, 0));
        self.state = State::AfterArrOpen;
        Ok(JsonEvent::ArrayStart(pos))
    }

    fn on_array_end(&mut self) -> Result<JsonEvent<'a>, JsonError> {
        let pos = self.parser.position();
        self.parser.bump();
        self.containers.pop();
        self.finish_value();
        Ok(JsonEvent::ArrayEnd(pos))
    }

    fn on_object_start(&mut self) -> Result<JsonEvent<'a>, JsonError> {
        let pos = self.parser.position();
        if self.containers.len() + 1 > self.parser.limits().max_depth() {
            return Err(self.parser.limit(JsonLimitKind::Depth));
        }
        self.parser.bump();
        self.containers.push((Container::Obj, 0));
        self.seen_keys.push(BTreeSet::new());
        self.state = State::AfterObjOpen;
        Ok(JsonEvent::ObjectStart(pos))
    }

    fn on_object_end(&mut self) -> Result<JsonEvent<'a>, JsonError> {
        let pos = self.parser.position();
        self.parser.bump();
        self.containers.pop();
        self.seen_keys.pop();
        self.finish_value();
        Ok(JsonEvent::ObjectEnd(pos))
    }

    fn on_key(&mut self) -> Result<JsonEvent<'a>, JsonError> {
        let pos = self.parser.position();
        let line = self.parser.line();
        let column = self.parser.column();

        let key = self.parser.parse_string(
            self.parser.limits().max_key_bytes(),
            JsonLimitKind::KeyBytes,
        )?;

        // A key is only read inside an object, which always has a key set.
        // Report a broken invariant as an error, never as a panic.
        let Some(seen) = self.seen_keys.last_mut() else {
            return Err(self.parser.error(JsonErrorKind::UnexpectedByte));
        };
        if !seen.insert(key.clone()) {
            return Err(self
                .parser
                .error_at(JsonErrorKind::DuplicateKey, pos, line, column));
        }
        if seen.len() > self.parser.limits().max_object_members() {
            return Err(self.parser.limit(JsonLimitKind::ObjectMembers));
        }

        self.pending_key = Some(key.clone());
        self.state = State::AfterKey;
        Ok(JsonEvent::Key(key))
    }

    fn on_literal_value(
        &mut self,
        word: &[u8],
        event: JsonEvent<'a>,
    ) -> Result<JsonEvent<'a>, JsonError> {
        // Only the validation matters here; the returned value is unused.
        self.parser.parse_literal(word, JsonValue::Null)?;
        self.finish_value();
        Ok(event)
    }

    fn on_string_value(&mut self) -> Result<JsonEvent<'a>, JsonError> {
        let span = self.parser.scan_string(
            self.parser.limits().max_string_bytes(),
            JsonLimitKind::StringBytes,
        )?;
        let start = span.start;
        let raw = &self.parser.input()[span];
        self.finish_value();
        Ok(JsonEvent::String(StringToken { raw, start }))
    }

    fn on_number_value(&mut self) -> Result<JsonEvent<'a>, JsonError> {
        let span = self.parser.scan_number()?;
        let start = span.start;
        // The whole input was checked as UTF-8 up front and a number is
        // ASCII, so this cannot fail. It is still an error, never a panic.
        let raw = core::str::from_utf8(&self.parser.input()[span])
            .map_err(|_| self.parser.error(JsonErrorKind::InvalidUtf8))?;
        self.finish_value();
        Ok(JsonEvent::Number(NumberToken { raw, start }))
    }
}

#[cfg(test)]
mod state_machine_tests {
    use super::*;

    fn check_stream(input: &[u8]) -> Streamer<'_> {
        Streamer::new(input, JsonLimits::default()).expect("valid input")
    }

    /// Pulls events until Eof or the first error; returns the event count.
    fn drain(input: &[u8]) -> Result<usize, JsonError> {
        let mut s = check_stream(input);
        let mut n = 0;
        loop {
            match s.next_event()? {
                JsonEvent::Eof => return Ok(n),
                _ => n += 1,
            }
        }
    }

    /// The path of the first error, in `$.key[index]` form.
    fn error_path(input: &[u8]) -> String {
        let err = drain(input).expect_err("input must be rejected");
        let parsed = crate::parse::parse(input).expect_err("parse must reject it too");
        assert_eq!(err, parsed, "streamer and parse disagree");
        alloc::format!("{}", err.path().expect("streamer errors carry a path"))
    }

    #[test]
    fn errors_carry_the_path_of_the_value_being_read() {
        // Root level: an empty path.
        assert_eq!(error_path(b"x"), "$");
        assert_eq!(error_path(b"[1] 2"), "$");
        // Array items are indexed from the value's first byte on.
        assert_eq!(error_path(b"[x"), "$[0]");
        assert_eq!(error_path(b"[1, 2, x]"), "$[2]");
        assert_eq!(error_path(b"[1,"), "$[1]");
        assert_eq!(error_path(b"[1,]"), "$[1]");
        // Between items the path is the array itself.
        assert_eq!(error_path(b"[1 2]"), "$");
        assert_eq!(error_path(b"[[1] x]"), "$");
        // A key joins the path once its value starts, not before.
        assert_eq!(error_path(br#"{"a" 1}"#), "$");
        assert_eq!(error_path(br#"{"a":"#), "$.a");
        assert_eq!(error_path(br#"{"a": x}"#), "$.a");
        assert_eq!(error_path(br#"{"a": 1 x}"#), "$");
        assert_eq!(error_path(br#"{"a": 1, "a": 2}"#), "$");
        assert_eq!(error_path(br#"{"a": 1, "b": tru}"#), "$.b");
        // Nested values, and siblings after a closed container.
        assert_eq!(
            error_path(br#"{"a": [1, {"b": [true, x]}]}"#),
            "$.a[1].b[1]"
        );
        assert_eq!(error_path(br#"{"a": [1, {"b": []}, x]}"#), "$.a[2]");
        assert_eq!(
            error_path(br#"{"a": {"b": {}}, "c": [[], [x]]}"#),
            "$.c[1][0]"
        );
        assert_eq!(error_path(br#"[{"a": 1}, {"b": "\q"}]"#), "$[1].b");
    }

    #[test]
    fn limit_errors_carry_the_same_path_as_parse() {
        let limits = JsonLimits::default()
            .with_max_depth(2)
            .with_max_array_items(2)
            .with_max_total_nodes(6);
        let path = |input: &[u8]| {
            let mut s = Streamer::new(input, limits).unwrap();
            let err = loop {
                match s.next_event() {
                    Ok(JsonEvent::Eof) => panic!("input must be rejected"),
                    Ok(_) => {}
                    Err(err) => break err,
                }
            };
            assert_eq!(
                err,
                crate::parse::parse_with_limits(input, limits).unwrap_err()
            );
            alloc::format!("{}", err.path().unwrap())
        };
        // The item limit is checked before the item gets its index.
        assert_eq!(path(b"[1, 2, 3]"), "$");
        assert_eq!(path(br#"{"a": [1, 2, 3]}"#), "$.a");
        // Depth and node limits are checked on the value itself.
        assert_eq!(path(b"[[[1]]]"), "$[0][0]");
        assert_eq!(path(br#"[{"a": {}}]"#), "$[0].a");
        assert_eq!(path(br#"{"a": 1, "b": 2, "c": [1, 2], "d": 3}"#), "$.d");
    }

    #[test]
    fn test_empty_array() {
        let mut s = check_stream(b"[]");
        assert!(matches!(s.next_event(), Ok(JsonEvent::ArrayStart(0))));
        assert!(matches!(s.next_event(), Ok(JsonEvent::ArrayEnd(1))));
        assert!(matches!(s.next_event(), Ok(JsonEvent::Eof)));
    }

    #[test]
    fn test_empty_object() {
        let mut s = check_stream(b"{}");
        assert!(matches!(s.next_event(), Ok(JsonEvent::ObjectStart(0))));
        assert!(matches!(s.next_event(), Ok(JsonEvent::ObjectEnd(1))));
        assert!(matches!(s.next_event(), Ok(JsonEvent::Eof)));
    }

    #[test]
    fn test_whitespace_handling() {
        // Positions must stay correct across skipped whitespace.
        let mut s = check_stream(b"  [  ]  ");
        assert!(matches!(s.next_event(), Ok(JsonEvent::ArrayStart(2))));
        assert!(matches!(s.next_event(), Ok(JsonEvent::ArrayEnd(5))));
        assert!(matches!(s.next_event(), Ok(JsonEvent::Eof)));
    }

    #[test]
    fn test_nested_structural_containers() {
        let mut s = check_stream(b"[ {} ]");
        assert!(matches!(s.next_event(), Ok(JsonEvent::ArrayStart(0))));
        assert!(matches!(s.next_event(), Ok(JsonEvent::ObjectStart(2))));
        assert!(matches!(s.next_event(), Ok(JsonEvent::ObjectEnd(3))));
        assert!(matches!(s.next_event(), Ok(JsonEvent::ArrayEnd(5))));
    }

    #[test]
    fn test_multiple_sibling_containers() {
        let mut s = check_stream(b"[[],[]]");
        assert!(matches!(s.next_event(), Ok(JsonEvent::ArrayStart(0))));
        assert!(matches!(s.next_event(), Ok(JsonEvent::ArrayStart(1))));
        assert!(matches!(s.next_event(), Ok(JsonEvent::ArrayEnd(2))));
        // The comma is consumed silently: AfterArrValue -> ExpectValue.
        assert!(matches!(s.next_event(), Ok(JsonEvent::ArrayStart(4))));
        assert!(matches!(s.next_event(), Ok(JsonEvent::ArrayEnd(5))));
        assert!(matches!(s.next_event(), Ok(JsonEvent::ArrayEnd(6))));
        assert!(matches!(s.next_event(), Ok(JsonEvent::Eof)));
    }

    #[test]
    fn test_deeply_nested_arrays() {
        let mut s = check_stream(b"[[[[[]]]]]");
        for pos in 0..5 {
            assert!(matches!(s.next_event(), Ok(JsonEvent::ArrayStart(p)) if p == pos));
        }
        for pos in 5..10 {
            assert!(matches!(s.next_event(), Ok(JsonEvent::ArrayEnd(p)) if p == pos));
        }
        assert!(matches!(s.next_event(), Ok(JsonEvent::Eof)));
    }

    #[test]
    fn test_primitive_inside_array() {
        let mut s = check_stream(b"[1]");
        assert!(matches!(s.next_event(), Ok(JsonEvent::ArrayStart(0))));
        let JsonEvent::Number(token) = s.next_event().unwrap() else {
            panic!("expected number token");
        };
        assert_eq!(token.span(), 1..2);
        assert!(matches!(s.next_event(), Ok(JsonEvent::ArrayEnd(2))));
        assert!(matches!(s.next_event(), Ok(JsonEvent::Eof)));
    }

    #[test]
    fn test_state_transitions() {
        let mut s = check_stream(br#"{"a":1}"#);
        assert_eq!(s.state, State::ExpectValue);

        assert!(matches!(s.next_event(), Ok(JsonEvent::ObjectStart(0))));
        assert_eq!(s.state, State::AfterObjOpen);

        assert_eq!(s.next_event().unwrap(), JsonEvent::Key("a".into()));
        assert_eq!(s.state, State::AfterKey);

        // `:` is consumed silently while looking for the value.
        let JsonEvent::Number(token) = s.next_event().unwrap() else {
            panic!("expected number token");
        };
        assert_eq!(token.span(), 5..6);
        assert_eq!(s.state, State::AfterObjValue);

        assert!(matches!(s.next_event(), Ok(JsonEvent::ObjectEnd(6))));
        assert_eq!(s.state, State::Done);
    }

    #[test]
    fn test_invalid_comma_placement() {
        let mut s = check_stream(b"[ , ]");
        assert!(s.next_event().is_ok());
        let err = s.next_event().unwrap_err();
        assert_eq!(*err.kind(), JsonErrorKind::UnexpectedByte);
    }

    #[test]
    fn test_nested_trailing_comma_error() {
        let mut s = check_stream(b"[[[]      ,    ]]");
        assert!(s.next_event().is_ok()); // outer [
        assert!(s.next_event().is_ok()); // middle [
        assert!(s.next_event().is_ok()); // inner [
        assert!(s.next_event().is_ok()); // inner ]
        // After the comma the state is ExpectValue, which does not allow `]`.
        let err = s.next_event().unwrap_err();
        assert_eq!(*err.kind(), JsonErrorKind::UnexpectedByte);
    }

    #[test]
    fn test_accepts_well_formed_structure() {
        let cases: &[(&[u8], usize)] = &[
            (b"[]", 2),
            (b"{}", 2),
            (b"[ {} ]", 4),
            (b"[1,2]", 4),
            (b"1", 1),
            (br#"{"a":[true,null]}"#, 7),
        ];
        for (input, events) in cases {
            assert_eq!(drain(input).unwrap(), *events, "input {input:?}");
        }
    }

    #[test]
    fn test_rejects_malformed_structure() {
        use JsonErrorKind::*;
        let cases: &[(&[u8], JsonErrorKind)] = &[
            (b"", UnexpectedEof),
            (b"[", UnexpectedEof),
            (b"[1", UnexpectedEof),
            (br#"{"a":"#, UnexpectedEof),
            (b"]", UnexpectedByte),
            (b"}", UnexpectedByte),
            (b"[1,]", UnexpectedByte),
            (br#"{"a":1,}"#, UnexpectedByte),
            (b"{1:2}", UnexpectedByte),
            (br#"{"a" 1}"#, UnexpectedByte),
            (b"[1 2]", UnexpectedByte),
            (b"[] x", TrailingData),
            (b"1 2", TrailingData),
        ];
        for (input, expected) in cases {
            let err = drain(input).unwrap_err();
            assert_eq!(err.kind(), expected, "input {input:?}");
        }
    }

    #[test]
    fn test_max_depth_fail() {
        let limits = JsonLimits::default().with_max_depth(2);
        let mut s = Streamer::new(b"[[[1]]]", limits).unwrap();
        assert!(s.next_event().is_ok()); // [
        assert!(s.next_event().is_ok()); // [
        let err = s.next_event().unwrap_err();
        assert_eq!(
            *err.kind(),
            JsonErrorKind::LimitExceeded(JsonLimitKind::Depth)
        );
        // Same offset `parse` reports: at the offending `[`.
        assert_eq!(err.offset(), 2);
    }

    #[test]
    fn test_new_rejects_invalid_input_up_front() {
        assert!(Streamer::new(&[0xff], JsonLimits::default()).is_err());
        assert!(Streamer::new(&[0xEF, 0xBB, 0xBF, b'1'], JsonLimits::default()).is_err());
    }

    #[test]
    fn test_error_is_sticky() {
        // Without latching, the first call fails at `' '` (offset 3) after
        // consuming `"tru"`, and a second call would skip whitespace and
        // mistakenly yield `Ok(JsonEvent::Number(4..5))`.
        let mut s = check_stream(b"tru 1");

        let err1 = s.next_event().unwrap_err();
        assert_eq!(*err1.kind(), JsonErrorKind::UnexpectedByte);
        assert_eq!(err1.offset(), 3);

        let err2 = s.next_event().unwrap_err();
        assert_eq!(err2.kind(), err1.kind());
        assert_eq!(err2.offset(), err1.offset());
        assert_eq!(err2.line(), err1.line());
        assert_eq!(err2.column(), err1.column());
    }

    #[test]
    fn test_token_spans_and_decoding() {
        let mut s =
            Streamer::new(br#"["h\u00e9llo", -12.5e+3]"#, JsonLimits::permissive()).unwrap();
        assert!(matches!(s.next_event(), Ok(JsonEvent::ArrayStart(_))));

        let JsonEvent::String(string_token) = s.next_event().unwrap() else {
            panic!("expected string token");
        };
        assert_eq!(string_token.span(), 1..13);
        assert_eq!(s.decode_string(string_token), "héllo");

        let JsonEvent::Number(number_token) = s.next_event().unwrap() else {
            panic!("expected number token");
        };
        assert_eq!(number_token.span(), 15..23);
        assert_eq!(s.decode_number(number_token).as_str(), "-12.5e+3");
    }

    #[test]
    fn test_tokens_decode_with_another_streamer() {
        let mut original =
            Streamer::new(br#"["h\u00e9llo", -12.5e+3]"#, JsonLimits::permissive()).unwrap();
        assert!(matches!(
            original.next_event(),
            Ok(JsonEvent::ArrayStart(_))
        ));
        let JsonEvent::String(string_token) = original.next_event().unwrap() else {
            panic!("expected string token");
        };
        let JsonEvent::Number(number_token) = original.next_event().unwrap() else {
            panic!("expected number token");
        };

        let other_limits = JsonLimits::new().with_max_string_bytes(1);
        let other = Streamer::new(b"0", other_limits).unwrap();
        assert_eq!(other.decode_string(string_token), "héllo");
        assert_eq!(other.decode_number(number_token).as_str(), "-12.5e+3");
    }
}

#[cfg(test)]
mod differential_tests;
