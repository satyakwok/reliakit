//! The claims about json-stream-parser in the reliakit-json README, checked
//! against json-stream-parser 0.1.5, next to what `PushStreamer` does with
//! the same input.
//!
//! Run: `cargo test --release`

use reliakit_json::{JsonErrorKind, JsonLimits, PushEvent, PushStreamer, to_compact_string};

/// json-stream-parser's current value after every char of `input`.
fn json_stream_parser(input: &str) -> String {
    let mut parser = json_stream_parser::JsonStreamParser::new();
    for c in input.chars() {
        parser.add_char(c).unwrap();
    }
    serde_json::to_string(parser.get_result()).unwrap()
}

/// PushStreamer's snapshot after `input`, without finishing.
fn push_snapshot(input: &str) -> Option<String> {
    let mut streamer = PushStreamer::with_snapshot(JsonLimits::default());
    streamer.feed(input.as_bytes()).unwrap();
    assert_eq!(streamer.advance().unwrap(), PushEvent::NeedMoreData);
    streamer.snapshot().map(to_compact_string)
}

#[test]
fn json_stream_parser_accepts_te_as_true() {
    // `te` is not a prefix of any JSON literal, yet it is read as `true`
    // without an error.
    assert_eq!(json_stream_parser("te"), "true");

    // PushStreamer rejects it at the `e`, before the input ends.
    let mut streamer = PushStreamer::new(JsonLimits::default());
    streamer.feed(b"te").unwrap();
    let err = streamer.next_event().unwrap_err();
    assert_eq!(err.kind(), &JsonErrorKind::UnexpectedByte);
    assert_eq!(err.offset(), 1);
}

#[test]
fn json_stream_parser_shows_open_nested_containers_as_null() {
    // An object or array that is still open inside an object is `null`.
    assert_eq!(json_stream_parser(r#"{"a":{"b":1"#), r#"{"a":null}"#);
    assert_eq!(json_stream_parser(r#"{"a":[1,2"#), r#"{"a":null}"#);
    assert_eq!(json_stream_parser(r#"{"a":{"b":"xy"#), r#"{"a":null}"#);
    // Inside an array it is left out.
    assert_eq!(json_stream_parser("[[1,2"), "[]");

    // PushStreamer shows what has arrived. A number appears once the byte
    // after it shows that it is complete.
    assert_eq!(
        push_snapshot(r#"{"a":{"b":1"#).as_deref(),
        Some(r#"{"a":{}}"#)
    );
    assert_eq!(
        push_snapshot(r#"{"a":[1,2"#).as_deref(),
        Some(r#"{"a":[1]}"#)
    );
    assert_eq!(
        push_snapshot(r#"{"a":{"b":"xy"#).as_deref(),
        Some(r#"{"a":{"b":"xy"}}"#)
    );
    assert_eq!(push_snapshot("[[1,2").as_deref(), Some("[[1]]"));
}
