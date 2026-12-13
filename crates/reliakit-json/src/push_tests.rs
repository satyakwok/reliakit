//! Tests of `PushStreamer` against `parse` and `Streamer`.
//!
//! Most checks go through `push_oracle::check`, which runs an input in many
//! chunkings and call patterns and compares the results with `parse` and
//! `Streamer` (see `tests/support/push_oracle.rs`).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate as json;
use crate::stream::differential_tests::{INVALID, VALID, tight_limits};
use crate::{
    JsonErrorKind, JsonLimitKind, JsonLimits, JsonValue, PushEvent, PushStreamer,
    parse_with_limits, to_compact_string,
};

#[path = "../tests/support/push_oracle.rs"]
mod push_oracle;

use push_oracle::{Drain, Failure, Outcome, check, run_events, run_snapshot};

/// Deterministic xorshift, no crates.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn failure(kind: JsonErrorKind, offset: usize, line: usize, column: usize, path: &str) -> Failure {
    Failure {
        kind,
        offset,
        line,
        column,
        path: Some(path.into()),
    }
}

/// The next event after `finish`, which is never `NeedMoreData`. Failing
/// here, instead of waiting for `Eof` forever, keeps a broken `finish` from
/// hanging the tests.
fn next_after_finish(s: &mut PushStreamer) -> Result<PushEvent, crate::JsonError> {
    let event = s.next_event()?;
    assert_ne!(event, PushEvent::NeedMoreData, "NeedMoreData after finish");
    Ok(event)
}

/// Every chunking of `check`, plus every split into two chunks.
fn every_chunking(input: &[u8], limits: JsonLimits) -> Vec<Outcome> {
    let mut runs = Vec::new();
    for sizes in push_oracle::SIZES {
        runs.push(run_events(input, limits, sizes, Drain::EachFeed));
    }
    for at in 1..input.len() {
        runs.push(run_events(
            input,
            limits,
            &[at, usize::MAX],
            Drain::EachFeed,
        ));
    }
    runs
}

// ---------------------------------------------------------------------------
// Differential
// ---------------------------------------------------------------------------

#[test]
fn differential_corpus_agrees_with_parse() {
    for input in VALID.iter().chain(INVALID) {
        check(input, JsonLimits::default());
        check(input, tight_limits());
    }
}

#[test]
fn fuzz_agrees_with_parse() {
    // The same byte mix as the streamer's fuzz test.
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let alphabet = b"{}[]\":,0123456789-+.eEtruefalsn \t\n\\/u";
    let mut modelled = 0;
    for _ in 0..1_500 {
        let len = rng.below(40);
        let input: Vec<u8> = (0..len)
            .map(|_| {
                let r = rng.next();
                if r & 7 == 0 {
                    (r >> 8) as u8
                } else {
                    alphabet[((r >> 8) as usize) % alphabet.len()]
                }
            })
            .collect();
        check(&input, JsonLimits::default());
        check(&input, tight_limits());
        modelled += usize::from(push_oracle::expected(&input, JsonLimits::default()).is_some());
    }
    // Most inputs get an exact expectation, not only the consistency checks.
    assert!(modelled > 1_400, "only {modelled} of 1500 modelled");
}

/// A random valid document.
fn random_document(rng: &mut Rng, depth: usize, out: &mut String) {
    let pick = if depth == 0 {
        4 + rng.below(6)
    } else {
        rng.below(10)
    };
    match pick {
        0 | 1 => {
            out.push('[');
            for i in 0..rng.below(4) {
                if i > 0 {
                    out.push_str(if rng.below(2) == 0 { "," } else { " , " });
                }
                random_document(rng, depth - 1, out);
            }
            out.push(']');
        }
        2 | 3 => {
            out.push('{');
            for i in 0..rng.below(4) {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&format!("\"k{i}\""));
                out.push_str(if rng.below(2) == 0 { ":" } else { " :\n " });
                random_document(rng, depth - 1, out);
            }
            out.push('}');
        }
        4 => out.push_str(["true", "false", "null"][rng.below(3)]),
        5 | 6 => {
            out.push_str(["0", "-0", "12", "-3.25", "1e5", "6.02E+23", "-0.5e-10"][rng.below(7)])
        }
        _ => {
            out.push('"');
            for _ in 0..rng.below(6) {
                out.push_str(
                    [
                        "a",
                        "xyz",
                        "\\n",
                        "\\\"",
                        "\\\\",
                        "\\u00e9",
                        "\\ud83d\\ude00",
                        "\u{e9}",
                        "\u{20ac}",
                        "\u{1d11e}",
                    ][rng.below(10)],
                );
            }
            out.push('"');
        }
    }
}

#[test]
fn random_documents_and_mutations_agree_with_parse() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut modelled = 0;
    for _ in 0..400 {
        let mut doc = String::new();
        random_document(&mut rng, 3, &mut doc);
        let bytes = doc.into_bytes();
        check(&bytes, JsonLimits::default());
        check(&bytes, tight_limits());

        // Mutated copies: a flipped byte, a truncation, an inserted byte, and
        // invalid UTF-8.
        let at = rng.below(bytes.len());
        let mut flipped = bytes.clone();
        flipped[at] ^= 1 << rng.below(8);
        let truncated = bytes[..at].to_vec();
        let mut inserted = bytes.clone();
        inserted.insert(at, b"{}[],:\" x\\"[rng.below(10)]);
        let mut invalid = bytes.clone();
        invalid.insert(at, [0xFF, 0xC3, 0xE2, 0x80][rng.below(4)]);
        for input in [flipped, truncated, inserted, invalid] {
            check(&input, JsonLimits::default());
            check(&input, tight_limits());
            modelled += usize::from(push_oracle::expected(&input, JsonLimits::default()).is_some());
        }
    }
    assert!(modelled > 1_500, "only {modelled} of 1600 modelled");
}

#[test]
fn every_split_point_agrees_with_parse() {
    let deep_ok = format!("{}{}", "[".repeat(64), "]".repeat(64));
    let deep_over = format!("{}{}", "[".repeat(65), "]".repeat(65));
    let documents: Vec<Vec<u8>> = vec![
        b"\"caf\\u00e9\"".to_vec(),
        b"[\"\\ud83d\\ude00\"]".to_vec(),
        "[\"\u{e9}\", \"\u{20ac}\", \"\u{1f600}\"]"
            .as_bytes()
            .to_vec(),
        b"-0.5e+10".to_vec(),
        b"[0, -0, -0.5e+10]".to_vec(),
        b"[true, false, null]".to_vec(),
        deep_ok.into_bytes(),
        deep_over.into_bytes(),
        b"[]".to_vec(),
        b"{}".to_vec(),
        b" { } ".to_vec(),
        b"{\"a\": 1, \"a\": 2}".to_vec(),
        b"\xEF\xBB\xBF1".to_vec(),
        b"\xEF\xBB\xBF[1]".to_vec(),
    ];
    for doc in &documents {
        let expected = push_oracle::expected(doc, JsonLimits::default())
            .expect("the oracle models these")
            .0;
        for run in every_chunking(doc, JsonLimits::default()) {
            assert_eq!(run, expected, "{:?}", String::from_utf8_lossy(doc));
        }
        check(doc, JsonLimits::default());
    }
}

#[test]
fn duplicate_keys_in_small_and_large_objects() {
    for n in [1, 31, 32, 33, 40] {
        let members: Vec<String> = (0..n).map(|i| format!("\"k{i}\":{i}")).collect();
        let unique = format!("{{{}}}", members.join(","));
        check(unique.as_bytes(), JsonLimits::default());
        for dup in [0, n / 2, n - 1] {
            let doc = format!("{{{},\"k{dup}\":0}}", members.join(","));
            check(doc.as_bytes(), JsonLimits::default());
            let run = run_events(doc.as_bytes(), JsonLimits::default(), &[3], Drain::EachFeed);
            assert_eq!(run.result.unwrap_err().kind, JsonErrorKind::DuplicateKey);
        }
    }
}

#[test]
fn bom_split_one_two_and_two_one() {
    let bom_error = failure(JsonErrorKind::InvalidUtf8, 0, 1, 1, "$");
    for sizes in [&[1, 2, usize::MAX][..], &[2, 1, usize::MAX], &[1], &[3]] {
        let run = run_events(
            b"\xEF\xBB\xBF{}",
            JsonLimits::default(),
            sizes,
            Drain::EachFeed,
        );
        assert_eq!(run.events, []);
        assert_eq!(run.result, Err(bom_error.clone()));
    }
    // Before the third byte arrives, the BOM is not decided yet.
    let mut s = PushStreamer::new(JsonLimits::default());
    s.feed(b"\xEF\xBB").unwrap();
    assert_eq!(s.next_event().unwrap(), PushEvent::NeedMoreData);
    s.feed(b"\xBF").unwrap();
    assert_eq!(
        s.next_event().unwrap_err().kind(),
        &JsonErrorKind::InvalidUtf8
    );
}

// ---------------------------------------------------------------------------
// Limits
// ---------------------------------------------------------------------------

#[test]
fn every_limit_trips_like_parse() {
    let d = JsonLimits::default;
    let cases: &[(JsonLimits, &[&[u8]])] = &[
        (
            d().with_max_depth(2),
            &[b"[[1]]", b"[[[1]]]", b"{\"a\":{\"b\":{}}}"],
        ),
        (
            d().with_max_string_bytes(3),
            &[
                b"\"abc\"",
                b"\"abcd\"",
                b"[\"ab\\u00e9\"]",
                "\"a\u{e9}x\"".as_bytes(),
                "\"\u{20ac}\u{20ac}\"".as_bytes(),
                b"\"abcd",
            ],
        ),
        (
            d().with_max_key_bytes(2),
            &[b"{\"ab\":1}", b"{\"abc\":1}", b"{\"a\\n\\t\":1}"],
        ),
        (
            d().with_max_number_bytes(3),
            &[b"123", b"1234", b"[-12.5]", b"[1e+5]"],
        ),
        (
            d().with_max_array_items(2),
            &[b"[1,2]", b"[1,2,3]", b"[1,2,]", b"[1,2,"],
        ),
        (
            d().with_max_object_members(1),
            &[b"{\"a\":1}", b"{\"a\":1,\"b\":2}"],
        ),
        (
            d().with_max_total_nodes(3),
            &[b"[1,2]", b"[1,2,3]", b"{\"a\":[]}", b"[[[]]]"],
        ),
        (d().with_max_total_nodes(0), &[b"", b" ", b"1"]),
        (
            d().with_max_total_decoded_string_bytes(4),
            &[b"[\"ab\",\"cd\"]", b"[\"ab\",\"cde\"]", b"{\"abc\":\"de\"}"],
        ),
    ];
    for (limits, inputs) in cases {
        for input in *inputs {
            check(input, *limits);
        }
    }
}

#[test]
fn input_bytes_trips_at_the_first_byte_over_the_limit() {
    let limits = JsonLimits::default().with_max_input_bytes(5);
    // Fits exactly.
    check(b"[1,2]", limits);
    // A number cut by the limit: the byte after it is needed.
    for input in [&b"12345678"[..], b"[1,2345"] {
        let base = run_events(input, limits, &[usize::MAX], Drain::EachFeed);
        assert_eq!(
            base.result,
            Err(failure(
                JsonErrorKind::LimitExceeded(JsonLimitKind::InputBytes),
                5,
                1,
                6,
                "$"
            ))
        );
        for run in every_chunking(input, limits) {
            assert_eq!(run, base);
        }
    }
    // A number that ends right before the limit is complete.
    let run = run_events(b"[1234]", limits, &[1], Drain::EachFeed);
    assert_eq!(
        run.events,
        [
            PushEvent::ArrayStart(0),
            PushEvent::Number(crate::JsonNumber::new("1234").unwrap())
        ]
    );
    // Bytes beyond the limit are dropped, not stored.
    let mut s = PushStreamer::new(limits);
    s.feed(&[b' '; 1000]).unwrap();
    s.feed(&[b' '; 1000]).unwrap();
    assert!(alloc::format!("{s:?}").contains("buffered: 6"));
}

// ---------------------------------------------------------------------------
// Differences from parse, one test each
// ---------------------------------------------------------------------------

fn assert_difference(
    input: &[u8],
    limits: JsonLimits,
    parse_error: Failure,
    push_events: &[PushEvent],
    push_error: Failure,
) {
    let parsed = parse_with_limits(input, limits).unwrap_err();
    assert_eq!(Failure::from(&parsed), parse_error, "parse");
    for run in every_chunking(input, limits) {
        assert_eq!(run.events, push_events);
        assert_eq!(run.result, Err(push_error.clone()));
    }
    check(input, limits);
}

#[test]
fn difference_input_bytes_offset() {
    assert_difference(
        b"[1, 2]",
        JsonLimits::default().with_max_input_bytes(3),
        failure(
            JsonErrorKind::LimitExceeded(JsonLimitKind::InputBytes),
            0,
            1,
            1,
            "$",
        ),
        &[
            PushEvent::ArrayStart(0),
            PushEvent::Number(crate::JsonNumber::new("1").unwrap()),
        ],
        failure(
            JsonErrorKind::LimitExceeded(JsonLimitKind::InputBytes),
            3,
            1,
            4,
            "$",
        ),
    );
}

#[test]
fn difference_earlier_grammar_error_wins_over_invalid_utf8() {
    assert_difference(
        b"[1,]\xFF",
        JsonLimits::default(),
        failure(JsonErrorKind::InvalidUtf8, 4, 1, 5, "$"),
        &[
            PushEvent::ArrayStart(0),
            PushEvent::Number(crate::JsonNumber::new("1").unwrap()),
        ],
        failure(JsonErrorKind::UnexpectedByte, 3, 1, 4, "$[1]"),
    );
}

#[test]
fn difference_error_found_without_reading_the_invalid_byte_wins() {
    assert_difference(
        b"\"abc\xFF",
        JsonLimits::default().with_max_string_bytes(2),
        failure(JsonErrorKind::InvalidUtf8, 4, 1, 5, "$"),
        &[],
        failure(
            JsonErrorKind::LimitExceeded(JsonLimitKind::StringBytes),
            4,
            1,
            5,
            "$",
        ),
    );
}

#[test]
fn difference_earlier_error_wins_over_a_byte_order_mark() {
    assert_difference(
        b"\xEF\xBB\xBF1",
        JsonLimits::default().with_max_total_nodes(0),
        failure(JsonErrorKind::InvalidUtf8, 0, 1, 1, "$"),
        &[],
        failure(
            JsonErrorKind::LimitExceeded(JsonLimitKind::TotalNodes),
            0,
            1,
            1,
            "$",
        ),
    );
}

#[test]
fn difference_events_before_the_invalid_byte() {
    assert!(crate::Streamer::new(b"[1,\xFF", JsonLimits::default()).is_err());
    assert_difference(
        b"[1,\xFF",
        JsonLimits::default(),
        failure(JsonErrorKind::InvalidUtf8, 3, 1, 4, "$"),
        &[
            PushEvent::ArrayStart(0),
            PushEvent::Number(crate::JsonNumber::new("1").unwrap()),
        ],
        failure(JsonErrorKind::InvalidUtf8, 3, 1, 4, "$"),
    );
}

#[test]
fn without_the_difference_the_error_is_parse_error() {
    // A byte-order mark with no earlier error, and invalid UTF-8 inside a
    // string with no earlier error.
    for input in [
        &b"\xEF\xBB\xBF1"[..],
        b"\"ab\xFFc\"",
        b"\"ab\xC3",
        b"[\"\xE2\x82\"]",
    ] {
        let parsed = parse_with_limits(input, JsonLimits::default()).unwrap_err();
        for run in every_chunking(input, JsonLimits::default()) {
            assert_eq!(run.result, Err(Failure::from(&parsed)));
        }
    }
}

// ---------------------------------------------------------------------------
// Truncation, trailing data, latching, misuse
// ---------------------------------------------------------------------------

#[test]
fn truncated_input_needs_more_data_until_finish() {
    let inputs: &[&[u8]] = &[
        b"",
        b" ",
        b"[",
        b"{\"a\"",
        b"{\"a\":",
        b"\"ab",
        b"\"a\\",
        b"\"\\u00",
        b"\"\\ud83d",
        b"\"\\ud83d\\",
        b"\"\\ud83d\\u",
        b"tru",
        b"-",
        b"12",
        b"\"\xC3",
        b"[1]",
    ];
    for input in inputs {
        let mut s = PushStreamer::new(JsonLimits::default());
        s.feed(input).unwrap();
        while s.next_event().unwrap() != PushEvent::NeedMoreData {}
        assert_eq!(s.next_event().unwrap(), PushEvent::NeedMoreData);
        s.finish().unwrap();
        let mut result = Ok(());
        loop {
            match s.next_event() {
                Ok(PushEvent::Eof) => break,
                Ok(PushEvent::NeedMoreData) => panic!("NeedMoreData after finish"),
                Ok(_) => {}
                Err(err) => {
                    result = Err(err);
                    break;
                }
            }
        }
        assert_eq!(
            result,
            parse_with_limits(input, JsonLimits::default()).map(|_| ()),
            "{:?}",
            String::from_utf8_lossy(input)
        );
    }
}

#[test]
fn empty_input_is_unexpected_eof_at_zero() {
    let mut s = PushStreamer::new(JsonLimits::default());
    s.finish().unwrap();
    let err = s.next_event().unwrap_err();
    assert_eq!(
        err,
        parse_with_limits(b"", JsonLimits::default()).unwrap_err()
    );
    assert_eq!(
        (err.kind(), err.offset()),
        (&JsonErrorKind::UnexpectedEof, 0)
    );
}

#[test]
fn complete_root_waits_for_finish_then_eof_repeats() {
    let mut s = PushStreamer::new(JsonLimits::default());
    s.feed(b"[] ").unwrap();
    assert_eq!(s.next_event().unwrap(), PushEvent::ArrayStart(0));
    assert_eq!(s.next_event().unwrap(), PushEvent::ArrayEnd(1));
    assert_eq!(s.next_event().unwrap(), PushEvent::NeedMoreData);
    s.feed(b"\n x").unwrap();
    let err = s.next_event().unwrap_err();
    assert_eq!(
        (err.kind(), err.offset(), err.line(), err.column()),
        (&JsonErrorKind::TrailingData, 5, 2, 2)
    );

    let mut s = PushStreamer::new(JsonLimits::default());
    s.feed(b"7").unwrap();
    assert_eq!(s.next_event().unwrap(), PushEvent::NeedMoreData);
    s.finish().unwrap();
    s.finish().unwrap();
    assert!(matches!(s.next_event().unwrap(), PushEvent::Number(_)));
    for _ in 0..3 {
        assert_eq!(s.next_event().unwrap(), PushEvent::Eof);
        assert_eq!(s.advance().unwrap(), PushEvent::Eof);
    }
}

#[test]
fn errors_are_latched_by_every_method() {
    let mut s = PushStreamer::with_snapshot(JsonLimits::default());
    s.feed(b"[1, x").unwrap();
    assert_eq!(s.next_event().unwrap(), PushEvent::ArrayStart(0));
    let err = s.advance().unwrap_err();
    assert_eq!(err.kind(), &JsonErrorKind::UnexpectedByte);
    assert_eq!(s.next_event(), Err(err.clone()));
    assert_eq!(s.advance(), Err(err.clone()));
    assert_eq!(s.feed(b"]"), Err(err.clone()));
    assert_eq!(s.finish(), Err(err.clone()));
    // The snapshot stays as it was.
    assert_eq!(to_compact_string(s.snapshot().unwrap()), "[1]");
}

#[test]
fn feed_after_finish_is_an_error_and_latched() {
    for chunk in [&b""[..], b"]"] {
        let mut s = PushStreamer::new(JsonLimits::default());
        s.feed(b"[1,\n 2").unwrap();
        s.finish().unwrap();
        let err = s.feed(chunk).unwrap_err();
        assert_eq!(err.kind(), &JsonErrorKind::FeedAfterFinish);
        assert_eq!((err.offset(), err.line(), err.column()), (6, 2, 3));
        assert_eq!(err.path(), None);
        assert_eq!(
            err.to_string(),
            "input fed after finish at byte 6, line 2, column 3"
        );
        assert_eq!(s.next_event(), Err(err.clone()));
        assert_eq!(s.finish(), Err(err));
    }
}

#[test]
fn random_call_patterns_give_the_same_result() {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for _ in 0..300 {
        let mut doc = String::new();
        random_document(&mut rng, 3, &mut doc);
        let input = doc.into_bytes();
        let base = run_events(
            &input,
            JsonLimits::default(),
            &[usize::MAX],
            Drain::EachFeed,
        );

        let mut s = PushStreamer::new(JsonLimits::default());
        let mut events = Vec::new();
        let mut rest = &input[..];
        while !rest.is_empty() {
            let (chunk, tail) = rest.split_at(1 + rng.below(rest.len().min(8)));
            rest = tail;
            s.feed(chunk).unwrap();
            for _ in 0..rng.below(3) {
                match s.next_event().unwrap() {
                    PushEvent::NeedMoreData => break,
                    event => events.push(event),
                }
            }
        }
        s.finish().unwrap();
        loop {
            match next_after_finish(&mut s).unwrap() {
                PushEvent::Eof => break,
                event => events.push(event),
            }
        }
        assert_eq!(
            Outcome {
                events,
                result: Ok(())
            },
            base
        );
    }
}

#[test]
fn random_interleavings_with_advance_give_the_same_result() {
    let mut rng = Rng(0x5851_F42D_4C95_7F2D);
    for round in 0..300 {
        let mut doc = String::new();
        random_document(&mut rng, 3, &mut doc);
        let mut input = doc.into_bytes();
        // Every third input is corrupted, to compare errors too.
        if round % 3 == 0 {
            let at = rng.below(input.len());
            input[at] = b"x]}\":,\xFF"[rng.below(7)];
        }
        let (expected, expected_value) = run_snapshot(&input, JsonLimits::default(), &[usize::MAX]);

        let mut s = PushStreamer::with_snapshot(JsonLimits::default());
        let mut rest = &input[..];
        let result = (|| {
            while !rest.is_empty() {
                let (chunk, tail) = rest.split_at(1 + rng.below(rest.len().min(8)));
                rest = tail;
                s.feed(chunk)?;
                for _ in 0..rng.below(3) {
                    if rng.below(2) == 0 {
                        s.advance()?;
                    } else {
                        s.next_event()?;
                    }
                }
            }
            s.finish()?;
            while next_after_finish(&mut s)? != PushEvent::Eof {}
            Ok(())
        })();
        let result = result.map_err(|err: crate::JsonError| Failure::from(&err));
        assert_eq!(result, expected, "{:?}", String::from_utf8_lossy(&input));
        if result.is_ok() {
            assert_eq!(s.snapshot().cloned(), expected_value);
        }
    }
}

#[test]
fn walls_the_oracle_does_not_model() {
    // A high surrogate escape followed by the wall: the byte is blamed, so
    // the wall error is reported.
    let cases: &[(&[u8], JsonLimits, Failure)] = &[
        (
            b"\"\\ud800\xFF\"",
            JsonLimits::default(),
            failure(JsonErrorKind::InvalidUtf8, 7, 1, 8, "$"),
        ),
        (
            b"\"\\ud800x\"",
            JsonLimits::default().with_max_input_bytes(7),
            failure(
                JsonErrorKind::LimitExceeded(JsonLimitKind::InputBytes),
                7,
                1,
                8,
                "$",
            ),
        ),
        (
            b"[\"\\ud800\\\xFF\"]",
            JsonLimits::default(),
            failure(JsonErrorKind::InvalidUtf8, 9, 1, 10, "$"),
        ),
        // A valid character after a high surrogate is a lone surrogate.
        (
            "\"\\ud800\u{e9}\"".as_bytes(),
            JsonLimits::default(),
            failure(JsonErrorKind::LoneSurrogate, 7, 1, 8, "$"),
        ),
        // The size wall cuts a two-byte character.
        (
            "[\"\u{e9}\"]".as_bytes(),
            JsonLimits::default().with_max_input_bytes(3),
            failure(
                JsonErrorKind::LimitExceeded(JsonLimitKind::InputBytes),
                3,
                1,
                4,
                "$",
            ),
        ),
        // A misplaced character cut by the size wall: classifying it needs
        // the byte beyond the limit.
        (
            "[\u{e9}]".as_bytes(),
            JsonLimits::default().with_max_input_bytes(2),
            failure(
                JsonErrorKind::LimitExceeded(JsonLimitKind::InputBytes),
                2,
                1,
                3,
                "$",
            ),
        ),
        // A string running into the size wall.
        (
            b"\"abcdef\"",
            JsonLimits::default().with_max_input_bytes(3),
            failure(
                JsonErrorKind::LimitExceeded(JsonLimitKind::InputBytes),
                3,
                1,
                4,
                "$",
            ),
        ),
    ];
    for (input, limits, expected) in cases {
        for run in every_chunking(input, *limits) {
            assert_eq!(
                run.result.as_ref(),
                Err(expected),
                "{:?}",
                String::from_utf8_lossy(input)
            );
        }
        check(input, *limits);
    }
}

#[test]
fn misplaced_valid_character_before_invalid_utf8_is_unexpected_byte() {
    // The blamed character is valid; the invalid byte after it is not read.
    let input = b"[\xC3\xA9\xFF]";
    for run in every_chunking(input, JsonLimits::default()) {
        assert_eq!(
            run.result,
            Err(failure(JsonErrorKind::UnexpectedByte, 1, 1, 2, "$[0]"))
        );
    }
    check(input, JsonLimits::default());
}

#[test]
fn truncated_character_in_a_string_fails_before_finish() {
    // The quote after a lead byte decides it: no need to wait for finish.
    for chunks in [&[&b"\"a\xC3"[..], b"\""][..], &[b"\"a\xC3\""]] {
        let mut s = PushStreamer::new(JsonLimits::default());
        for chunk in chunks {
            s.feed(chunk).unwrap();
        }
        let err = s.next_event().unwrap_err();
        assert_eq!(
            Failure::from(&err),
            failure(JsonErrorKind::InvalidUtf8, 2, 1, 3, "$")
        );
        assert_eq!(
            err,
            parse_with_limits(b"\"a\xC3\"", JsonLimits::default()).unwrap_err()
        );
    }
}

// ---------------------------------------------------------------------------
// Snapshot
// ---------------------------------------------------------------------------

/// The snapshot after feeding `prefix` and calling `advance`, in compact
/// text.
fn snapshot_of(prefix: &[u8]) -> Option<String> {
    let mut s = PushStreamer::with_snapshot(JsonLimits::default());
    s.feed(prefix).unwrap();
    let _ = s.advance();
    s.snapshot().map(to_compact_string)
}

#[test]
fn snapshot_table() {
    let cases: &[(&[u8], Option<&str>)] = &[
        // Before the root value.
        (b"", None),
        (b"  \n", None),
        // Open containers.
        (b"[", Some("[]")),
        (b"{", Some("{}")),
        (b"[[{", Some("[[{}]]")),
        // A key appears when its value starts.
        (b"{\"a", Some("{}")),
        (b"{\"a\"", Some("{}")),
        (b"{\"a\": ", Some("{}")),
        (b"{\"a\": \"", Some("{\"a\":\"\"}")),
        (b"{\"a\": [", Some("{\"a\":[]}")),
        // A string grows; partial escapes are held back.
        (b"\"ab", Some("\"ab\"")),
        (b"\"ab\\", Some("\"ab\"")),
        (b"\"ab\\n", Some("\"ab\\n\"")),
        (b"\"ab\\u", Some("\"ab\"")),
        (b"\"ab\\u0", Some("\"ab\"")),
        (b"\"ab\\u00", Some("\"ab\"")),
        (b"\"ab\\u00e", Some("\"ab\"")),
        (b"\"ab\\u00e9", Some("\"ab\u{e9}\"")),
        (b"\"ab\\ud83d", Some("\"ab\"")),
        (b"\"ab\\ud83d\\", Some("\"ab\"")),
        (b"\"ab\\ud83d\\ude0", Some("\"ab\"")),
        (b"\"ab\\ud83d\\ude00", Some("\"ab\u{1f600}\"")),
        // A split UTF-8 character is held back.
        (b"\"a\xC3", Some("\"a\"")),
        (b"\"a\xC3\xA9", Some("\"a\u{e9}\"")),
        (b"\"a\xF0\x9F", Some("\"a\"")),
        (b"\"a\xF0\x9F\x98", Some("\"a\"")),
        (b"\"a\xF0\x9F\x98\x80", Some("\"a\u{1f600}\"")),
        // Numbers only when complete.
        (b"-", None),
        (b"12", None),
        (b"[-", Some("[]")),
        (b"[1", Some("[]")),
        (b"[1.", Some("[]")),
        (b"[1e", Some("[]")),
        (b"[1e+", Some("[]")),
        (b"[12", Some("[]")),
        (b"[12,", Some("[12]")),
        (b"[12]", Some("[12]")),
        (b"{\"a\":1", Some("{}")),
        (b"{\"a\":1,", Some("{\"a\":1}")),
        // Literals only when complete.
        (b"[tru", Some("[]")),
        (b"[true", Some("[true]")),
        (b"[nul", Some("[]")),
        (b"[null", Some("[null]")),
        (b"{\"a\":fals", Some("{}")),
        // Nested.
        (
            b"{\"a\":{\"b\":[1,{\"c\":\"d",
            Some("{\"a\":{\"b\":[1,{\"c\":\"d\"}]}}"),
        ),
        // After an error the snapshot stays as it was.
        (b"[\"abc\" x", Some("[\"abc\"]")),
        (b"{\"a\":1,\"a\":", Some("{\"a\":1}")),
    ];
    for (prefix, expected) in cases {
        assert_eq!(
            snapshot_of(prefix).as_deref(),
            *expected,
            "{:?}",
            String::from_utf8_lossy(prefix)
        );
    }
    // A root number appears at finish.
    let mut s = PushStreamer::with_snapshot(JsonLimits::default());
    s.feed(b"12").unwrap();
    assert_eq!(s.advance().unwrap(), PushEvent::NeedMoreData);
    assert!(s.snapshot().is_none());
    s.finish().unwrap();
    assert_eq!(s.advance().unwrap(), PushEvent::Eof);
    assert_eq!(
        s.snapshot(),
        Some(&JsonValue::Number(crate::JsonNumber::new("12").unwrap()))
    );
    // Without snapshot there is none.
    let mut s = PushStreamer::new(JsonLimits::default());
    s.feed(b"[1]").unwrap();
    let _ = s.advance();
    assert!(s.snapshot().is_none());
}

/// A tool call whose `content` is a long multi-line string with escapes and
/// non-ASCII text.
fn tool_call() -> Vec<u8> {
    let mut content = String::new();
    for i in 0..60 {
        content.push_str(&format!(
            "fn step_{i}() {{\n\tprintln!(\"h\u{e9}llo {i} \u{2192} \\\\ \u{1f600}\");\n}}\n"
        ));
    }
    let encoded = to_compact_string(&JsonValue::String(content));
    // Add JSON escapes the encoder does not write.
    let encoded = format!(
        "{}\\u00e9\\ud83d\\ude00\\/end\"",
        &encoded[..encoded.len() - 1]
    );
    format!(
        "{{\"name\":\"write_file\",\"arguments\":{{\"path\":\"src/main.rs\",\"content\":{encoded}}}}}"
    )
    .into_bytes()
}

fn content(value: Option<&JsonValue>) -> Option<String> {
    value?
        .as_object()?
        .get("arguments")?
        .as_object()?
        .get("content")?
        .as_str()
        .map(ToString::to_string)
}

#[test]
fn llm_tool_call_content_grows_and_ends_equal_to_parse() {
    let input = tool_call();
    let parsed = crate::parse(&input).unwrap();
    for size in 1..=50 {
        let mut s = PushStreamer::with_snapshot(JsonLimits::default());
        let mut previous = String::new();
        for chunk in input.chunks(size) {
            s.feed(chunk).unwrap();
            assert_eq!(s.advance().unwrap(), PushEvent::NeedMoreData);
            if let Some(now) = content(s.snapshot()) {
                assert!(now.starts_with(&previous), "content shrank at size {size}");
                previous = now;
            }
        }
        s.finish().unwrap();
        assert_eq!(s.advance().unwrap(), PushEvent::Eof);
        assert_eq!(s.snapshot(), Some(&parsed), "size {size}");
    }
    check(&input, JsonLimits::default());
}

// ---------------------------------------------------------------------------
// Linear time
// ---------------------------------------------------------------------------

/// A 1 MiB string of mixed text, escapes and non-ASCII characters.
fn long_string() -> Vec<u8> {
    let mut s = String::from("\"");
    let pieces = [
        "plain text ",
        "\\n",
        "\\\"",
        "\u{e9}",
        "\u{20ac}",
        "\u{1f600}",
        "\\u00e9",
    ];
    let mut i = 0;
    while s.len() < (1 << 20) {
        s.push_str(pieces[i % pieces.len()]);
        i += 1;
    }
    s.push('"');
    s.into_bytes()
}

#[test]
fn one_byte_at_a_time_is_linear() {
    let input = long_string();
    let n = input.len();
    let limits = JsonLimits::default()
        .with_max_input_bytes(2 << 20)
        .with_max_string_bytes(2 << 20)
        .with_max_total_decoded_string_bytes(2 << 20);

    let mut s = PushStreamer::new(limits);
    let mut strings = 0;
    for b in &input {
        s.feed(core::slice::from_ref(b)).unwrap();
        loop {
            match s.next_event().unwrap() {
                PushEvent::NeedMoreData => break,
                PushEvent::String(_) => strings += 1,
                other => panic!("unexpected {other:?}"),
            }
        }
    }
    s.finish().unwrap();
    assert_eq!(s.next_event().unwrap(), PushEvent::Eof);
    assert_eq!(strings, 1);
    assert!(
        s.inspected() <= 4 * n + 64,
        "inspected {} bytes for {n}",
        s.inspected()
    );

    let mut s = PushStreamer::with_snapshot(limits);
    let mut calls = 0;
    for b in &input {
        s.feed(core::slice::from_ref(b)).unwrap();
        s.advance().unwrap();
        calls += 1;
    }
    s.finish().unwrap();
    s.advance().unwrap();
    calls += 1;
    assert!(s.inspected() <= 4 * n + 64, "inspected {}", s.inspected());
    assert!(
        s.walks() <= calls + 2,
        "{} walks for {calls} calls",
        s.walks()
    );
    assert_eq!(
        s.snapshot(),
        Some(&parse_with_limits(&input, limits).unwrap())
    );
}

#[test]
fn parsed_bytes_are_dropped() {
    // 1 MiB of array items, fed 10 bytes at a time and drained each time:
    // the buffer never holds more than a few chunks.
    let limits = JsonLimits::default()
        .with_max_input_bytes(4 << 20)
        .with_max_array_items(1 << 20)
        .with_max_total_nodes(1 << 20);
    let mut s = PushStreamer::new(limits);
    s.feed(b"[").unwrap();
    let mut peak = 0;
    let chunk = b"12345678, ";
    for _ in 0..(1 << 20) / chunk.len() {
        s.feed(chunk).unwrap();
        peak = peak.max(s.held());
        while s.next_event().unwrap() != PushEvent::NeedMoreData {}
    }
    assert!(peak <= 4 * chunk.len(), "peak buffer {peak}");
}

#[test]
fn partly_parsed_buffer_is_compacted() {
    // The caller stops pulling with a few bytes left, so every feed finds a
    // parsed head and an unparsed tail in the buffer.
    let limits = JsonLimits::default()
        .with_max_input_bytes(4 << 20)
        .with_max_array_items(1 << 20)
        .with_max_total_nodes(1 << 20);
    let mut s = PushStreamer::new(limits);
    s.feed(b"[").unwrap();
    let chunk = b"11, 22, 33, ";
    let mut peak = 0;
    for _ in 0..10_000 {
        s.feed(chunk).unwrap();
        peak = peak.max(s.held());
        while s.unparsed() > 4 {
            assert_ne!(s.next_event().unwrap(), PushEvent::NeedMoreData);
        }
    }
    // The unparsed tail is at most 4 bytes before a feed, so the buffer
    // holds at most a chunk plus twice that.
    assert!(peak <= chunk.len() + 8, "peak buffer {peak}");
}

#[test]
fn whole_document_is_inspected_about_once() {
    let input = tool_call();
    let mut s = PushStreamer::new(JsonLimits::default());
    s.feed(&input).unwrap();
    s.finish().unwrap();
    while next_after_finish(&mut s).unwrap() != PushEvent::Eof {}
    assert!(s.inspected() <= 3 * input.len() + 64, "{}", s.inspected());
}
