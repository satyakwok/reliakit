//! Differential tests: `parse()` and `Streamer` must agree on every input.
//!
//! "Agree" means:
//! - both accept, and the events rebuild exactly the value `parse` returns, or
//! - both reject, with the same `JsonErrorKind`, offset, line and column.
//!
//! Everything goes through `assert_agree`, so each test below is just
//! "which inputs / limits do we feed it".

use super::*;

use crate::parse::parse_with_limits;
use crate::value::JsonObject;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Open container while rebuilding a value from events.
enum Frame {
    Array(Vec<JsonValue>),
    Object(JsonObject, Option<String>),
}

/// Runs the streamer to `Eof`, decoding every string/number, and rebuilds the
/// document as a `JsonValue`.
fn stream_value(input: &[u8], limits: JsonLimits) -> Result<JsonValue, JsonError> {
    let mut s = Streamer::new(input, limits)?;
    let mut stack: Vec<Frame> = Vec::new();
    let mut root: Option<JsonValue> = None;

    loop {
        // `Some(value)` once an event completes a value.
        let finished = match s.next_event()? {
            JsonEvent::ArrayStart(_) => {
                stack.push(Frame::Array(Vec::new()));
                None
            }
            JsonEvent::ObjectStart(_) => {
                stack.push(Frame::Object(JsonObject::new(), None));
                None
            }
            JsonEvent::Key(key) => {
                if let Some(Frame::Object(_, pending)) = stack.last_mut() {
                    *pending = Some(key);
                }
                None
            }
            JsonEvent::ArrayEnd(_) => match stack.pop() {
                Some(Frame::Array(items)) => Some(JsonValue::Array(items)),
                _ => panic!("ArrayEnd without an open array"),
            },
            JsonEvent::ObjectEnd(_) => match stack.pop() {
                Some(Frame::Object(object, _)) => Some(JsonValue::Object(object)),
                _ => panic!("ObjectEnd without an open object"),
            },
            JsonEvent::String(token) => Some(JsonValue::String(s.decode_string(token))),
            JsonEvent::Number(token) => Some(JsonValue::Number(s.decode_number(token))),
            JsonEvent::Bool(b) => Some(JsonValue::Bool(b)),
            JsonEvent::Null => Some(JsonValue::Null),
            JsonEvent::Eof => return Ok(root.expect("Eof before a root value")),
        };

        if let Some(value) = finished {
            match stack.last_mut() {
                Some(Frame::Array(items)) => items.push(value),
                Some(Frame::Object(object, pending)) => {
                    object.insert(pending.take().expect("value without a key"), value);
                }
                None => root = Some(value),
            }
        }
    }
}

/// Runs the streamer to `Eof` and never decodes anything. Whatever it
/// reports, it reported from the scan alone.
fn stream_without_decoding(input: &[u8], limits: JsonLimits) -> Result<(), JsonError> {
    let mut s = Streamer::new(input, limits)?;
    while !matches!(s.next_event()?, JsonEvent::Eof) {}
    Ok(())
}

/// The core check. Panics with the offending input if the two disagree.
fn assert_agree(input: &[u8], limits: JsonLimits) {
    let shown = String::from_utf8_lossy(input);
    match (
        parse_with_limits(input, limits),
        stream_value(input, limits),
    ) {
        (Ok(a), Ok(b)) => assert_eq!(a, b, "value differs for {shown:?}"),
        (Err(a), Err(b)) => {
            assert_eq!(a.kind(), b.kind(), "error kind differs for {shown:?}");
            assert_eq!(a.offset(), b.offset(), "offset differs for {shown:?}");
            assert_eq!(a.line(), b.line(), "line differs for {shown:?}");
            assert_eq!(a.column(), b.column(), "column differs for {shown:?}");
            assert_eq!(a.path(), b.path(), "path differs for {shown:?}");
            assert_eq!(a, b, "error differs for {shown:?}");
        }
        (Ok(_), Err(e)) => panic!("parse accepted, streamer rejected {shown:?}: {e}"),
        (Err(e), Ok(_)) => panic!("parse rejected, streamer accepted {shown:?}: {e}"),
    }
}

/// `parse` must fail with exactly `LimitExceeded(kind)`.
fn assert_parse_limit(input: &[u8], limits: JsonLimits, kind: JsonLimitKind) {
    let shown = String::from_utf8_lossy(input);
    let err = parse_with_limits(input, limits).expect_err("expected a limit error");
    assert_eq!(
        err.kind(),
        &JsonErrorKind::LimitExceeded(kind),
        "wrong error for {shown:?}"
    );
}

/// Small limits so the fuzzer actually reaches every limit branch.
pub(crate) fn tight_limits() -> JsonLimits {
    JsonLimits::default()
        .with_max_depth(3)
        .with_max_array_items(2)
        .with_max_object_members(2)
        .with_max_total_nodes(6)
        .with_max_string_bytes(3)
        .with_max_key_bytes(2)
        .with_max_number_bytes(3)
        .with_max_total_decoded_string_bytes(6)
}

// ---------------------------------------------------------------------------
// Corpora
// ---------------------------------------------------------------------------

pub(crate) const VALID: &[&[u8]] = &[
    b"[]",
    b"{}",
    b"[1]",
    b"[1,2,3]",
    br#"{"a":1}"#,
    br#"{"a":1,"b":2}"#,
    b"[null,true,false]",
    b"null",
    b"true",
    b"false",
    b"0",
    b"-0",
    b"123",
    b"-123",
    b"1.5",
    b"1E10",
    b"1e-10",
    b"-1.2e+3",
    b"  7  ",
    b"\t\r\n [ 1 , 2 ] \n",
    b"[[[[1]]]]",
    br#"{"a":{"b":[1,{"c":null}]}}"#,
    br#"{"a":[1,2,{"b":[]}],"c":"d"}"#,
    br#"[{"a":1},{"a":2}]"#, // same key in sibling objects is fine
    br#"{"":0}"#,
    // strings
    br#""""#,
    br#""abc""#,
    br#""\u0061""#,
    br#""\uD834\uDD1E""#, // surrogate pair
    br#""\n\t\r\b\f\"\\\/""#,
    b"\"h\xC3\xA9llo \xE2\x82\xAC \xF0\x9D\x84\x9E\"", // 2, 3 and 4 byte scalars
];

pub(crate) const INVALID: &[&[u8]] = &[
    // structure
    b"",
    b"[",
    b"]",
    b"{",
    b"}",
    b"[}",
    b"{]",
    b"[1,]",
    b"[1,,2]",
    b"[1 2]",
    b"[1,2",
    b"[1]]",
    br#"{"a":1,}"#,
    br#"{"a" 1}"#,
    br#"{"a":1 "b":2}"#,
    br#"{"a""#,
    br#"{"a":"#,
    br#"{"a":1}}"#,
    b"{1:2}",
    b"1 1",
    b"/* comment */ 1",
    b"'single'",
    // numbers
    b"01",
    b"1.",
    b".1",
    b"+1",
    b"1e",
    b"1e+",
    b"1e5e5",
    b"0x1",
    b"--1",
    b"NaN",
    b"Infinity",
    // literals
    b"tru",
    b"nul",
    b"truee",
    // strings
    b"\"",
    b"\"\\",
    b"\"\\u",
    b"\"\x01\"",
    br#""\x""#,
    br#""\uZZZZ""#,
    br#""\uD800""#,
    // whole-input checks
    b"\xEF\xBB\xBF1",
    b"\xff\xfe",
    // duplicate keys
    br#"{"a":1,"a":2}"#,
];

// ---------------------------------------------------------------------------
// Tests: accept / reject
// ---------------------------------------------------------------------------

#[test]
fn valid_documents_rebuild_the_same_value() {
    for input in VALID {
        assert!(
            parse_with_limits(input, JsonLimits::default()).is_ok(),
            "corpus bug: {:?} should be valid",
            String::from_utf8_lossy(input)
        );
        assert_agree(input, JsonLimits::default());
    }
}

#[test]
fn invalid_documents_fail_the_same_way() {
    for input in INVALID {
        assert!(
            parse_with_limits(input, JsonLimits::default()).is_err(),
            "corpus bug: {:?} should be invalid",
            String::from_utf8_lossy(input)
        );
        assert_agree(input, JsonLimits::default());
    }
}

#[test]
fn error_kinds_match_the_expected_table() {
    use JsonErrorKind::*;
    let cases = [
        ("1 2", TrailingData),
        ("{} x", TrailingData),
        ("1 // c", TrailingData),
        ("0x1", TrailingData),
        ("[1,]", UnexpectedByte),
        (r#"{"a":1,}"#, UnexpectedByte),
        (".5", UnexpectedByte),
        ("+1", UnexpectedByte),
        ("NaN", UnexpectedByte),
        ("Infinity", UnexpectedByte),
        ("\u{0B}1", UnexpectedByte), // vertical tab is not JSON whitespace
        ("01", InvalidNumber),
        ("1.", InvalidNumber),
        ("-", InvalidNumber),
        ("1e", InvalidNumber),
        ("1e+", InvalidNumber),
        ("00", InvalidNumber),
        ("1.2.3", InvalidNumber),
        ("-Infinity", InvalidNumber),
        ("\"\u{01}\"", UnescapedControlCharacter),
        (r#""\x""#, InvalidEscape),
        (r#""\u00""#, InvalidUnicodeEscape),
        (r#""\uD800""#, LoneSurrogate),
        (r#""\uDC00""#, LoneSurrogate),
        (r#""\uD800a""#, LoneSurrogate),
        (r#"{"a":1,"a":2}"#, DuplicateKey),
        ("", UnexpectedEof),
        ("[", UnexpectedEof),
    ];

    for (input, kind) in cases {
        let limits = JsonLimits::default();
        let from_parse = parse_with_limits(input.as_bytes(), limits).unwrap_err();
        let from_stream = stream_value(input.as_bytes(), limits).unwrap_err();
        assert_eq!(from_parse.kind(), &kind, "parse kind for {input:?}");
        assert_eq!(from_stream.kind(), &kind, "stream kind for {input:?}");
        assert_agree(input.as_bytes(), limits); // offset / line / column too
    }
}

// ---------------------------------------------------------------------------
// Tests: duplicate keys
// ---------------------------------------------------------------------------

#[test]
fn duplicate_keys_are_detected_after_decoding() {
    let inputs: &[&[u8]] = &[
        // Written differently, decoded the same: still one key.
        br#"{"a":1,"\u0061":2}"#,
        br#"{"\u0061":1,"a":2}"#,
        br#"{"role":"user","role":"admin"}"#,
        // Duplicate nested inside arrays and objects.
        br#"{"obj":{"arr":[{"x":true,"x":false}]}}"#,
        b"{\"a\":1,\n\"a\":2}",
    ];
    for input in inputs {
        assert_agree(input, JsonLimits::default());
        assert_eq!(
            parse_with_limits(input, JsonLimits::default())
                .unwrap_err()
                .kind(),
            &JsonErrorKind::DuplicateKey
        );
    }
}

#[test]
fn same_key_in_different_objects_is_allowed() {
    let inputs: &[&[u8]] = &[
        br#"{"id":true,"child":{"id":false}}"#,
        br#"[{"x":1},{"x":2}]"#,
        br#"{"a":{"a":{"a":1}}}"#,
    ];
    for input in inputs {
        assert!(parse_with_limits(input, JsonLimits::default()).is_ok());
        assert_agree(input, JsonLimits::default());
    }
}

// ---------------------------------------------------------------------------
// Tests: limits
// ---------------------------------------------------------------------------

#[test]
fn each_limit_trips_identically_at_its_boundary() {
    use JsonLimitKind::*;
    let d = JsonLimits::default;

    // (limits, input, None = accepted / Some(kind) = rejected by that limit)
    let cases = [
        (d().with_max_depth(2), &b"[[1]]"[..], None),
        (d().with_max_depth(2), &b"[[[1]]]"[..], Some(Depth)),
        (d().with_max_array_items(2), &b"[1,2]"[..], None),
        (d().with_max_depth(2), &br#"{"a":{"b":1}}"#[..], None),
        (
            d().with_max_depth(2),
            &br#"{"a":{"b":{"c":1}}}"#[..],
            Some(Depth),
        ),
        (
            d().with_max_array_items(2),
            &b"[1,2,3]"[..],
            Some(ArrayItems),
        ),
        (
            d().with_max_object_members(2),
            &br#"{"a":1,"b":2}"#[..],
            None,
        ),
        (
            d().with_max_object_members(2),
            &br#"{"a":1,"b":2,"c":3}"#[..],
            Some(ObjectMembers),
        ),
        (d().with_max_total_nodes(3), &b"[1,2]"[..], None),
        (
            d().with_max_total_nodes(3),
            &b"[1,2,3]"[..],
            Some(TotalNodes),
        ),
        (d().with_max_string_bytes(3), &br#""abc""#[..], None),
        (
            d().with_max_string_bytes(3),
            &br#""abcd""#[..],
            Some(StringBytes),
        ),
        // The limit counts decoded bytes: two escaped 2-byte chars = 4.
        (
            d().with_max_string_bytes(3),
            &br#""\u00e9\u00e9""#[..],
            Some(StringBytes),
        ),
        (d().with_max_key_bytes(3), &br#"{"abc":1}"#[..], None),
        (
            d().with_max_key_bytes(3),
            &br#"{"abcd":1}"#[..],
            Some(KeyBytes),
        ),
        (d().with_max_number_bytes(3), &b"123"[..], None),
        (
            d().with_max_number_bytes(3),
            &b"1234"[..],
            Some(NumberBytes),
        ),
        (d().with_max_input_bytes(3), &b"[1]"[..], None),
        (d().with_max_input_bytes(3), &b"[1,2]"[..], Some(InputBytes)),
    ];

    for (limits, input, expected) in cases {
        assert_agree(input, limits);
        match expected {
            None => assert!(
                parse_with_limits(input, limits).is_ok(),
                "{:?} should fit",
                String::from_utf8_lossy(input)
            ),
            Some(kind) => assert_parse_limit(input, limits, kind),
        }
    }
}

#[test]
fn cumulative_limits_trip_during_the_scan_without_decoding() {
    use JsonLimitKind::*;
    let d = JsonLimits::default;

    // These inputs only fail because of a running total, and the streamer
    // is never asked to decode anything.
    let cases = [
        // 3 + 3 decoded bytes > 5, tripped when the second string closes.
        (
            d().with_max_total_decoded_string_bytes(5),
            &br#"["abc","def"]"#[..],
            TotalDecodedStringBytes,
        ),
        // Keys count towards the same total as string values.
        (
            d().with_max_total_decoded_string_bytes(5),
            &br#"{"abc":"def"}"#[..],
            TotalDecodedStringBytes,
        ),
        // Escapes count as decoded bytes, not source bytes.
        (
            d().with_max_total_decoded_string_bytes(3),
            &br#"["\u00e9","\u00e9"]"#[..],
            TotalDecodedStringBytes,
        ),
        (d().with_max_total_nodes(3), &b"[1,2,3]"[..], TotalNodes),
        (
            d().with_max_total_nodes(2),
            &br#"{"a":[1]}"#[..],
            TotalNodes,
        ),
    ];

    for (limits, input, kind) in cases {
        let shown = String::from_utf8_lossy(input);
        let err = stream_without_decoding(input, limits)
            .expect_err("the scan alone should have rejected this input");
        assert_eq!(err.kind(), &JsonErrorKind::LimitExceeded(kind), "{shown:?}");
        assert_agree(input, limits);
    }
}

#[test]
fn limits_are_checked_before_the_grammar_at_a_value_position() {
    use JsonLimitKind::*;
    let d = JsonLimits::default;

    // `parse` counts a value (items, nodes) *before* looking at its first
    // byte, so at the limit it reports the limit even when the byte is
    // invalid or missing. The streamer has to do the same.
    let cases = [
        (d().with_max_array_items(2), &b"[1,2,]"[..], ArrayItems),
        (d().with_max_array_items(1), &b"[1,"[..], ArrayItems),
        (d().with_max_total_nodes(2), &b"[1,]"[..], TotalNodes),
        (d().with_max_total_nodes(1), &br#"{"a":}"#[..], TotalNodes),
        (d().with_max_total_nodes(0), &b""[..], TotalNodes),
    ];

    for (limits, input, kind) in cases {
        assert_parse_limit(input, limits, kind);
        assert_agree(input, limits);
    }
}

// ---------------------------------------------------------------------------
// Tests: fuzz
// ---------------------------------------------------------------------------

#[test]
fn fuzz_streamer_agrees_with_parse() {
    // Deterministic xorshift, biased towards JSON tokens so a fair share of
    // inputs get deep into the grammar.
    let mut state: u64 = 0xD1B5_4A32_D192_ED03;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let alphabet = b"{}[]\":,0123456789-+.eEtruefalsn \t\n\\/u";

    let mut buf: Vec<u8> = Vec::new();
    for _ in 0..30_000 {
        buf.clear();
        let len = (next() % 40) as usize;
        for _ in 0..len {
            let r = next();
            let byte = if r & 7 == 0 {
                (r >> 8) as u8 // occasionally a fully arbitrary byte
            } else {
                alphabet[((r >> 8) as usize) % alphabet.len()]
            };
            buf.push(byte);
        }

        assert_agree(&buf, JsonLimits::default());
        assert_agree(&buf, tight_limits());
    }
}
