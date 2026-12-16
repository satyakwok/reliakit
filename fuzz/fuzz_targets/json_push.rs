//! `PushStreamer` against `parse`: the input split into arbitrary chunks, fed,
//! then finished, gives the same document or the same error. `snapshot()` is
//! read after every step and must never panic.
//!
//! For input that is valid UTF-8, has no byte-order mark and fits
//! `max_input_bytes`, the type's documentation promises the same error as
//! `parse_with_limits` (kind, offset, line, column and path). For other input
//! it documents where the two may report different errors, so there both must
//! fail, without comparing the errors.

#![no_main]

use libfuzzer_sys::arbitrary::{Result, Unstructured};
use libfuzzer_sys::fuzz_target;
use reliakit_json::{JsonError, JsonLimits, JsonValue, PushEvent, PushStreamer, parse_with_limits};

fuzz_target!(|data: &[u8]| {
    let mut u = Unstructured::new(data);
    let Ok(setup) = Setup::new(&mut u) else {
        return;
    };
    let input = u.take_rest();

    let expected = parse_with_limits(input, setup.limits);
    let actual = push(input, &setup);

    let clean = input.len() <= setup.limits.max_input_bytes()
        && core::str::from_utf8(input).is_ok()
        && !input.starts_with(&[0xEF, 0xBB, 0xBF]);
    if clean {
        assert_eq!(actual, expected);
    } else {
        assert!(expected.is_err());
        assert!(actual.is_err(), "parse: {expected:?}, push: {actual:?}");
    }
});

struct Setup {
    limits: JsonLimits,
    /// Chunk lengths, used in turn. 0 feeds an empty chunk.
    sizes: Vec<usize>,
    /// Read events one at a time with `next_event` instead of `advance`.
    events: bool,
}

impl Setup {
    fn new(u: &mut Unstructured<'_>) -> Result<Self> {
        let limits = if u.arbitrary()? {
            JsonLimits::new()
        } else {
            JsonLimits::new()
                .with_max_input_bytes(u.int_in_range(0..=4096)?)
                .with_max_depth(u.int_in_range(0..=16)?)
                .with_max_string_bytes(u.int_in_range(0..=32)?)
                .with_max_key_bytes(u.int_in_range(0..=32)?)
                .with_max_number_bytes(u.int_in_range(0..=16)?)
                .with_max_array_items(u.int_in_range(0..=16)?)
                .with_max_object_members(u.int_in_range(0..=16)?)
                .with_max_total_nodes(u.int_in_range(0..=64)?)
                .with_max_total_decoded_string_bytes(u.int_in_range(0..=128)?)
        };
        let count = u.int_in_range(1..=8)?;
        let mut sizes = Vec::with_capacity(count);
        for _ in 0..count {
            sizes.push(u.int_in_range(0..=64)?);
        }
        Ok(Self {
            limits,
            sizes,
            events: u.arbitrary()?,
        })
    }
}

fn push(input: &[u8], setup: &Setup) -> core::result::Result<JsonValue, JsonError> {
    let mut streamer = PushStreamer::with_snapshot(setup.limits);
    let mut rest = input;
    let mut turn = 0;
    while !rest.is_empty() {
        let mut size = setup.sizes[turn % setup.sizes.len()];
        turn += 1;
        if turn > 4 * input.len() + 8 {
            // Only empty chunks so far: feed the rest at once.
            size = rest.len();
        }
        let (chunk, after) = rest.split_at(size.min(rest.len()));
        rest = after;
        streamer.feed(chunk)?;
        let _ = streamer.snapshot();
        assert_eq!(step(&mut streamer, setup.events)?, PushEvent::NeedMoreData);
        let _ = streamer.snapshot();
    }
    streamer.finish()?;
    assert_eq!(step(&mut streamer, setup.events)?, PushEvent::Eof);
    Ok(streamer
        .snapshot()
        .cloned()
        .expect("a finished document has a snapshot"))
}

/// Parses what was fed so far; returns `NeedMoreData` or `Eof`.
fn step(streamer: &mut PushStreamer, events: bool) -> core::result::Result<PushEvent, JsonError> {
    if !events {
        return streamer.advance();
    }
    loop {
        match streamer.next_event()? {
            event @ (PushEvent::NeedMoreData | PushEvent::Eof) => return Ok(event),
            _ => {
                let _ = streamer.snapshot();
            }
        }
    }
}
