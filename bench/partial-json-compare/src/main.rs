//! Partial JSON while a tool call streams in: reliakit-json `PushStreamer`
//! against partial-json-fixer, jsonrepair-rs and json-stream-parser.
//!
//! For each document size and chunk size, every contender receives the same
//! chunks and, after each chunk, produces its current partial value:
//!
//! - `reliakit snapshot`: `feed` + `advance` + `snapshot()`.
//! - `reliakit events`: `feed` + `advance`, no snapshot (validation only).
//! - `pjf fix_json_parse`: append to a buffer, `fix_json_parse(&buffer)`.
//! - `pjf fix_json+serde`: append, `fix_json(&buffer)`, `serde_json::from_str`.
//! - `jsonrepair+serde`: append, `jsonrepair(&buffer)`, `serde_json::from_str`.
//! - `json-stream-parser`: `add_char` for each char of the chunk, then
//!   `get_result()`.
//!
//! A chunk is `size` bytes extended to the next char boundary, because the
//! competitors take `&str` or `char`. The time is for the whole document;
//! the median of repeated runs is reported. The final value of every
//! contender is checked against `reliakit_json::parse`.
//!
//! Run: `cargo run --release`

use std::hint::black_box;
use std::time::{Duration, Instant};

use reliakit_json::{JsonLimits, PushEvent, PushStreamer, to_compact_string};

/// A tool call of at most `target` bytes, as close as whole chars allow,
/// whose `content` is source text.
fn tool_call(target: usize) -> String {
    let line = "fn main() {\n\tprintln!(\"h\u{e9}llo \\\\ w\u{f6}rld \u{1f600}\");\n}\n";
    let doc = |content: &str| {
        let encoded = serde_json::to_string(content).unwrap();
        format!(
            "{{\"name\":\"write_file\",\"arguments\":{{\"path\":\"src/main.rs\",\"content\":{encoded},\"mode\":\"overwrite\",\"tags\":[\"rust\",\"cli\"]}}}}"
        )
    };
    let mut content = String::new();
    while doc(&(content.clone() + line)).len() <= target {
        content.push_str(line);
    }
    while doc(&(content.clone() + "x")).len() <= target {
        content.push('x');
    }
    doc(&content)
}

/// Byte ranges of `size` bytes, each extended to a char boundary.
fn chunks(doc: &str, size: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    while start < doc.len() {
        let mut end = (start + size).min(doc.len());
        while !doc.is_char_boundary(end) {
            end += 1;
        }
        out.push((start, end));
        start = end;
    }
    out
}

fn canonical(value: &serde_json::Value) -> String {
    serde_json::to_string(value).unwrap()
}

/// Returns the final value in compact form, or `None` for a contender that
/// builds no value.
fn run(name: &str, doc: &str, parts: &[(usize, usize)]) -> Option<String> {
    match name {
        "reliakit snapshot" => {
            let mut s = PushStreamer::with_snapshot(JsonLimits::default());
            for &(a, b) in parts {
                s.feed(&doc.as_bytes()[a..b]).unwrap();
                s.advance().unwrap();
                black_box(s.snapshot());
            }
            s.finish().unwrap();
            assert_eq!(s.advance().unwrap(), PushEvent::Eof);
            Some(to_compact_string(s.snapshot().unwrap()))
        }
        "reliakit events" => {
            let mut s = PushStreamer::new(JsonLimits::default());
            for &(a, b) in parts {
                s.feed(&doc.as_bytes()[a..b]).unwrap();
                black_box(s.advance().unwrap());
            }
            s.finish().unwrap();
            // Validated to the end; there is no value to compare.
            assert_eq!(s.advance().unwrap(), PushEvent::Eof);
            None
        }
        "pjf fix_json_parse" => {
            let mut buf = String::new();
            let mut last = String::new();
            for &(a, b) in parts {
                buf.push_str(&doc[a..b]);
                if let Ok(value) = partial_json_fixer::fix_json_parse(&buf) {
                    black_box(&value);
                    if b == doc.len() {
                        last = value.to_string();
                    }
                }
            }
            Some(canonical(&serde_json::from_str(&last).unwrap()))
        }
        "pjf fix_json+serde" => {
            let mut buf = String::new();
            let mut last = serde_json::Value::Null;
            for &(a, b) in parts {
                buf.push_str(&doc[a..b]);
                let fixed = partial_json_fixer::fix_json(&buf);
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(&fixed) {
                    last = black_box(value);
                }
            }
            Some(canonical(&last))
        }
        "jsonrepair+serde" => {
            let mut buf = String::new();
            let mut last = serde_json::Value::Null;
            for &(a, b) in parts {
                buf.push_str(&doc[a..b]);
                let value = jsonrepair_rs::jsonrepair(&buf)
                    .ok()
                    .and_then(|fixed| serde_json::from_str::<serde_json::Value>(&fixed).ok());
                if let Some(value) = value {
                    last = black_box(value);
                }
            }
            Some(canonical(&last))
        }
        "json-stream-parser" => {
            let mut p = json_stream_parser::JsonStreamParser::new();
            for &(a, b) in parts {
                for c in doc[a..b].chars() {
                    p.add_char(c).unwrap();
                }
                black_box(p.get_result());
            }
            Some(canonical(p.get_result()))
        }
        _ => unreachable!(),
    }
}

const CONTENDERS: [&str; 6] = [
    "reliakit snapshot",
    "reliakit events",
    "pjf fix_json_parse",
    "pjf fix_json+serde",
    "jsonrepair+serde",
    "json-stream-parser",
];

fn main() {
    // A run of a case is repeated up to MAX_RUNS times, or fewer while the
    // total stays under BUDGET; at least MIN_RUNS times.
    const MAX_RUNS: usize = 11;
    const MIN_RUNS: usize = 3;
    const BUDGET: Duration = Duration::from_secs(20);

    println!("| Document | Chunk | Contender | Median | Runs |");
    println!("|---:|---:|---|---:|---:|");
    for kib in [1, 10, 100] {
        let doc = tool_call(kib * 1024);
        let expected = to_compact_string(&reliakit_json::parse(doc.as_bytes()).unwrap());
        let expected = canonical(&serde_json::from_str(&expected).unwrap());
        for size in [1, 5, 20, 50] {
            let parts = chunks(&doc, size);
            for name in CONTENDERS {
                let mut times = Vec::new();
                let started = Instant::now();
                while times.len() < MAX_RUNS
                    && (times.len() < MIN_RUNS || started.elapsed() < BUDGET)
                {
                    let t = Instant::now();
                    let out = run(name, &doc, &parts);
                    times.push(t.elapsed());
                    if let Some(out) = out {
                        let out = canonical(&serde_json::from_str(&out).unwrap());
                        assert_eq!(out, expected, "{name} final value differs");
                    }
                }
                times.sort();
                let median = times[times.len() / 2];
                println!(
                    "| {} B | {size} | {name} | {:.3} ms | {} |",
                    doc.len(),
                    median.as_secs_f64() * 1e3,
                    times.len()
                );
            }
        }
    }
}
