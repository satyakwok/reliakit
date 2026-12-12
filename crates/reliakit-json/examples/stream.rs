//! Stream untrusted JSON events incrementally and enforce resource limits.
//!
//! ```sh
//! cargo run -p reliakit-json --example stream
//! ```

use reliakit_json::{JsonError, JsonEvent, JsonLimits, Streamer};

fn main() {
    // Treat this as untrusted input: stream under a conservative limit profile.
    let input = r#"{ "service": "api", "port": 8080, "tags": ["a", "b"], "enabled": true }"#;
    let limits = JsonLimits::conservative();

    if let Err(err) = stream_input(input.as_bytes(), limits) {
        eprintln!("rejected: {err}");
    }

    // Strict by default: malformed JSON is rejected during the scan.
    for bad in [r#"{"a":1,"a":2}"#, "{ /* c */ }", "[1,]", "NaN"] {
        match stream_input(bad.as_bytes(), limits) {
            Ok(()) => println!("accepted (unexpected): {bad}"),
            Err(err) => println!("rejected {bad:?}: {}", err.kind_str()),
        }
    }

    // Tune individual limits: Streamer enforces them incrementally as events
    // arrive, without ever building a full DOM tree or decoding strings.
    let tight = JsonLimits::conservative()
        .with_max_depth(3)
        .with_max_array_items(2)
        .with_max_string_bytes(4)
        .with_max_total_nodes(5);

    let limit_cases = [
        ("depth limit", r#"[[[[1]]]]"#),
        ("array items limit", r#"[1, 2, 3]"#),
        ("string bytes limit", r#""too-long""#),
        ("total nodes limit", r#"{"a": 1, "b": 2, "c": 3}"#),
    ];

    for (label, payload) in limit_cases {
        match drain(payload.as_bytes(), tight) {
            Ok(events) => println!("accepted {label} ({events} events)"),
            Err(err) => println!("rejected {label}: {} ({err})", err.kind_str()),
        }
    }
}

fn stream_input(input: &[u8], limits: JsonLimits) -> Result<(), JsonError> {
    let mut streamer = Streamer::new(input, limits)?;
    let mut current_key: Option<String> = None;
    let mut in_tags = false;
    let mut tag_count = 0usize;

    loop {
        match streamer.next_event()? {
            JsonEvent::ObjectStart(_) | JsonEvent::ObjectEnd(_) => {}
            JsonEvent::ArrayStart(_) => {
                if current_key.as_deref() == Some("tags") {
                    in_tags = true;
                    tag_count = 0;
                }
            }
            JsonEvent::ArrayEnd(_) => {
                if in_tags {
                    println!("tags = {tag_count}");
                    in_tags = false;
                }
            }
            JsonEvent::Key(key) => {
                current_key = Some(key);
            }
            JsonEvent::String(token) => {
                if in_tags {
                    tag_count += 1;
                } else if current_key.as_deref() == Some("service") {
                    let service = streamer.decode_string(token);
                    println!("service = {service}");
                }
                current_key = None;
            }
            JsonEvent::Number(token) => {
                if current_key.as_deref() == Some("port") {
                    let port = streamer.decode_number(token);
                    println!("port = {}", port.to_u64().unwrap());
                }
                current_key = None;
            }
            JsonEvent::Bool(value) => {
                if current_key.as_deref() == Some("enabled") {
                    println!("enabled = {value}");
                }
                current_key = None;
            }
            JsonEvent::Null => {
                current_key = None;
            }
            JsonEvent::Eof => break,

            _ => unreachable!("No other event can be returned from the function as of now"),
        }
    }

    Ok(())
}

/// Scans events without decoding string or number tokens, proving that
/// structural and byte limits trip during `Streamer::next_event` itself.
fn drain(input: &[u8], limits: JsonLimits) -> Result<usize, JsonError> {
    let mut streamer = Streamer::new(input, limits)?;
    let mut count = 0;
    while !matches!(streamer.next_event()?, JsonEvent::Eof) {
        count += 1;
    }
    Ok(count)
}

// Small helper so the example prints something readable for each error kind.
trait KindStr {
    fn kind_str(&self) -> &'static str;
}

impl KindStr for JsonError {
    fn kind_str(&self) -> &'static str {
        use reliakit_json::JsonErrorKind::*;
        match self.kind() {
            DuplicateKey => "duplicate key",
            UnexpectedByte => "unexpected byte",
            InvalidNumber => "invalid number",
            TrailingData => "trailing data",
            LimitExceeded(_) => "limit exceeded",
            _ => "other",
        }
    }
}
