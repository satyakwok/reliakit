use reliakit_json::{JsonError, JsonLimits, JsonValue, PushEvent, PushStreamer};

fn main() -> Result<(), JsonError> {
    // Tokens of a tool call, split wherever the model splits them.
    let tokens = [
        r#"{"city": "Jak"#,
        r#"arta", "note": "bring an"#,
        r#" umbrella, rain after"#,
        r#" 3 pm"}"#,
    ];

    let mut streamer = PushStreamer::with_snapshot(JsonLimits::default());
    for token in tokens {
        streamer.feed(token.as_bytes())?;
        streamer.advance()?;
        // The document parsed so far, readable before it is complete.
        let note = streamer
            .snapshot()
            .and_then(JsonValue::as_object)
            .and_then(|call| call.get("note"))
            .and_then(JsonValue::as_str);
        println!("note so far: {note:?}");
    }

    // No more tokens: a cut-off document would be an error here.
    streamer.finish()?;
    assert_eq!(streamer.advance()?, PushEvent::Eof);
    Ok(())
}
