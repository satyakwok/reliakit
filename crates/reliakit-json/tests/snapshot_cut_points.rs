//! The `PushStreamer` snapshot of a tool call, at every cut point.
//!
//! Each document is fed one byte at a time, and `advance` runs after every
//! byte. After each byte the snapshot must:
//!
//! - parse again with `parse` from its `to_compact_string` form, to the same
//!   value;
//! - extend the snapshot before it: a string only grows at its end, an array
//!   or object never loses a member, a member that is followed by another one
//!   no longer changes, and a number or literal never changes once shown;
//! - equal the snapshot of a fresh streamer fed the same prefix in one chunk.
//!
//! The last snapshot must equal `parse` of the whole document, both for the
//! byte-by-byte run and for every split into two chunks.

use reliakit_json::{JsonLimits, JsonValue, PushEvent, PushStreamer, parse, to_compact_string};

/// Tool calls covering escapes, UTF-8 characters of 1 to 4 bytes (raw and
/// escaped), nesting, and numbers in every form the grammar allows.
const DOCUMENTS: &[&str] = &[
    // Escapes, including a surrogate pair and an escaped solidus.
    r#"{"name":"write_file","arguments":{"path":"src/main.rs","content":"fn main() {\n\tprintln!(\"h\u00e9llo \\ \/ \ud83d\ude00\");\r\n}\b\f"}}"#,
    // Raw UTF-8: 1 byte `a`, 2 bytes `é`, 3 bytes `→`, 4 bytes `😀`, also in a key.
    "{\"name\":\"note\",\"arguments\":{\"t\u{e9}xt\":\"a \u{e9} \u{2192} \u{1f600} end\",\"\u{1f600}\":\"\u{2192}\"}}",
    // Nesting: objects in arrays in objects, empty containers.
    r#"{"name":"plan","arguments":{"steps":[{"id":1,"tags":["a",["b",{}]],"meta":{"deep":{"deeper":[[],[null]]}}},{"id":2,"tags":[]}],"empty":{}}}"#,
    // Numbers and literals.
    r#"{"name":"calc","arguments":{"values":[0,-0,7,-12.5e+3,1.0E-7,123456789012345678901234567890,0.5,3e2],"ok":true,"no":false,"none":null,"last":-1}}"#,
];

/// Feeds `prefix` in one chunk to a fresh streamer and returns its snapshot.
fn snapshot_in_one_chunk(prefix: &[u8]) -> Option<JsonValue> {
    let mut streamer = PushStreamer::with_snapshot(JsonLimits::default());
    streamer.feed(prefix).unwrap();
    assert_eq!(streamer.advance().unwrap(), PushEvent::NeedMoreData);
    streamer.snapshot().cloned()
}

/// Checks that `new` extends `old`, returning where it does not.
fn extends(old: &JsonValue, new: &JsonValue, path: &str) -> Result<(), String> {
    match (old, new) {
        (JsonValue::String(a), JsonValue::String(b)) => {
            if b.starts_with(a.as_str()) {
                Ok(())
            } else {
                Err(format!("{path}: string {a:?} became {b:?}"))
            }
        }
        (JsonValue::Array(a), JsonValue::Array(b)) => {
            if b.len() < a.len() {
                return Err(format!(
                    "{path}: array shrank from {} to {}",
                    a.len(),
                    b.len()
                ));
            }
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                let here = format!("{path}[{i}]");
                // A member followed by another one is complete.
                if i + 1 < b.len() && i + 1 < a.len() && x != y {
                    return Err(format!("{here}: complete member changed"));
                }
                extends(x, y, &here)?;
            }
            Ok(())
        }
        (JsonValue::Object(a), JsonValue::Object(b)) => {
            if b.len() < a.len() {
                return Err(format!(
                    "{path}: object shrank from {} to {}",
                    a.len(),
                    b.len()
                ));
            }
            for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
                let here = format!("{path}.{}", x.key());
                if x.key() != y.key() {
                    return Err(format!("{here}: key became {:?}", y.key()));
                }
                if i + 1 < b.len() && i + 1 < a.len() && x.value() != y.value() {
                    return Err(format!("{here}: complete member changed"));
                }
                extends(x.value(), y.value(), &here)?;
            }
            Ok(())
        }
        (a, b) if a == b => Ok(()),
        (a, b) => Err(format!(
            "{path}: {} became {}",
            to_compact_string(a),
            to_compact_string(b)
        )),
    }
}

#[test]
fn documents_are_valid() {
    for doc in DOCUMENTS {
        assert!(parse(doc.as_bytes()).is_ok(), "{doc}");
    }
}

#[test]
fn snapshot_reparses_and_never_shrinks_at_every_cut_point() {
    for doc in DOCUMENTS {
        let input = doc.as_bytes();
        let expected = parse(input).unwrap();

        let mut streamer = PushStreamer::with_snapshot(JsonLimits::default());
        let mut previous: Option<JsonValue> = None;
        for cut in 1..=input.len() {
            streamer.feed(&input[cut - 1..cut]).unwrap();
            assert_eq!(streamer.advance().unwrap(), PushEvent::NeedMoreData);
            let now = streamer.snapshot().cloned();

            if let Some(value) = &now {
                let text = to_compact_string(value);
                let again = parse(text.as_bytes()).unwrap_or_else(|err| {
                    panic!("cut {cut} of {doc}: {text} does not parse: {err}")
                });
                assert_eq!(&again, value, "cut {cut} of {doc}: round trip");
            }

            match (&previous, &now) {
                (Some(old), Some(new)) => {
                    if let Err(why) = extends(old, new, "$") {
                        panic!("cut {cut} of {doc}: {why}");
                    }
                }
                (Some(_), None) => panic!("cut {cut} of {doc}: snapshot disappeared"),
                _ => {}
            }

            assert_eq!(
                snapshot_in_one_chunk(&input[..cut]),
                now,
                "cut {cut} of {doc}: one chunk differs from byte by byte"
            );
            previous = now;
        }

        streamer.finish().unwrap();
        assert_eq!(streamer.advance().unwrap(), PushEvent::Eof);
        assert_eq!(streamer.snapshot(), Some(&expected), "{doc}");
    }
}

#[test]
fn final_snapshot_equals_parse_for_every_split() {
    for doc in DOCUMENTS {
        let input = doc.as_bytes();
        let expected = parse(input).unwrap();
        for cut in 0..=input.len() {
            let mut streamer = PushStreamer::with_snapshot(JsonLimits::default());
            for chunk in [&input[..cut], &input[cut..]] {
                streamer.feed(chunk).unwrap();
                streamer.advance().unwrap();
            }
            streamer.finish().unwrap();
            assert_eq!(streamer.advance().unwrap(), PushEvent::Eof);
            assert_eq!(streamer.snapshot(), Some(&expected), "cut {cut} of {doc}");
        }
    }
}
