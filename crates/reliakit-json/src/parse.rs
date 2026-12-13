//! Strict, bounded JSON parser.

use alloc::collections::BTreeSet;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::ops::Range;

use crate::error::{JsonError, JsonErrorKind, JsonLimitKind, JsonPath, JsonPathSegment};
use crate::limits::JsonLimits;
use crate::number::{JsonNumber, is_valid_json_number};
use crate::value::{JsonObject, JsonValue};

/// Parses a JSON value from UTF-8 bytes using the default
/// [`JsonLimits`].
pub fn parse(input: &[u8]) -> Result<JsonValue, JsonError> {
    parse_with_limits(input, JsonLimits::new())
}

/// Parses a JSON value from a `&str` using the default [`JsonLimits`].
pub fn parse_str(input: &str) -> Result<JsonValue, JsonError> {
    parse_with_limits(input.as_bytes(), JsonLimits::new())
}

/// Parses a JSON value from UTF-8 bytes with explicit [`JsonLimits`].
pub fn parse_with_limits(input: &[u8], limits: JsonLimits) -> Result<JsonValue, JsonError> {
    validate_input(input, &limits)?;

    let mut parser = Parser::new(input, limits);
    parser.skip_ws();
    let value = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos != parser.input.len() {
        return Err(parser.error(JsonErrorKind::TrailingData));
    }
    Ok(value)
}

/// Whole-input checks shared by `parse` and the streamer: size limit,
/// UTF-8 validity and no leading byte-order mark. The `Parser` assumes
/// its input already passed these.
pub(super) fn validate_input(input: &[u8], limits: &JsonLimits) -> Result<(), JsonError> {
    if input.len() > limits.max_input_bytes() {
        return Err(JsonError::new(
            JsonErrorKind::LimitExceeded(JsonLimitKind::InputBytes),
            0,
            1,
            1,
        )
        .with_path(JsonPath::default()));
    }

    if let Err(e) = core::str::from_utf8(input) {
        let offset = e.valid_up_to();
        let (line, column) = line_column(input, offset);
        return Err(
            JsonError::new(JsonErrorKind::InvalidUtf8, offset, line, column)
                .with_path(JsonPath::default()),
        );
    }

    // Reject a leading UTF-8 byte-order mark (valid UTF-8, but not valid JSON).
    if input.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Err(
            JsonError::new(JsonErrorKind::InvalidUtf8, 0, 1, 1).with_path(JsonPath::default())
        );
    }

    Ok(())
}

fn line_column(input: &[u8], offset: usize) -> (usize, usize) {
    let mut line = 1;
    let mut column = 1;
    for &b in &input[..offset.min(input.len())] {
        if b == b'\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}

pub(super) struct Parser<'a> {
    input: &'a [u8],
    pos: usize,
    line: usize,
    column: usize,
    limits: JsonLimits,
    nodes: usize,
    decoded_string_bytes: usize,
    path: Vec<JsonPathSegment>,
}

impl<'a> Parser<'a> {
    pub(super) fn new(input: &'a [u8], limits: JsonLimits) -> Self {
        Self {
            input,
            pos: 0,
            line: 1,
            column: 1,
            limits,
            nodes: 0,
            decoded_string_bytes: 0,
            path: Vec::new(),
        }
    }

    pub(super) fn position(&self) -> usize {
        self.pos
    }

    pub(super) fn line(&self) -> usize {
        self.line
    }

    pub(super) fn column(&self) -> usize {
        self.column
    }

    pub(super) fn input(&self) -> &'a [u8] {
        self.input
    }

    pub(super) fn limits(&self) -> &JsonLimits {
        &self.limits
    }

    pub(super) fn nodes(&self) -> usize {
        self.nodes
    }

    pub(super) fn add_node(&mut self) {
        self.nodes = self.nodes.saturating_add(1);
    }

    /// Enters a child value: errors raised until the matching
    /// [`pop_path`](Self::pop_path) report this segment in their path.
    pub(super) fn push_path(&mut self, segment: JsonPathSegment) {
        self.path.push(segment);
    }

    /// Leaves the child value entered by the last
    /// [`push_path`](Self::push_path). Does nothing at the root.
    pub(super) fn pop_path(&mut self) {
        self.path.pop();
    }

    pub(super) fn peek(&self) -> Option<u8> {
        self.input.get(self.pos).copied()
    }

    pub(super) fn bump(&mut self) -> u8 {
        let b = self.input[self.pos];
        self.pos += 1;
        if b == b'\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        b
    }

    /// Skips `n` bytes that hold no newline.
    fn advance(&mut self, n: usize) {
        self.pos += n;
        self.column += n;
    }

    pub(super) fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\n' | b'\r') {
                self.bump();
            } else {
                break;
            }
        }
    }

    pub(super) fn error(&self, kind: JsonErrorKind) -> JsonError {
        JsonError::new(kind, self.pos, self.line, self.column)
            .with_path(JsonPath::from_segments(self.path.clone()))
    }

    pub(super) fn error_at(
        &self,
        kind: JsonErrorKind,
        pos: usize,
        line: usize,
        column: usize,
    ) -> JsonError {
        JsonError::new(kind, pos, line, column)
            .with_path(JsonPath::from_segments(self.path.clone()))
    }

    pub(super) fn limit(&self, kind: JsonLimitKind) -> JsonError {
        self.error(JsonErrorKind::LimitExceeded(kind))
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        self.nodes += 1;
        if self.nodes > self.limits.max_total_nodes() {
            return Err(self.limit(JsonLimitKind::TotalNodes));
        }
        match self.peek() {
            Some(b'{') => {
                let d = depth + 1;
                if d > self.limits.max_depth() {
                    return Err(self.limit(JsonLimitKind::Depth));
                }
                self.parse_object(d)
            }
            Some(b'[') => {
                let d = depth + 1;
                if d > self.limits.max_depth() {
                    return Err(self.limit(JsonLimitKind::Depth));
                }
                self.parse_array(d)
            }
            Some(b'"') => {
                let s =
                    self.parse_string(self.limits.max_string_bytes(), JsonLimitKind::StringBytes)?;
                Ok(JsonValue::String(s))
            }
            Some(b't') => self.parse_literal(b"true", JsonValue::Bool(true)),
            Some(b'f') => self.parse_literal(b"false", JsonValue::Bool(false)),
            Some(b'n') => self.parse_literal(b"null", JsonValue::Null),
            Some(b'-') | Some(b'0'..=b'9') => self.parse_number(),
            Some(_) => Err(self.error(JsonErrorKind::UnexpectedByte)),
            None => Err(self.error(JsonErrorKind::UnexpectedEof)),
        }
    }

    pub(super) fn parse_literal(
        &mut self,
        word: &[u8],
        value: JsonValue,
    ) -> Result<JsonValue, JsonError> {
        for &expected in word {
            match self.peek() {
                Some(b) if b == expected => {
                    self.bump();
                }
                Some(_) => return Err(self.error(JsonErrorKind::UnexpectedByte)),
                None => return Err(self.error(JsonErrorKind::UnexpectedEof)),
            }
        }
        Ok(value)
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        self.bump(); // consume '{'
        let mut object = JsonObject::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();

        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.bump();
            return Ok(JsonValue::Object(object));
        }

        loop {
            self.skip_ws();
            // A key must come next.
            if self.peek() != Some(b'"') {
                return match self.peek() {
                    None => Err(self.error(JsonErrorKind::UnexpectedEof)),
                    _ => Err(self.error(JsonErrorKind::UnexpectedByte)),
                };
            }

            let key_pos = self.pos;
            let key_line = self.line;
            let key_column = self.column;
            let key = self.parse_string(self.limits.max_key_bytes(), JsonLimitKind::KeyBytes)?;

            if !seen.insert(key.clone()) {
                return Err(self.error_at(
                    JsonErrorKind::DuplicateKey,
                    key_pos,
                    key_line,
                    key_column,
                ));
            }
            if seen.len() > self.limits.max_object_members() {
                return Err(self.limit(JsonLimitKind::ObjectMembers));
            }

            self.skip_ws();
            if self.peek() != Some(b':') {
                return match self.peek() {
                    None => Err(self.error(JsonErrorKind::UnexpectedEof)),
                    _ => Err(self.error(JsonErrorKind::UnexpectedByte)),
                };
            }
            self.bump(); // ':'
            self.skip_ws();

            self.path.push(JsonPathSegment::Key(key.clone()));
            let value = self.parse_value(depth)?;
            self.path.pop();
            object.push_unique(key, value);

            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.bump();
                }
                Some(b'}') => {
                    self.bump();
                    return Ok(JsonValue::Object(object));
                }
                None => return Err(self.error(JsonErrorKind::UnexpectedEof)),
                _ => return Err(self.error(JsonErrorKind::UnexpectedByte)),
            }
        }
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        self.bump(); // consume '['
        let mut items: Vec<JsonValue> = Vec::new();

        self.skip_ws();
        if self.peek() == Some(b']') {
            self.bump();
            return Ok(JsonValue::Array(items));
        }

        loop {
            self.skip_ws();
            if items.len() >= self.limits.max_array_items() {
                return Err(self.limit(JsonLimitKind::ArrayItems));
            }

            self.path.push(JsonPathSegment::Index(items.len()));
            let value = self.parse_value(depth)?;
            self.path.pop();
            items.push(value);

            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.bump();
                }
                Some(b']') => {
                    self.bump();
                    return Ok(JsonValue::Array(items));
                }
                None => return Err(self.error(JsonErrorKind::UnexpectedEof)),
                _ => return Err(self.error(JsonErrorKind::UnexpectedByte)),
            }
        }
    }

    /// The single walk over a string token. Validates escapes, control
    /// characters and limits. If `out` is `Some`, it also materializes the
    /// decoded text; with `None` nothing is allocated.
    fn walk_string(
        &mut self,
        mut out: Option<&mut String>,
        max_bytes: usize,
        limit_kind: JsonLimitKind,
    ) -> Result<(), JsonError> {
        self.bump(); // consume opening '"'
        let mut decoded = 0usize; // always equal to what `out.len()` would be

        // Each pass consumes at least one byte or returns, so the bound is
        // never reached. It only stops a broken change from spinning forever.
        for _ in self.pos..=self.input.len() {
            // A run of plain text up to the next quote, backslash or control
            // character decodes to itself, so it is checked and copied at once.
            let rest = &self.input[self.pos..];
            let run = rest
                .iter()
                .position(|&b| b == b'"' || b == b'\\' || b < 0x20)
                .unwrap_or(rest.len());
            if run > max_bytes - decoded {
                // Report the limit where a scalar-by-scalar walk would: right
                // after the scalar holding the first byte over the limit.
                let over = self.pos + (max_bytes - decoded);
                let tail = self.input[over + 1..]
                    .iter()
                    .take_while(|&&b| b & 0xC0 == 0x80)
                    .count();
                self.advance(over + 1 + tail - self.pos);
                return Err(self.limit(limit_kind));
            }
            if let Some(o) = out.as_deref_mut() {
                // The input is validated UTF-8 and a run ends at an ASCII byte
                // or at the end, so it is whole scalars.
                o.push_str(core::str::from_utf8(&rest[..run]).expect("validated UTF-8"));
            }
            decoded += run;
            self.advance(run);

            match self.peek() {
                None => return Err(self.error(JsonErrorKind::UnexpectedEof)),
                Some(b'"') => {
                    self.bump();
                    self.decoded_string_bytes = self.decoded_string_bytes.saturating_add(decoded);
                    if self.decoded_string_bytes > self.limits.max_total_decoded_string_bytes() {
                        return Err(self.limit(JsonLimitKind::TotalDecodedStringBytes));
                    }
                    return Ok(());
                }
                Some(b'\\') => {
                    self.bump();
                    let c = self.parse_escape()?;
                    decoded += c.len_utf8();
                    if let Some(o) = out.as_deref_mut() {
                        o.push(c);
                    }
                    if decoded > max_bytes {
                        return Err(self.limit(limit_kind));
                    }
                }
                Some(_) => return Err(self.error(JsonErrorKind::UnescapedControlCharacter)),
            }
        }
        Err(self.error(JsonErrorKind::UnexpectedEof))
    }

    /// Decode mode: runs the walk and materializes the `String`.
    pub(super) fn parse_string(
        &mut self,
        max_bytes: usize,
        limit_kind: JsonLimitKind,
    ) -> Result<String, JsonError> {
        let mut out = String::new();
        self.walk_string(Some(&mut out), max_bytes, limit_kind)?;
        Ok(out)
    }

    /// Scan mode: runs the same walk without allocating and returns the
    /// token's byte range (both quotes included).
    pub(super) fn scan_string(
        &mut self,
        max_bytes: usize,
        limit_kind: JsonLimitKind,
    ) -> Result<Range<usize>, JsonError> {
        let start = self.pos;
        self.walk_string(None, max_bytes, limit_kind)?;
        Ok(start..self.pos)
    }

    /// Decodes a single escape (the leading `\` is already consumed) and
    /// returns the resulting char.
    fn parse_escape(&mut self) -> Result<char, JsonError> {
        let c = match self.peek() {
            None => return Err(self.error(JsonErrorKind::UnexpectedEof)),
            Some(b'"') => '"',
            Some(b'\\') => '\\',
            Some(b'/') => '/',
            Some(b'b') => '\u{08}',
            Some(b'f') => '\u{0C}',
            Some(b'n') => '\n',
            Some(b'r') => '\r',
            Some(b't') => '\t',
            Some(b'u') => {
                self.bump();
                let hi = self.parse_hex4()?;
                if (0xD800..=0xDBFF).contains(&hi) {
                    // Expect a following low-surrogate escape.
                    if self.peek() != Some(b'\\') {
                        return Err(self.error(JsonErrorKind::LoneSurrogate));
                    }
                    self.bump();
                    if self.peek() != Some(b'u') {
                        return Err(self.error(JsonErrorKind::LoneSurrogate));
                    }
                    self.bump();
                    let lo = self.parse_hex4()?;
                    if !(0xDC00..=0xDFFF).contains(&lo) {
                        return Err(self.error(JsonErrorKind::LoneSurrogate));
                    }
                    let scalar = 0x10000 + (((hi as u32) - 0xD800) << 10) + ((lo as u32) - 0xDC00);
                    return Ok(char::from_u32(scalar).expect("valid scalar from surrogate pair"));
                } else if (0xDC00..=0xDFFF).contains(&hi) {
                    return Err(self.error(JsonErrorKind::LoneSurrogate));
                } else {
                    return Ok(char::from_u32(hi as u32).expect("non-surrogate is a valid scalar"));
                }
            }
            Some(_) => return Err(self.error(JsonErrorKind::InvalidEscape)),
        };
        self.bump(); // simple escapes: consume the escape letter
        Ok(c)
    }

    fn parse_hex4(&mut self) -> Result<u16, JsonError> {
        let mut value: u16 = 0;
        for _ in 0..4 {
            match self.peek() {
                None => return Err(self.error(JsonErrorKind::UnexpectedEof)),
                Some(b) => match hex_value(b) {
                    Some(digit) => {
                        value = (value << 4) | digit;
                        self.bump();
                    }
                    None => return Err(self.error(JsonErrorKind::InvalidUnicodeEscape)),
                },
            }
        }
        Ok(value)
    }

    /// The single walk over a number token. Validates length and grammar,
    /// and returns the token's byte range without allocating.
    fn walk_number(&mut self) -> Result<Range<usize>, JsonError> {
        let start = self.pos;
        let start_line = self.line;
        let start_column = self.column;
        while let Some(b) = self.peek() {
            if matches!(b, b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                self.bump();
            } else {
                break;
            }
        }
        let token = &self.input[start..self.pos];
        if token.len() > self.limits.max_number_bytes() {
            return Err(self.error_at(
                JsonErrorKind::LimitExceeded(JsonLimitKind::NumberBytes),
                start,
                start_line,
                start_column,
            ));
        }
        let text = core::str::from_utf8(token).expect("validated UTF-8");
        if !is_valid_json_number(text) {
            return Err(self.error_at(
                JsonErrorKind::InvalidNumber,
                start,
                start_line,
                start_column,
            ));
        }
        Ok(start..self.pos)
    }

    /// Decode mode: runs the walk, then materializes the number.
    fn parse_number(&mut self) -> Result<JsonValue, JsonError> {
        let span = self.walk_number()?;
        let text = core::str::from_utf8(&self.input[span]).expect("validated UTF-8");
        Ok(JsonValue::Number(decode_number(text)))
    }

    /// Scan mode: runs the same walk and returns the token's byte range.
    pub(super) fn scan_number(&mut self) -> Result<Range<usize>, JsonError> {
        self.walk_number()
    }
}

/// Decodes a string token that has already been validated by `scan_string`.
pub(super) fn decode_string(raw: &[u8]) -> String {
    let limits = JsonLimits::new()
        .with_max_string_bytes(usize::MAX)
        .with_max_total_decoded_string_bytes(usize::MAX);
    let mut cursor = Parser::new(raw, limits);
    let mut out = String::new();
    cursor
        .walk_string(Some(&mut out), usize::MAX, JsonLimitKind::StringBytes)
        .expect("validated string token");
    out
}

/// Decodes a number token that has already been validated by `scan_number`.
pub(super) fn decode_number(raw: &str) -> JsonNumber {
    JsonNumber::from_validated(raw.to_string())
}

fn hex_value(b: u8) -> Option<u16> {
    match b {
        b'0'..=b'9' => Some((b - b'0') as u16),
        b'a'..=b'f' => Some((b - b'a' + 10) as u16),
        b'A'..=b'F' => Some((b - b'A' + 10) as u16),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walk_string_scan_mode_matches_decode_mode() {
        let cases: &[&[u8]] = &[
            br#""""#,
            br#""hello""#,
            br#""\n\t\r\b\f\"\\\/""#,
            br#""\u0061\uD834\uDD1E""#,
            "\"héllo € 𝄞\"".as_bytes(),
        ];

        for input in cases {
            let mut scan = Parser::new(input, JsonLimits::default());
            scan.walk_string(None, 64, JsonLimitKind::StringBytes)
                .unwrap();

            let mut decode = Parser::new(input, JsonLimits::default());
            let s = decode.parse_string(64, JsonLimitKind::StringBytes).unwrap();

            assert_eq!(scan.pos, decode.pos);
            assert_eq!(scan.decoded_string_bytes, s.len());
            assert_eq!(scan.decoded_string_bytes, decode.decoded_string_bytes);
        }
    }

    #[test]
    fn walk_string_scan_mode_enforces_errors_and_limits() {
        let limits = JsonLimits::default()
            .with_max_string_bytes(3)
            .with_max_total_decoded_string_bytes(4);

        let mut p = Parser::new(br#""abcd""#, limits);
        assert_eq!(
            p.walk_string(None, limits.max_string_bytes(), JsonLimitKind::StringBytes)
                .unwrap_err()
                .kind(),
            &JsonErrorKind::LimitExceeded(JsonLimitKind::StringBytes)
        );

        let mut p = Parser::new(br#""\u00e9\u00e9""#, limits);
        assert_eq!(
            p.walk_string(None, limits.max_string_bytes(), JsonLimitKind::StringBytes)
                .unwrap_err()
                .kind(),
            &JsonErrorKind::LimitExceeded(JsonLimitKind::StringBytes)
        );

        // Two 3-byte strings exceed total decoded bytes limit (4) on the second scan.
        let mut p = Parser::new(br#""abc""def""#, limits);
        p.walk_string(None, limits.max_string_bytes(), JsonLimitKind::StringBytes)
            .unwrap();
        assert_eq!(
            p.walk_string(None, limits.max_string_bytes(), JsonLimitKind::StringBytes)
                .unwrap_err()
                .kind(),
            &JsonErrorKind::LimitExceeded(JsonLimitKind::TotalDecodedStringBytes)
        );
    }

    #[test]
    fn walk_number_returns_exact_span_and_enforces_limits() {
        let input = b"  -12.5e+3,";
        let mut p = Parser::new(input, JsonLimits::default());
        p.skip_ws();
        let span = p.walk_number().unwrap();
        assert_eq!(&input[span.start..span.end], b"-12.5e+3");

        let tight = JsonLimits::default().with_max_number_bytes(3);
        let mut p = Parser::new(b"1234", tight);
        assert_eq!(
            p.walk_number().unwrap_err().kind(),
            &JsonErrorKind::LimitExceeded(JsonLimitKind::NumberBytes)
        );
    }
}
