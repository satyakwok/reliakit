//! Parse a tool call as it streams in from an LLM, and show its arguments
//! while they are still arriving.
//!
//! ```sh
//! cargo run -p reliakit-json --example json_push_stream
//! ```

use reliakit_json::{JsonError, JsonLimits, JsonValue, PushEvent, PushStreamer};

/// The `content` argument of the tool call, as far as it has arrived.
fn content(snapshot: Option<&JsonValue>) -> Option<&str> {
    snapshot?.as_object()?.get("content")?.as_str()
}

fn main() -> Result<(), JsonError> {
    // The chunks a model might send. They split keys, escapes and a UTF-8
    // character anywhere.
    let chunks: [&[u8]; 8] = [
        b"{\"path\": \"notes.md\", \"con",
        b"tent\": \"# Plan\\n- read",
        b" the RFC\\n- write the te",
        b"sts \\u2713\\n- ship\\n",
        b"\\nDone \xE2\x9C",
        b"\x85\"",
        b", \"append\": fal",
        b"se}",
    ];

    let mut streamer = PushStreamer::with_snapshot(JsonLimits::default());
    for chunk in chunks {
        streamer.feed(chunk)?;
        streamer.advance()?;
        if let Some(text) = content(streamer.snapshot()) {
            println!("so far: {:?}", text);
        }
    }

    // No more input: a truncated document would be an error here.
    streamer.finish()?;
    assert_eq!(streamer.advance()?, PushEvent::Eof);

    let call = streamer.snapshot().and_then(JsonValue::as_object);
    let append = call
        .and_then(|c| c.get("append"))
        .and_then(JsonValue::as_bool);
    println!("final content: {:?}", content(streamer.snapshot()));
    println!("append: {append:?}");
    Ok(())
}
