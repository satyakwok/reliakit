//! Incremental, push-based JSON parsing.
//!
//! [`PushStreamer`] takes its input in chunks of any size and keeps its state
//! between them. Every token resumes where the previous chunk left it, so
//! the total work over a stream is linear in its length. The decisions match
//! [`parse`](crate::parse) and [`Streamer`](crate::Streamer) byte for byte;
//! see the type's documentation for the few differences.
//!
//! The scan never panics: every index is checked, every counter saturates,
//! and a broken invariant is reported as an error.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented,
    clippy::arithmetic_side_effects
)]

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::error::{JsonError, JsonErrorKind, JsonLimitKind, JsonPath, JsonPathSegment};
use crate::limits::JsonLimits;
use crate::number::{JsonNumber, is_valid_json_number};
use crate::parse::{decode_number, hex_value};
use crate::value::{JsonObject, JsonValue};

/// One step of a JSON document fed to a [`PushStreamer`].
///
/// Offsets are byte offsets in the whole input, counted across all chunks.
/// Keys, strings and numbers are decoded and owned, so an event does not
/// borrow the streamer.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushEvent {
    /// A `[`, with its byte offset.
    ArrayStart(usize),
    /// A `]`, with its byte offset.
    ArrayEnd(usize),
    /// A `{`, with its byte offset.
    ObjectStart(usize),
    /// A `}`, with its byte offset.
    ObjectEnd(usize),
    /// An object key, with escapes decoded.
    Key(String),
    /// A string value, with escapes decoded.
    String(String),
    /// A number value.
    Number(JsonNumber),
    /// A `true` or `false` literal.
    Bool(bool),
    /// A `null` literal.
    Null,
    /// The bytes fed so far end before the next event. Feed more input, or
    /// call [`PushStreamer::finish`] if there is none.
    NeedMoreData,
    /// The document is complete, [`PushStreamer::finish`] was called, and
    /// only whitespace followed. Further calls return `Eof` again.
    Eof,
}

/// A strict JSON parser that takes its input in chunks.
///
/// Feed bytes with [`feed`](Self::feed) as they arrive, in any split, and
/// pull [`PushEvent`]s with [`next_event`](Self::next_event). When the input
/// ends, call [`finish`](Self::finish) and pull the remaining events. Built
/// with [`with_snapshot`](Self::with_snapshot), the streamer also keeps the
/// document parsed so far as a [`JsonValue`], readable at any time with
/// [`snapshot`](Self::snapshot).
///
/// `feed` only stores the bytes; [`next_event`](Self::next_event) and
/// [`advance`](Self::advance) parse them. Each byte is examined a bounded
/// number of times, whatever the chunk sizes, so a document that arrives one
/// byte at a time costs the same as one fed whole.
///
/// ```
/// use reliakit_json::{JsonLimits, PushEvent, PushStreamer};
///
/// let mut streamer = PushStreamer::new(JsonLimits::default());
/// let mut events = Vec::new();
/// for chunk in [&b"{\"na"[..], b"me\": \"rel", b"iakit\"}"] {
///     streamer.feed(chunk).unwrap();
///     loop {
///         match streamer.next_event().unwrap() {
///             PushEvent::NeedMoreData => break,
///             event => events.push(event),
///         }
///     }
/// }
/// streamer.finish().unwrap();
/// events.push(streamer.next_event().unwrap());
///
/// assert_eq!(
///     events,
///     [
///         PushEvent::ObjectStart(0),
///         PushEvent::Key("name".into()),
///         PushEvent::String("reliakit".into()),
///         PushEvent::ObjectEnd(19),
///         PushEvent::Eof,
///     ]
/// );
/// ```
///
/// # Same results as `parse`
///
/// For an input that is valid UTF-8, does not start with a byte-order mark
/// and fits [`JsonLimits::max_input_bytes`], fed in any chunks and then
/// finished, the events are those of [`Streamer`](crate::Streamer) and the
/// error is the one [`parse_with_limits`](crate::parse_with_limits) returns:
/// the same kind, offset, line, column and path.
///
/// Before `finish`, running out of input is never an error: the streamer
/// returns [`PushEvent::NeedMoreData`]. It also returns `NeedMoreData` after
/// a complete document until `finish`, because a later byte could still make
/// it [`TrailingData`](JsonErrorKind::TrailingData).
///
/// # Differences from `parse`
///
/// `parse` checks the whole input for size, UTF-8 and a leading byte-order
/// mark before it parses anything. A stream cannot, so `PushStreamer` checks
/// each byte when the parse reaches it. This is the only behavioral
/// difference, and it shows in these ways:
///
/// 1. **`InputBytes` offset.** The size error is reported at offset
///    `max_input_bytes`, the first byte that does not fit, with its line and
///    column. `parse` reports it at offset 0. With `max_input_bytes(3)`,
///    `[1, 2]` gives `LimitExceeded(InputBytes)` at offset 3, column 4.
/// 2. **An earlier error wins over invalid UTF-8.** `[1,]` followed by the
///    byte `0xFF`: `parse` reports `InvalidUtf8` at 4, `PushStreamer` reports
///    `UnexpectedByte` at 3 with path `$[1]`, the error `parse` gives for
///    `[1,]` alone.
/// 3. **An error found without reading the invalid byte wins.** `"abc`
///    followed by `0xFF`, with `max_string_bytes(2)`: `parse` reports
///    `InvalidUtf8` at 4, `PushStreamer` reports `LimitExceeded(StringBytes)`
///    at 4, which it finds before it reads the byte at 4.
/// 4. **An earlier error wins over a byte-order mark.** `EF BB BF 31` with
///    `max_total_nodes(0)`: `parse` reports `InvalidUtf8` at 0,
///    `PushStreamer` reports `LimitExceeded(TotalNodes)` at 0, which is
///    checked before the value's first byte is read.
/// 5. **Events before the bad byte.** `Streamer::new` rejects such an input
///    up front, with no events. `PushStreamer` returns the events before it:
///    `[1,` followed by `0xFF` gives `ArrayStart(0)`, `Number(1)`, then
///    `InvalidUtf8` at 3.
///
/// When the parse does reach the bad byte, the error is the one `parse`
/// reports: `InvalidUtf8` (also for a byte-order mark) or
/// `LimitExceeded(InputBytes)`, with an empty path. A byte-order mark is
/// recognized also when it is split across chunks.
///
/// # Errors
///
/// Once a method returns an error, every later call to `feed`, `finish`,
/// `next_event` and `advance` returns that same error. `feed` after `finish`
/// is an error of kind [`FeedAfterFinish`](JsonErrorKind::FeedAfterFinish).
///
/// # Memory
///
/// Parsed bytes are dropped by the next [`feed`](Self::feed). Without a
/// snapshot, memory is bounded by the [`JsonLimits`] (the longest string,
/// key or number, the nesting depth, the keys of open objects) plus the
/// bytes fed but not yet parsed, not by the length of the input. Bytes
/// beyond `max_input_bytes` are not kept.
pub struct PushStreamer {
    limits: JsonLimits,
    /// Bytes fed and not yet parsed start at `buf[pos]`.
    buf: Vec<u8>,
    pos: usize,
    /// Input offset of `buf[0]`.
    base: usize,
    /// Bytes stored so far, at most `max_input_bytes`.
    stored: usize,
    /// Whether the first byte beyond `max_input_bytes` was stored. It may be
    /// looked at, never parsed.
    over_stored: bool,
    /// Bytes passed to `feed`, including dropped ones.
    fed: usize,
    /// Lines and columns of the bytes that were dropped.
    dropped: Advance,
    finished: bool,
    /// Line and column of `buf[pos]`.
    line: usize,
    column: usize,
    state: State,
    token: Token,
    /// The checks at the start of the next value have run.
    value_begun: bool,
    /// Open containers. For an array, the items so far.
    containers: Vec<(Container, usize)>,
    /// The keys of each open object.
    keys: Vec<Keys>,
    /// Emptied key sets, reused by the next objects.
    spare_keys: Vec<Keys>,
    path: Vec<Segment>,
    /// The key whose value has not started yet.
    pending_key: Option<String>,
    nodes: usize,
    decoded_string_bytes: usize,
    snapshot: Option<Snapshot>,
    failed: Option<JsonError>,
    #[cfg(test)]
    inspected: usize,
    #[cfg(test)]
    walks: usize,
}

impl fmt::Debug for PushStreamer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PushStreamer")
            .field("offset", &self.here().offset)
            .field("buffered", &self.buf.len().saturating_sub(self.pos))
            .field("finished", &self.finished)
            .field("snapshot", &self.snapshot.is_some())
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

/// A position in the input.
#[derive(Debug, Clone, Copy)]
struct Pos {
    offset: usize,
    line: usize,
    column: usize,
}

impl Pos {
    /// The position `n` bytes further on the same line.
    fn ahead(self, n: usize) -> Self {
        Self {
            offset: self.offset.saturating_add(n),
            line: self.line,
            column: self.column.saturating_add(n),
        }
    }
}

/// How far a run of bytes moves the line and column.
#[derive(Debug, Clone, Copy, Default)]
struct Advance {
    newlines: usize,
    /// Bytes after the last newline, or all bytes if there is none.
    tail: usize,
}

impl Advance {
    fn over(mut self, bytes: &[u8]) -> Self {
        for &b in bytes {
            if b == b'\n' {
                self.newlines = self.newlines.saturating_add(1);
                self.tail = 0;
            } else {
                self.tail = self.tail.saturating_add(1);
            }
        }
        self
    }

    fn apply(self, line: usize, column: usize) -> (usize, usize) {
        if self.newlines == 0 {
            (line, column.saturating_add(self.tail))
        } else {
            (
                line.saturating_add(self.newlines),
                self.tail.saturating_add(1),
            )
        }
    }
}

/// Why a scan stopped without an event.
enum Stop {
    /// The bytes ran out before `finish`.
    Need,
    Fail(JsonError),
}

type Scan<T> = Result<T, Stop>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    ExpectValue,
    AfterArrOpen,
    AfterObjOpen,
    AfterObjComma,
    AfterKey,
    AfterObjValue,
    AfterArrValue,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Container {
    Obj,
    Arr,
}

enum Segment {
    Key(String),
    Index(usize),
}

#[derive(Debug, Clone, Copy)]
enum Escape {
    None,
    /// After a `\`.
    Backslash,
    /// Inside `\u`, with `digits` hex digits read so far. `high` is the high
    /// surrogate this escape must complete.
    Hex {
        digits: u8,
        value: u16,
        high: Option<u16>,
    },
    /// After a high surrogate escape, expecting `\`.
    AfterHigh(u16),
    /// After a high surrogate escape and `\`, expecting `u`.
    AfterHighBackslash(u16),
}

#[derive(Debug, Clone, Copy)]
enum Literal {
    True,
    False,
    Null,
}

impl Literal {
    fn word(self) -> &'static [u8] {
        match self {
            Self::True => b"true",
            Self::False => b"false",
            Self::Null => b"null",
        }
    }

    fn value(self) -> JsonValue {
        match self {
            Self::True => JsonValue::Bool(true),
            Self::False => JsonValue::Bool(false),
            Self::Null => JsonValue::Null,
        }
    }

    fn event(self) -> PushEvent {
        match self {
            Self::True => PushEvent::Bool(true),
            Self::False => PushEvent::Bool(false),
            Self::Null => PushEvent::Null,
        }
    }
}

/// The token being read, kept across chunks.
enum Token {
    None,
    Literal {
        literal: Literal,
        matched: usize,
    },
    Number {
        start: Pos,
        text: String,
    },
    Str {
        start: Pos,
        key: bool,
        decoded: usize,
        text: String,
        escape: Escape,
    },
}

/// Objects with at most this many keys check duplicates by linear search.
const SMALL_OBJECT_KEYS: usize = 32;

/// The keys of one open object, to reject duplicates.
///
/// The same scheme as the parser's key set, but over `String`: a separate
/// type keeps the parser's code, which shares no instance with this one,
/// exactly as it was.
#[derive(Default)]
struct Keys {
    small: Vec<String>,
    large: BTreeSet<String>,
}

impl Keys {
    /// Adds `key`. Returns `false` if it is already present.
    fn insert(&mut self, key: &str) -> bool {
        if self.large.is_empty() {
            if self.small.iter().any(|k| k == key) {
                return false;
            }
            if self.small.len() < SMALL_OBJECT_KEYS {
                self.small.push(String::from(key));
                return true;
            }
            self.large.extend(self.small.drain(..));
        }
        self.large.insert(String::from(key))
    }

    fn len(&self) -> usize {
        self.small.len().saturating_add(self.large.len())
    }

    /// Removes every key and keeps the small buffer.
    fn clear(&mut self) {
        self.small.clear();
        self.large.clear();
    }
}

/// The live document.
struct Snapshot {
    root: Option<JsonValue>,
    /// Decoded text of the string being read, not yet written to `root`.
    pending: String,
}

const BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

fn is_number_byte(b: u8) -> bool {
    matches!(b, b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
}

/// Whether `b` may come next in `state`, as `Streamer` decides it.
fn expected(state: State, b: u8) -> bool {
    let value_start = matches!(
        b,
        b'"' | b'{' | b'[' | b'-' | b'0'..=b'9' | b't' | b'f' | b'n'
    );
    match state {
        State::ExpectValue => value_start,
        State::AfterArrOpen => value_start || b == b']',
        State::AfterObjOpen => matches!(b, b'"' | b'}'),
        State::AfterObjComma => b == b'"',
        State::AfterKey => b == b':',
        State::AfterObjValue => matches!(b, b',' | b'}'),
        State::AfterArrValue => matches!(b, b',' | b']'),
        State::Done => false,
    }
}

/// The value `levels` steps down from `root`, following the last child of
/// each array or object.
fn last_descendant(root: &mut JsonValue, levels: usize) -> Option<&mut JsonValue> {
    let mut current = root;
    for _ in 0..levels {
        current = match current {
            JsonValue::Array(items) => items.last_mut()?,
            JsonValue::Object(object) => object.last_value_mut()?,
            _ => return None,
        };
    }
    Some(current)
}

impl PushStreamer {
    /// A streamer that returns events.
    pub fn new(limits: JsonLimits) -> Self {
        Self {
            limits,
            buf: Vec::new(),
            pos: 0,
            base: 0,
            stored: 0,
            over_stored: false,
            fed: 0,
            dropped: Advance::default(),
            finished: false,
            line: 1,
            column: 1,
            state: State::ExpectValue,
            token: Token::None,
            value_begun: false,
            containers: Vec::new(),
            keys: Vec::new(),
            spare_keys: Vec::new(),
            path: Vec::new(),
            pending_key: None,
            nodes: 0,
            decoded_string_bytes: 0,
            snapshot: None,
            failed: None,
            #[cfg(test)]
            inspected: 0,
            #[cfg(test)]
            walks: 0,
        }
    }

    /// A streamer that returns events and also keeps the document parsed so
    /// far, readable with [`snapshot`](Self::snapshot).
    pub fn with_snapshot(limits: JsonLimits) -> Self {
        let mut streamer = Self::new(limits);
        streamer.snapshot = Some(Snapshot {
            root: None,
            pending: String::new(),
        });
        streamer
    }

    /// Appends `chunk` to the input. Chunks may split the input anywhere,
    /// also inside a token or a UTF-8 character, and may be empty.
    ///
    /// Only stores the bytes; [`next_event`](Self::next_event) and
    /// [`advance`](Self::advance) parse them. Bytes beyond
    /// [`JsonLimits::max_input_bytes`] are dropped, and the parse reports
    /// `LimitExceeded(InputBytes)` when it reaches them.
    ///
    /// # Errors
    ///
    /// Returns the error the streamer already failed with, or an error of kind
    /// [`FeedAfterFinish`](JsonErrorKind::FeedAfterFinish) (which it then
    /// keeps returning) if [`finish`](Self::finish) was called.
    pub fn feed(&mut self, chunk: &[u8]) -> Result<(), JsonError> {
        if let Some(err) = &self.failed {
            return Err(err.clone());
        }
        if self.finished {
            let err = self.feed_after_finish();
            self.failed = Some(err.clone());
            return Err(err);
        }
        self.compact();
        let room = self.limits.max_input_bytes().saturating_sub(self.stored);
        let (kept, rest) = chunk
            .split_at_checked(room.min(chunk.len()))
            .unwrap_or((chunk, &[]));
        self.buf.extend_from_slice(kept);
        self.stored = self.stored.saturating_add(kept.len());
        let rest = match rest.split_first() {
            Some((&first, after)) if !self.over_stored => {
                self.buf.push(first);
                self.over_stored = true;
                after
            }
            _ => rest,
        };
        self.dropped = self.dropped.over(rest);
        self.fed = self.fed.saturating_add(chunk.len());
        Ok(())
    }

    /// Declares the end of the input. Calling it again does nothing.
    ///
    /// After `finish`, [`next_event`](Self::next_event) never returns
    /// [`PushEvent::NeedMoreData`]: an incomplete document is an
    /// [`UnexpectedEof`](JsonErrorKind::UnexpectedEof) error, at the offset
    /// `parse` reports.
    ///
    /// # Errors
    ///
    /// Returns the error the streamer already failed with.
    pub fn finish(&mut self) -> Result<(), JsonError> {
        if let Some(err) = &self.failed {
            return Err(err.clone());
        }
        self.finished = true;
        Ok(())
    }

    /// Returns the next event, or [`PushEvent::NeedMoreData`] if the bytes
    /// fed so far end before it.
    ///
    /// Whitespace, `,` and `:` produce no event. An event is returned only
    /// once it is final: a number needs the byte after it, or `finish`.
    ///
    /// # Errors
    ///
    /// Returns a [`JsonError`] for invalid JSON or an exceeded limit, the same
    /// one `parse` returns (see the type's documentation for the
    /// differences). The error is kept and returned by every later call.
    pub fn next_event(&mut self) -> Result<PushEvent, JsonError> {
        if let Some(err) = &self.failed {
            return Err(err.clone());
        }
        let result = self.scan();
        self.end_call(result)
    }

    /// Parses all the bytes fed so far without returning their events, and
    /// updates the snapshot. Returns [`PushEvent::NeedMoreData`], or
    /// [`PushEvent::Eof`] once the document is complete and finished.
    ///
    /// Use it with [`with_snapshot`](Self::with_snapshot) when only the
    /// document is wanted, not the events.
    ///
    /// ```
    /// use reliakit_json::{JsonLimits, PushEvent, PushStreamer};
    ///
    /// let mut streamer = PushStreamer::with_snapshot(JsonLimits::default());
    /// streamer.feed(br#"{"path":"a.txt","content":"line 1\nli"#).unwrap();
    /// assert_eq!(streamer.advance().unwrap(), PushEvent::NeedMoreData);
    ///
    /// let doc = streamer.snapshot().unwrap().as_object().unwrap();
    /// assert_eq!(doc.get("content").unwrap().as_str(), Some("line 1\nli"));
    /// ```
    ///
    /// # Errors
    ///
    /// As [`next_event`](Self::next_event).
    pub fn advance(&mut self) -> Result<PushEvent, JsonError> {
        if let Some(err) = &self.failed {
            return Err(err.clone());
        }
        let result = loop {
            match self.scan() {
                Ok(PushEvent::Eof) => break Ok(PushEvent::Eof),
                Ok(_) => {}
                Err(stop) => break Err(stop),
            }
        };
        self.end_call(result)
    }

    /// The document parsed so far, if the streamer was built with
    /// [`with_snapshot`](Self::with_snapshot) and the root value has started.
    ///
    /// The snapshot changes only in [`next_event`](Self::next_event) and
    /// [`advance`](Self::advance):
    ///
    /// - arrays and objects appear at their opening bracket and grow as their
    ///   members do;
    /// - a key appears when its value starts;
    /// - a string appears at its opening quote and grows as it is parsed. An
    ///   escape or a UTF-8 character that is not complete yet is held back;
    /// - a number or a literal appears only when it is complete (`12` may
    ///   still become `123`).
    ///
    /// After an error the snapshot stays as it was. After
    /// [`PushEvent::Eof`] it equals what [`parse`](crate::parse) returns.
    pub fn snapshot(&self) -> Option<&JsonValue> {
        self.snapshot.as_ref().and_then(|s| s.root.as_ref())
    }

    /// Bytes the scan has examined, for the linear-time test.
    #[cfg(test)]
    pub(crate) fn inspected(&self) -> usize {
        self.inspected
    }

    /// Bytes fed and not yet parsed, for the memory test.
    #[cfg(test)]
    pub(crate) fn unparsed(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    /// Bytes held in the buffer, parsed or not, for the memory test.
    #[cfg(test)]
    pub(crate) fn held(&self) -> usize {
        self.buf.len()
    }

    /// Walks down the snapshot tree, for the linear-time test.
    #[cfg(test)]
    pub(crate) fn walks(&self) -> usize {
        self.walks
    }

    fn end_call(&mut self, result: Scan<PushEvent>) -> Result<PushEvent, JsonError> {
        let result = match self.flush() {
            Ok(()) => result,
            Err(stop) => Err(stop),
        };
        match result {
            Ok(event) => Ok(event),
            Err(Stop::Need) => Ok(PushEvent::NeedMoreData),
            Err(Stop::Fail(err)) => {
                self.failed = Some(err.clone());
                Err(err)
            }
        }
    }

    // ------------------------------------------------------------------
    // Input
    // ------------------------------------------------------------------

    /// Drops parsed bytes. Moves the unparsed ones only when the parsed part
    /// is at least as long, so each byte is moved O(1) times on average.
    fn compact(&mut self) {
        let len = self.buf.len();
        if self.pos == 0 {
            return;
        }
        if self.pos >= len {
            self.buf.clear();
        } else if self.pos >= len.saturating_sub(self.pos) {
            self.buf.drain(..self.pos);
        } else {
            return;
        }
        self.base = self.base.saturating_add(self.pos);
        self.pos = 0;
    }

    fn here(&self) -> Pos {
        Pos {
            offset: self.base.saturating_add(self.pos),
            line: self.line,
            column: self.column,
        }
    }

    fn peek(&mut self) -> Option<u8> {
        #[cfg(test)]
        {
            self.inspected = self.inspected.saturating_add(1);
        }
        self.buf.get(self.pos).copied()
    }

    /// Index in `buf` of the first byte beyond `max_input_bytes`.
    fn limit_index(&self) -> usize {
        self.limits.max_input_bytes().saturating_sub(self.base)
    }

    /// Consumes `n` bytes that are not newlines.
    fn consume(&mut self, n: usize) -> Scan<()> {
        let here = self.here();
        let end = self.pos.saturating_add(n);
        if end > self.limit_index() {
            let at = self.limit_index().saturating_sub(self.pos);
            return Err(self.input_bytes(here.ahead(at)));
        }
        self.pos = end;
        self.column = self.column.saturating_add(n);
        Ok(())
    }

    fn skip_ws(&mut self) -> Scan<()> {
        while let Some(b) = self.peek() {
            if !is_ws(b) {
                break;
            }
            if self.pos >= self.limit_index() {
                return Err(self.input_bytes(self.here()));
            }
            self.pos = self.pos.saturating_add(1);
            if b == b'\n' {
                self.line = self.line.saturating_add(1);
                self.column = 1;
            } else {
                self.column = self.column.saturating_add(1);
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Errors
    // ------------------------------------------------------------------

    fn json_path(&self) -> JsonPath {
        JsonPath::from_segments(
            self.path
                .iter()
                .map(|segment| match segment {
                    Segment::Key(key) => JsonPathSegment::Key(key.clone()),
                    Segment::Index(index) => JsonPathSegment::Index(*index),
                })
                .collect(),
        )
    }

    fn fail(&self, kind: JsonErrorKind, at: Pos) -> Stop {
        Stop::Fail(JsonError::new(kind, at.offset, at.line, at.column).with_path(self.json_path()))
    }

    fn limit(&self, kind: JsonLimitKind, at: Pos) -> Stop {
        self.fail(JsonErrorKind::LimitExceeded(kind), at)
    }

    /// An error `parse` finds before parsing: empty path.
    fn wall(kind: JsonErrorKind, at: Pos) -> Stop {
        Stop::Fail(
            JsonError::new(kind, at.offset, at.line, at.column).with_path(JsonPath::default()),
        )
    }

    fn input_bytes(&self, at: Pos) -> Stop {
        Self::wall(JsonErrorKind::LimitExceeded(JsonLimitKind::InputBytes), at)
    }

    /// A broken invariant. Reported as an error, never as a panic.
    fn broken(&self) -> Stop {
        self.fail(JsonErrorKind::UnexpectedByte, self.here())
    }

    fn eof_or_need(&self, kind: JsonErrorKind) -> Stop {
        if self.finished {
            self.fail(kind, self.here())
        } else {
            Stop::Need
        }
    }

    /// The byte at the current position is invalid here. Reports `kind`,
    /// unless the byte is beyond `max_input_bytes`, is not valid UTF-8, or
    /// starts a byte-order mark at offset 0: then it reports what `parse`
    /// reports for that byte.
    fn blame(&mut self, kind: JsonErrorKind) -> Stop {
        let here = self.here();
        let limit = self.limit_index();
        if self.pos >= limit {
            return self.input_bytes(here);
        }
        let Some(&lead) = self.buf.get(self.pos) else {
            return self.broken();
        };
        if lead < 0x80 {
            return self.fail(kind, here);
        }
        let end = self.buf.len().min(limit).min(self.pos.saturating_add(4));
        let sequence = self.buf.get(self.pos..end).unwrap_or(&[]);
        #[cfg(test)]
        {
            self.inspected = self.inspected.saturating_add(sequence.len());
        }
        let valid = match core::str::from_utf8(sequence) {
            Ok(_) => true,
            Err(err) if err.valid_up_to() > 0 => true,
            Err(err) if err.error_len().is_some() => false,
            // The sequence is cut short.
            Err(_) if end < self.buf.len() => {
                let at = limit.saturating_sub(self.pos);
                return self.input_bytes(here.ahead(at));
            }
            Err(_) if self.finished => false,
            Err(_) => return Stop::Need,
        };
        if !valid || (here.offset == 0 && sequence.starts_with(&BOM)) {
            Self::wall(JsonErrorKind::InvalidUtf8, here)
        } else {
            self.fail(kind, here)
        }
    }

    fn feed_after_finish(&self) -> JsonError {
        let unparsed = self.buf.get(self.pos..).unwrap_or(&[]);
        let (line, column) = Advance::default()
            .over(unparsed)
            .apply(self.line, self.column);
        let (line, column) = self.dropped.apply(line, column);
        JsonError::new(JsonErrorKind::FeedAfterFinish, self.fed, line, column)
    }

    // ------------------------------------------------------------------
    // Structure
    // ------------------------------------------------------------------

    /// The next event, `Stop::Need`, or an error.
    fn scan(&mut self) -> Scan<PushEvent> {
        if !matches!(self.token, Token::None) {
            return self.resume_token();
        }
        loop {
            self.skip_ws()?;
            let next = self.peek();
            if next.is_none() && !self.finished {
                return Err(Stop::Need);
            }
            if !self.value_begun && self.at_value_start(next) {
                self.begin_value()?;
                self.value_begun = true;
            }
            let Some(byte) = next else {
                return if self.state == State::Done {
                    Ok(PushEvent::Eof)
                } else {
                    Err(self.fail(JsonErrorKind::UnexpectedEof, self.here()))
                };
            };
            if !expected(self.state, byte) {
                let kind = if self.state == State::Done {
                    JsonErrorKind::TrailingData
                } else {
                    JsonErrorKind::UnexpectedByte
                };
                return Err(self.blame(kind));
            }
            match (self.state, byte) {
                (State::AfterObjValue, b',') => {
                    self.consume(1)?;
                    self.state = State::AfterObjComma;
                }
                (State::AfterArrValue, b',') | (State::AfterKey, b':') => {
                    self.consume(1)?;
                    self.state = State::ExpectValue;
                }
                _ => {
                    self.value_begun = false;
                    return self.on_byte(byte);
                }
            }
        }
    }

    /// True when the next byte starts a value. `parse` counts a value before
    /// it looks at the value's first byte.
    fn at_value_start(&self, next: Option<u8>) -> bool {
        match self.state {
            State::ExpectValue => true,
            State::AfterArrOpen => next != Some(b']'),
            _ => false,
        }
    }

    /// The checks at the first byte of a value, in `parse`'s order: array
    /// item limit, path segment, node limit.
    fn begin_value(&mut self) -> Scan<()> {
        let here = self.here();
        match self.containers.last() {
            Some((Container::Arr, items)) => {
                let items = *items;
                if items >= self.limits.max_array_items() {
                    return Err(self.limit(JsonLimitKind::ArrayItems, here));
                }
                self.path.push(Segment::Index(items));
            }
            Some((Container::Obj, _)) => {
                let key = self.pending_key.take().unwrap_or_default();
                self.path.push(Segment::Key(key));
            }
            None => {}
        }
        self.nodes = self.nodes.saturating_add(1);
        if self.nodes > self.limits.max_total_nodes() {
            return Err(self.limit(JsonLimitKind::TotalNodes, here));
        }
        if let Some((Container::Arr, items)) = self.containers.last_mut() {
            *items = items.saturating_add(1);
        }
        Ok(())
    }

    /// After a value: leave its path segment; the parent decides what may
    /// follow.
    fn finish_value(&mut self) {
        self.path.pop();
        self.state = match self.containers.last() {
            Some((Container::Obj, _)) => State::AfterObjValue,
            Some((Container::Arr, _)) => State::AfterArrValue,
            None => State::Done,
        };
    }

    fn on_byte(&mut self, byte: u8) -> Scan<PushEvent> {
        let here = self.here();
        match byte {
            b'[' | b'{' => {
                if self.containers.len() >= self.limits.max_depth() {
                    return Err(self.limit(JsonLimitKind::Depth, here));
                }
                self.consume(1)?;
                if byte == b'[' {
                    self.insert(JsonValue::Array(Vec::new()))?;
                    self.containers.push((Container::Arr, 0));
                    self.state = State::AfterArrOpen;
                    Ok(PushEvent::ArrayStart(here.offset))
                } else {
                    self.insert(JsonValue::Object(JsonObject::new()))?;
                    self.containers.push((Container::Obj, 0));
                    let keys = self.spare_keys.pop().unwrap_or_default();
                    self.keys.push(keys);
                    self.state = State::AfterObjOpen;
                    Ok(PushEvent::ObjectStart(here.offset))
                }
            }
            b']' | b'}' => {
                self.consume(1)?;
                self.containers.pop();
                if byte == b'}' {
                    if let Some(mut keys) = self.keys.pop() {
                        keys.clear();
                        self.spare_keys.push(keys);
                    }
                    self.finish_value();
                    Ok(PushEvent::ObjectEnd(here.offset))
                } else {
                    self.finish_value();
                    Ok(PushEvent::ArrayEnd(here.offset))
                }
            }
            b'"' => {
                let key = matches!(self.state, State::AfterObjOpen | State::AfterObjComma);
                self.consume(1)?;
                if !key {
                    self.insert(JsonValue::String(String::new()))?;
                }
                self.token = Token::Str {
                    start: here,
                    key,
                    decoded: 0,
                    text: String::new(),
                    escape: Escape::None,
                };
                self.resume_token()
            }
            b't' | b'f' | b'n' => {
                let literal = match byte {
                    b't' => Literal::True,
                    b'f' => Literal::False,
                    _ => Literal::Null,
                };
                self.token = Token::Literal {
                    literal,
                    matched: 0,
                };
                self.resume_token()
            }
            b'-' | b'0'..=b'9' => {
                self.token = Token::Number {
                    start: here,
                    text: String::new(),
                };
                self.resume_token()
            }
            _ => Err(self.blame(JsonErrorKind::UnexpectedByte)),
        }
    }

    // ------------------------------------------------------------------
    // Tokens
    // ------------------------------------------------------------------

    /// Continues the token in progress. Keeps it if the bytes run out.
    fn resume_token(&mut self) -> Scan<PushEvent> {
        let mut token = core::mem::replace(&mut self.token, Token::None);
        let result = match &mut token {
            Token::None => Err(self.broken()),
            Token::Literal { literal, matched } => self.literal(*literal, matched),
            Token::Number { start, text } => self.number(*start, text),
            Token::Str {
                start,
                key,
                decoded,
                text,
                escape,
            } => self.string(*start, *key, decoded, text, escape),
        };
        if result.is_err() {
            self.token = token;
        }
        result
    }

    fn literal(&mut self, literal: Literal, matched: &mut usize) -> Scan<PushEvent> {
        while let Some(&want) = literal.word().get(*matched) {
            match self.peek() {
                None => return Err(self.eof_or_need(JsonErrorKind::UnexpectedEof)),
                Some(b) if b == want => {
                    self.consume(1)?;
                    *matched = matched.saturating_add(1);
                }
                Some(_) => return Err(self.blame(JsonErrorKind::UnexpectedByte)),
            }
        }
        self.insert(literal.value())?;
        self.finish_value();
        Ok(literal.event())
    }

    fn number(&mut self, start: Pos, text: &mut String) -> Scan<PushEvent> {
        loop {
            match self.peek() {
                Some(b) if is_number_byte(b) => {
                    if text.len() >= self.limits.max_number_bytes() {
                        return Err(self.limit(JsonLimitKind::NumberBytes, start));
                    }
                    self.consume(1)?;
                    text.push(char::from(b));
                }
                Some(_) => break,
                None if self.finished => break,
                None => return Err(Stop::Need),
            }
        }
        if !is_valid_json_number(text) {
            return Err(self.fail(JsonErrorKind::InvalidNumber, start));
        }
        let number = decode_number(text);
        self.insert(JsonValue::Number(number.clone()))?;
        self.finish_value();
        Ok(PushEvent::Number(number))
    }

    fn string(
        &mut self,
        start: Pos,
        key: bool,
        decoded: &mut usize,
        text: &mut String,
        escape: &mut Escape,
    ) -> Scan<PushEvent> {
        let (max, kind) = if key {
            (self.limits.max_key_bytes(), JsonLimitKind::KeyBytes)
        } else {
            (self.limits.max_string_bytes(), JsonLimitKind::StringBytes)
        };
        loop {
            match *escape {
                Escape::None => {
                    if self.plain_run(key, max, kind, decoded, text)? {
                        return self.end_string(start, key, *decoded, text);
                    }
                    *escape = Escape::Backslash;
                }
                Escape::Backslash => {
                    let Some(b) = self.peek() else {
                        return Err(self.eof_or_need(JsonErrorKind::UnexpectedEof));
                    };
                    let c = match b {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{08}',
                        b'f' => '\u{0C}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            self.consume(1)?;
                            *escape = Escape::Hex {
                                digits: 0,
                                value: 0,
                                high: None,
                            };
                            continue;
                        }
                        _ => return Err(self.blame(JsonErrorKind::InvalidEscape)),
                    };
                    self.consume(1)?;
                    *escape = Escape::None;
                    self.append_char(c, key, max, kind, decoded, text)?;
                }
                Escape::Hex {
                    digits,
                    value,
                    high,
                } => {
                    let Some(b) = self.peek() else {
                        return Err(self.eof_or_need(JsonErrorKind::UnexpectedEof));
                    };
                    let Some(digit) = hex_value(b) else {
                        return Err(self.blame(JsonErrorKind::InvalidUnicodeEscape));
                    };
                    self.consume(1)?;
                    // At most three digits were read, so nothing is shifted out,
                    // and the digit fills the four bits the shift cleared.
                    let value = value.wrapping_shl(4).wrapping_add(digit);
                    let digits = digits.saturating_add(1);
                    if digits < 4 {
                        *escape = Escape::Hex {
                            digits,
                            value,
                            high,
                        };
                        continue;
                    }
                    let scalar = match high {
                        None if (0xD800..=0xDBFF).contains(&value) => {
                            *escape = Escape::AfterHigh(value);
                            continue;
                        }
                        None if (0xDC00..=0xDFFF).contains(&value) => {
                            return Err(self.fail(JsonErrorKind::LoneSurrogate, self.here()));
                        }
                        None => u32::from(value),
                        Some(_) if !(0xDC00..=0xDFFF).contains(&value) => {
                            return Err(self.fail(JsonErrorKind::LoneSurrogate, self.here()));
                        }
                        Some(high) => {
                            let hi = u32::from(high.wrapping_sub(0xD800));
                            let lo = u32::from(value.wrapping_sub(0xDC00));
                            // At most 0x10FFFF, so the sum cannot wrap.
                            0x10000_u32.wrapping_add(hi.wrapping_shl(10).wrapping_add(lo))
                        }
                    };
                    let Some(c) = char::from_u32(scalar) else {
                        return Err(self.broken());
                    };
                    *escape = Escape::None;
                    self.append_char(c, key, max, kind, decoded, text)?;
                }
                Escape::AfterHigh(high) => match self.peek() {
                    None => return Err(self.eof_or_need(JsonErrorKind::LoneSurrogate)),
                    Some(b'\\') => {
                        self.consume(1)?;
                        *escape = Escape::AfterHighBackslash(high);
                    }
                    Some(_) => return Err(self.blame(JsonErrorKind::LoneSurrogate)),
                },
                Escape::AfterHighBackslash(high) => match self.peek() {
                    None => return Err(self.eof_or_need(JsonErrorKind::LoneSurrogate)),
                    Some(b'u') => {
                        self.consume(1)?;
                        *escape = Escape::Hex {
                            digits: 0,
                            value: 0,
                            high: Some(high),
                        };
                    }
                    Some(_) => return Err(self.blame(JsonErrorKind::LoneSurrogate)),
                },
            }
        }
    }

    /// Reads plain text up to the next quote, backslash or control byte.
    /// Returns `true` at the closing quote (consumed) and `false` at a
    /// backslash (consumed).
    fn plain_run(
        &mut self,
        key: bool,
        max: usize,
        kind: JsonLimitKind,
        decoded: &mut usize,
        text: &mut String,
    ) -> Scan<bool> {
        let here = self.here();
        let len = self.buf.len();
        let end = len.min(self.limit_index());
        let available = self.buf.get(self.pos..end).unwrap_or(&[]);
        let run_len = available
            .iter()
            .position(|&b| b == b'"' || b == b'\\' || b < 0x20)
            .unwrap_or(available.len());
        let available_len = available.len();
        let run = available.get(..run_len).unwrap_or(&[]);
        // `None`: all valid. `Some(true)`: an invalid sequence follows the
        // valid part. `Some(false)`: the run ends inside a sequence.
        let (valid, bad) = match core::str::from_utf8(run) {
            Ok(_) => (run_len, None),
            Err(err) => (err.valid_up_to(), Some(err.error_len().is_some())),
        };
        #[cfg(test)]
        {
            self.inspected = self
                .inspected
                .saturating_add(run_len.saturating_mul(2).saturating_add(1));
        }

        // Report the limit where `parse` does: after the scalar holding the
        // first byte over it.
        let room = max.saturating_sub(*decoded);
        if valid > room {
            let tail = run
                .get(room.saturating_add(1)..valid)
                .unwrap_or(&[])
                .iter()
                .take_while(|&&b| b & 0xC0 == 0x80)
                .count();
            let at = here.ahead(room.saturating_add(1).saturating_add(tail));
            return Err(self.limit(kind, at));
        }
        let Some(part) = run.get(..valid).and_then(|b| core::str::from_utf8(b).ok()) else {
            return Err(self.broken());
        };
        text.push_str(part);
        if !key {
            if let Some(snapshot) = self.snapshot.as_mut() {
                snapshot.pending.push_str(part);
            }
        }
        *decoded = decoded.saturating_add(valid);
        self.consume(valid)?;

        match bad {
            Some(true) => return Err(Self::wall(JsonErrorKind::InvalidUtf8, self.here())),
            Some(false) if run_len < available_len || (end == len && self.finished) => {
                return Err(Self::wall(JsonErrorKind::InvalidUtf8, self.here()));
            }
            Some(false) if end < len => {
                let at = self.limit_index().saturating_sub(self.pos);
                return Err(self.input_bytes(self.here().ahead(at)));
            }
            Some(false) => return Err(Stop::Need),
            None => {}
        }
        if run_len == available_len {
            if end < len {
                return Err(self.input_bytes(self.here()));
            }
            return Err(self.eof_or_need(JsonErrorKind::UnexpectedEof));
        }
        match self.peek() {
            Some(b'"') => {
                self.consume(1)?;
                Ok(true)
            }
            Some(b'\\') => {
                self.consume(1)?;
                Ok(false)
            }
            Some(_) => Err(self.fail(JsonErrorKind::UnescapedControlCharacter, self.here())),
            None => Err(self.broken()),
        }
    }

    fn append_char(
        &mut self,
        c: char,
        key: bool,
        max: usize,
        kind: JsonLimitKind,
        decoded: &mut usize,
        text: &mut String,
    ) -> Scan<()> {
        text.push(c);
        if !key {
            if let Some(snapshot) = self.snapshot.as_mut() {
                snapshot.pending.push(c);
            }
        }
        *decoded = decoded.saturating_add(c.len_utf8());
        if *decoded > max {
            return Err(self.limit(kind, self.here()));
        }
        Ok(())
    }

    /// After the closing quote of a key or string value.
    fn end_string(
        &mut self,
        start: Pos,
        key: bool,
        decoded: usize,
        text: &mut String,
    ) -> Scan<PushEvent> {
        let here = self.here();
        self.decoded_string_bytes = self.decoded_string_bytes.saturating_add(decoded);
        if self.decoded_string_bytes > self.limits.max_total_decoded_string_bytes() {
            return Err(self.limit(JsonLimitKind::TotalDecodedStringBytes, here));
        }
        let text = core::mem::take(text);
        if !key {
            self.flush()?;
            self.finish_value();
            return Ok(PushEvent::String(text));
        }
        let Some(seen) = self.keys.last_mut() else {
            return Err(self.broken());
        };
        if !seen.insert(&text) {
            return Err(self.fail(JsonErrorKind::DuplicateKey, start));
        }
        if seen.len() > self.limits.max_object_members() {
            return Err(self.limit(JsonLimitKind::ObjectMembers, here));
        }
        self.pending_key = Some(text.clone());
        self.state = State::AfterKey;
        Ok(PushEvent::Key(text))
    }

    // ------------------------------------------------------------------
    // Snapshot
    // ------------------------------------------------------------------

    /// Adds a value that starts now to the innermost open container, or
    /// makes it the root.
    fn insert(&mut self, value: JsonValue) -> Scan<()> {
        if self.snapshot.is_none() {
            return Ok(());
        }
        self.flush()?;
        let Some(levels) = self.containers.len().checked_sub(1) else {
            if let Some(snapshot) = self.snapshot.as_mut() {
                snapshot.root = Some(value);
            }
            return Ok(());
        };
        let key = match (self.containers.last(), self.path.last()) {
            (Some((Container::Obj, _)), Some(Segment::Key(key))) => Some(key.clone()),
            (Some((Container::Arr, _)), _) => None,
            _ => return Err(self.broken()),
        };
        #[cfg(test)]
        {
            self.walks = self.walks.saturating_add(1);
        }
        let container = self
            .snapshot
            .as_mut()
            .and_then(|s| s.root.as_mut())
            .and_then(|root| last_descendant(root, levels));
        match (container, key) {
            (Some(JsonValue::Array(items)), None) => items.push(value),
            (Some(JsonValue::Object(object)), Some(key)) => object.push_unique(key, value),
            _ => return Err(self.broken()),
        }
        Ok(())
    }

    /// Writes the pending text of the string being read into the tree. The
    /// string is the last child of the innermost container, or the root.
    fn flush(&mut self) -> Scan<()> {
        let levels = self.containers.len();
        let Some(snapshot) = self.snapshot.as_mut() else {
            return Ok(());
        };
        if snapshot.pending.is_empty() {
            return Ok(());
        }
        #[cfg(test)]
        {
            self.walks = self.walks.saturating_add(1);
        }
        let target = snapshot
            .root
            .as_mut()
            .and_then(|root| last_descendant(root, levels));
        match target {
            Some(JsonValue::String(s)) => {
                s.push_str(&snapshot.pending);
                snapshot.pending.clear();
                Ok(())
            }
            _ => Err(self.broken()),
        }
    }
}
