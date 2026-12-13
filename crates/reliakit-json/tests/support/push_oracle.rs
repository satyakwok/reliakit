//! Checks `PushStreamer` against `parse` and `Streamer`.
//!
//! Shared by the crate's unit tests and `tests/frozen_behavior.rs`, so it
//! uses only the public API, reached through `super::json`.
//!
//! For an input without a wall (valid UTF-8, no byte-order mark, within
//! `max_input_bytes`), `PushStreamer` must return `Streamer`'s events and
//! `parse`'s error. For an input with a wall at offset `W`, the expected
//! result is the one for the input cut at `W` with a `0x01` byte appended:
//! like a non-ASCII byte, `0x01` is not whitespace, not part of any token,
//! and an error wherever it is consumed. An error that blames the byte at
//! `W` becomes the wall error. Every run, in every chunking and call
//! pattern, must give the same result.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::json::{
    JsonError, JsonErrorKind, JsonEvent, JsonLimitKind, JsonLimits, JsonValue, PushEvent,
    PushStreamer, Streamer, parse_with_limits,
};

/// The fields of an error that are compared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub kind: JsonErrorKind,
    pub offset: usize,
    pub line: usize,
    pub column: usize,
    pub path: Option<String>,
}

impl From<&JsonError> for Failure {
    fn from(err: &JsonError) -> Self {
        Self {
            kind: err.kind().clone(),
            offset: err.offset(),
            line: err.line(),
            column: err.column(),
            path: err.path().map(|path| path.to_string()),
        }
    }
}

/// Events without `NeedMoreData`, then the end of the run.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub events: Vec<PushEvent>,
    pub result: Result<(), Failure>,
}

/// How a run calls `next_event` between feeds.
#[derive(Debug, Clone, Copy)]
pub enum Drain {
    /// Until `NeedMoreData` after every feed.
    EachFeed,
    /// Once after every feed.
    OncePerFeed,
    /// Only after `finish`.
    AtEnd,
}

fn byte_chunks<'a>(input: &'a [u8], sizes: &'a [usize]) -> impl Iterator<Item = &'a [u8]> {
    let mut rest = input;
    let mut n = 0;
    core::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let size = sizes[n % sizes.len()].clamp(1, rest.len());
        n += 1;
        let (chunk, tail) = rest.split_at(size);
        rest = tail;
        Some(chunk)
    })
}

/// Pulls events until `NeedMoreData` (`Ok(false)`), `Eof` (`Ok(true)`), an
/// error, or `limit` events.
fn pull(
    streamer: &mut PushStreamer,
    events: &mut Vec<PushEvent>,
    limit: usize,
) -> Result<bool, JsonError> {
    for _ in 0..limit {
        match streamer.next_event()? {
            PushEvent::NeedMoreData => return Ok(false),
            PushEvent::Eof => return Ok(true),
            event => events.push(event),
        }
    }
    Ok(false)
}

/// Feeds `input` in chunks of `sizes` (cycled), finishes, and pulls every
/// event.
pub fn run_events(input: &[u8], limits: JsonLimits, sizes: &[usize], drain: Drain) -> Outcome {
    let mut streamer = PushStreamer::new(limits);
    let mut events = Vec::new();
    let result = (|| {
        for chunk in byte_chunks(input, sizes) {
            streamer.feed(chunk)?;
            match drain {
                Drain::EachFeed => {
                    pull(&mut streamer, &mut events, usize::MAX)?;
                }
                Drain::OncePerFeed => {
                    pull(&mut streamer, &mut events, 1)?;
                }
                Drain::AtEnd => {}
            }
        }
        streamer.finish()?;
        loop {
            match streamer.next_event()? {
                PushEvent::Eof => break,
                PushEvent::NeedMoreData => panic!("NeedMoreData after finish"),
                event => events.push(event),
            }
        }
        assert_eq!(streamer.next_event()?, PushEvent::Eof, "Eof must repeat");
        Ok(())
    })();
    let result = result.map_err(|err: JsonError| {
        // The error is latched.
        assert_eq!(
            streamer.next_event().as_ref(),
            Err(&err),
            "error not latched"
        );
        assert_eq!(streamer.feed(b" ").as_ref(), Err(&err), "error not latched");
        Failure::from(&err)
    });
    Outcome { events, result }
}

/// Feeds `input` to a streamer with a snapshot, calling `advance` after every
/// chunk. Returns the result and the final snapshot.
pub fn run_snapshot(
    input: &[u8],
    limits: JsonLimits,
    sizes: &[usize],
) -> (Result<(), Failure>, Option<JsonValue>) {
    let mut streamer = PushStreamer::with_snapshot(limits);
    let result = (|| {
        for chunk in byte_chunks(input, sizes) {
            streamer.feed(chunk)?;
            assert_eq!(streamer.advance()?, PushEvent::NeedMoreData);
        }
        streamer.finish()?;
        assert_eq!(streamer.advance()?, PushEvent::Eof);
        Ok(())
    })();
    (
        result.map_err(|err: JsonError| Failure::from(&err)),
        streamer.snapshot().cloned(),
    )
}

/// `JsonEvent` is `non_exhaustive` outside the crate only, so a `match`
/// would need a wildcard arm here that is unreachable inside the crate.
fn map_event(streamer: &Streamer<'_>, event: &JsonEvent<'_>) -> PushEvent {
    if let JsonEvent::ArrayStart(at) = event {
        return PushEvent::ArrayStart(*at);
    }
    if let JsonEvent::ArrayEnd(at) = event {
        return PushEvent::ArrayEnd(*at);
    }
    if let JsonEvent::ObjectStart(at) = event {
        return PushEvent::ObjectStart(*at);
    }
    if let JsonEvent::ObjectEnd(at) = event {
        return PushEvent::ObjectEnd(*at);
    }
    if let JsonEvent::Key(key) = event {
        return PushEvent::Key(key.clone());
    }
    if let JsonEvent::String(token) = event {
        return PushEvent::String(streamer.decode_string(*token));
    }
    if let JsonEvent::Number(token) = event {
        return PushEvent::Number(streamer.decode_number(*token));
    }
    if let JsonEvent::Bool(b) = event {
        return PushEvent::Bool(*b);
    }
    if let JsonEvent::Null = event {
        return PushEvent::Null;
    }
    panic!("unexpected event {event:?}")
}

/// `Streamer`'s events and `parse`'s result for an input both accept up
/// front.
fn reference(input: &[u8], limits: JsonLimits) -> (Outcome, Option<JsonValue>) {
    let mut streamer = Streamer::new(input, limits).expect("no wall in a reference input");
    let mut events = Vec::new();
    loop {
        match streamer.next_event() {
            Ok(JsonEvent::Eof) => break,
            Ok(event) => events.push(map_event(&streamer, &event)),
            Err(_) => break,
        }
    }
    match parse_with_limits(input, limits) {
        Ok(value) => (
            Outcome {
                events,
                result: Ok(()),
            },
            Some(value),
        ),
        Err(err) => (
            Outcome {
                events,
                result: Err(Failure::from(&err)),
            },
            None,
        ),
    }
}

/// The first byte `parse` rejects before parsing, and the error kind.
pub fn wall(input: &[u8], limits: JsonLimits) -> Option<(usize, JsonErrorKind)> {
    let mut found: Option<(usize, JsonErrorKind)> = None;
    if let Err(err) = core::str::from_utf8(input) {
        found = Some((err.valid_up_to(), JsonErrorKind::InvalidUtf8));
    }
    if input.starts_with(&[0xEF, 0xBB, 0xBF]) {
        found = Some((0, JsonErrorKind::InvalidUtf8));
    }
    let max = limits.max_input_bytes();
    if input.len() > max && found.as_ref().is_none_or(|(at, _)| *at >= max) {
        found = Some((max, JsonErrorKind::LimitExceeded(JsonLimitKind::InputBytes)));
    }
    found
}

/// The expected outcome and final value, or `None` where the wall
/// substitution cannot model the input.
pub fn expected(input: &[u8], limits: JsonLimits) -> Option<(Outcome, Option<JsonValue>)> {
    let Some((at, kind)) = wall(input, limits) else {
        return Some(reference(input, limits));
    };
    let prefix = &input[..at];
    // A size wall that cuts a character, or a number running into it.
    if core::str::from_utf8(prefix).is_err() {
        return None;
    }
    let is_number_byte = |b: &u8| b"-+.eE0123456789".contains(b);
    if matches!(kind, JsonErrorKind::LimitExceeded(_))
        && input.get(at).is_some_and(is_number_byte)
        && at > 0
        && input.get(at - 1).is_some_and(is_number_byte)
    {
        return None;
    }
    let mut cut = prefix.to_vec();
    cut.push(0x01);
    let (mut outcome, _) = reference(&cut, limits.with_max_input_bytes(usize::MAX));
    let Err(err) = &mut outcome.result else {
        panic!("a trailing 0x01 is always an error");
    };
    if err.offset == at {
        match err.kind {
            // Either blames the byte or not; the substitution cannot tell.
            JsonErrorKind::LoneSurrogate => return None,
            JsonErrorKind::UnexpectedByte
            | JsonErrorKind::TrailingData
            | JsonErrorKind::UnescapedControlCharacter
            | JsonErrorKind::InvalidEscape
            | JsonErrorKind::InvalidUnicodeEscape => {
                err.kind = kind;
                err.path = Some("$".into());
            }
            _ => {}
        }
    }
    Some((outcome, None))
}

/// Chunk size patterns every check runs.
pub const SIZES: &[&[usize]] = &[
    &[1],
    &[2],
    &[3],
    &[7],
    &[64],
    &[5, 1, 9, 2, 13, 3, 1, 1, 30],
];

/// Chunk size patterns for inputs over `LARGE` bytes, to keep test time
/// down. Feeding a large input one byte at a time is covered by the
/// linear-time test.
const LARGE_SIZES: &[&[usize]] = &[&[7], &[5, 1, 9, 2, 13, 3, 1, 1, 30]];

const LARGE: usize = 16 * 1024;

/// Runs `input` in every chunking and call pattern and checks the results
/// agree with each other and with the oracle.
pub fn check(input: &[u8], limits: JsonLimits) {
    let shown = String::from_utf8_lossy(input.get(..200).unwrap_or(input));
    let base = run_events(input, limits, &[usize::MAX], Drain::EachFeed);
    let sizes_list = if input.len() > LARGE {
        LARGE_SIZES
    } else {
        SIZES
    };
    for &sizes in sizes_list {
        // The call pattern matters most when chunks are small and uneven.
        let drains: &[Drain] = if sizes == [1] || sizes.len() > 1 {
            &[Drain::EachFeed, Drain::OncePerFeed, Drain::AtEnd]
        } else {
            &[Drain::EachFeed]
        };
        for &drain in drains {
            let run = run_events(input, limits, sizes, drain);
            assert_eq!(
                run, base,
                "chunking {sizes:?} {drain:?} differs for {shown:?}"
            );
        }
    }
    let mut snapshot_value = None;
    let snapshot_sizes: &[&[usize]] = if input.len() > LARGE {
        &[&[usize::MAX], &[5, 1, 9, 2, 13, 3, 1, 1, 30]]
    } else {
        &[&[usize::MAX], &[1], &[5, 1, 9, 2, 13, 3, 1, 1, 30]]
    };
    for sizes in snapshot_sizes {
        let (result, value) = run_snapshot(input, limits, sizes);
        assert_eq!(
            result, base.result,
            "snapshot run {sizes:?} differs for {shown:?}"
        );
        if result.is_ok() {
            if let Some(previous) = &snapshot_value {
                assert_eq!(value.as_ref(), Some(previous), "snapshot differs");
            }
            snapshot_value = value;
        }
    }
    if let Some((outcome, value)) = expected(input, limits) {
        assert_eq!(base, outcome, "PushStreamer and parse differ for {shown:?}");
        if let Some(value) = value {
            assert_eq!(
                snapshot_value,
                Some(value),
                "snapshot != parse for {shown:?}"
            );
        }
    }
}
