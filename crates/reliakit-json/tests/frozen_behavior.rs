//! Frozen behavior of `parse`, `parse_str`, `parse_with_limits` and
//! `Streamer`.
//!
//! Every input of a fixed corpus (valid documents, corrupted and truncated
//! copies of them, limit boundaries, wide objects and deterministic random
//! bytes) is run through the parser and the streamer under several limit
//! profiles. The outcome is summarized: the value for a valid input, and the
//! error kind, offset, line, column and path for an invalid one, plus every
//! streamer event with its offset or span. The summaries are compared with
//! `frozen_behavior.txt`, which records what the parser did when the file was
//! written. A change that alters any outcome fails this test.
//!
//! Short summaries are stored as text so a difference is readable; long ones
//! and large generated groups are stored as a 64-bit FNV-1a hash.
//!
//! To record the current behavior after an intended change, run:
//!
//! ```sh
//! RELIAKIT_JSON_BLESS=1 cargo test -p reliakit-json --test frozen_behavior
//! ```

#[path = "support/push_oracle.rs"]
mod push_oracle;

extern crate alloc;

use reliakit_json as json;

use std::fmt::Write as _;

use reliakit_json::{
    JsonError, JsonEvent, JsonLimits, JsonValue, Streamer, parse, parse_str, parse_with_limits,
    to_compact_string,
};

const GOLDEN: &str = include_str!("frozen_behavior.txt");
const GOLDEN_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/frozen_behavior.txt");

/// Summaries longer than this are stored as a hash.
const MAX_TEXT: usize = 160;

/// Number of generated inputs folded into one hashed line.
const GROUP: usize = 64;

// ---------------------------------------------------------------------------
// Summaries
// ---------------------------------------------------------------------------

fn error_summary(err: &JsonError) -> String {
    format!(
        "err {:?} @{} {}:{} {:?}",
        err.kind(),
        err.offset(),
        err.line(),
        err.column(),
        err.path().map(|path| path.segments()),
    )
}

fn parse_summary(result: &Result<JsonValue, JsonError>) -> String {
    match result {
        Ok(value) => format!("ok {}", to_compact_string(value)),
        Err(err) => error_summary(err),
    }
}

/// Every event with its offset or span, then `eof` or the error. Strings and
/// numbers are decoded so their content is part of the summary.
fn stream_summary(input: &[u8], limits: JsonLimits) -> String {
    let mut out = String::new();
    let mut streamer = match Streamer::new(input, limits) {
        Ok(streamer) => streamer,
        Err(err) => return format!("new {}", error_summary(&err)),
    };
    // A valid document has fewer events than bytes, plus one for `Eof`.
    for _ in 0..=input.len() + 1 {
        match streamer.next_event() {
            Ok(JsonEvent::ArrayStart(at)) => write!(out, "[{at} ").unwrap(),
            Ok(JsonEvent::ArrayEnd(at)) => write!(out, "]{at} ").unwrap(),
            Ok(JsonEvent::ObjectStart(at)) => write!(out, "{{{at} ").unwrap(),
            Ok(JsonEvent::ObjectEnd(at)) => write!(out, "}}{at} ").unwrap(),
            Ok(JsonEvent::Key(key)) => write!(out, "k{key:?} ").unwrap(),
            Ok(JsonEvent::String(token)) => {
                let span = token.span();
                let text = streamer.decode_string(token);
                write!(out, "s{span:?}{text:?} ").unwrap();
            }
            Ok(JsonEvent::Number(token)) => {
                let span = token.span();
                let number = streamer.decode_number(token);
                write!(out, "n{span:?}{} ", number.as_str()).unwrap();
            }
            Ok(JsonEvent::Bool(b)) => write!(out, "{b} ").unwrap(),
            Ok(JsonEvent::Null) => out.push_str("null "),
            Ok(JsonEvent::Eof) => {
                assert_eq!(streamer.next_event(), Ok(JsonEvent::Eof), "Eof repeats");
                out.push_str("eof");
                return out;
            }
            Ok(other) => write!(out, "{other:?} ").unwrap(),
            Err(err) => {
                assert_eq!(streamer.next_event(), Err(err.clone()), "errors latch");
                out.push_str(&error_summary(&err));
                return out;
            }
        }
    }
    panic!(
        "streamer did not finish {:?}",
        String::from_utf8_lossy(input)
    );
}

/// The outcome of one input under one limit profile, and checks that every
/// entry point that applies agrees.
fn summary(input: &[u8], limits: JsonLimits) -> String {
    push_oracle::check(input, limits);
    let parsed = parse_with_limits(input, limits);
    if limits == JsonLimits::default() {
        assert_eq!(parse(input), parsed, "parse vs parse_with_limits");
        if let Ok(text) = core::str::from_utf8(input) {
            assert_eq!(parse_str(text), parsed, "parse_str vs parse_with_limits");
        }
    }
    format!(
        "{} | {}",
        parse_summary(&parsed),
        stream_summary(input, limits)
    )
}

fn fnv1a(hash: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *hash ^= u64::from(b);
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

// ---------------------------------------------------------------------------
// Recorder
// ---------------------------------------------------------------------------

/// Collects `label<TAB>outcome` lines in a fixed order.
struct Recorder {
    lines: Vec<String>,
    profiles: Vec<(&'static str, JsonLimits)>,
}

impl Recorder {
    fn new() -> Self {
        Self {
            lines: Vec::new(),
            profiles: vec![
                ("default", JsonLimits::default()),
                ("tight", tight_limits()),
                ("mid", mid_limits()),
            ],
        }
    }

    /// One input under every profile, each on its own line.
    fn case(&mut self, label: &str, input: &[u8]) {
        for i in 0..self.profiles.len() {
            let (name, limits) = self.profiles[i];
            self.one(&format!("{label} {name}"), input, limits);
        }
    }

    /// One input under one profile.
    fn one(&mut self, label: &str, input: &[u8], limits: JsonLimits) {
        let text = summary(input, limits);
        let stored = if text.len() <= MAX_TEXT && !text.contains(['\n', '\t']) {
            text
        } else {
            let mut hash = FNV_OFFSET;
            fnv1a(&mut hash, text.as_bytes());
            format!("fnv {hash:016x}")
        };
        self.lines.push(format!("{label}\t{stored}"));
    }

    /// Several inputs, each under its own limits, folded into one hash.
    fn folded(&mut self, label: &str, cases: &[(&[u8], JsonLimits)]) {
        let mut hash = FNV_OFFSET;
        for &(input, limits) in cases {
            fnv1a(&mut hash, summary(input, limits).as_bytes());
            fnv1a(&mut hash, b"\n");
        }
        self.lines.push(format!("{label}\tfnv {hash:016x}"));
    }

    /// Many inputs under every profile, folded into one hash per `GROUP`
    /// inputs.
    fn group(&mut self, label: &str, inputs: &[Vec<u8>]) {
        for (n, chunk) in inputs.chunks(GROUP).enumerate() {
            let mut hash = FNV_OFFSET;
            for input in chunk {
                for &(_, limits) in &self.profiles {
                    fnv1a(&mut hash, summary(input, limits).as_bytes());
                    fnv1a(&mut hash, b"\n");
                }
            }
            let first = n * GROUP;
            let last = first + chunk.len() - 1;
            self.lines
                .push(format!("{label} {first}..={last}\tfnv {hash:016x}"));
        }
    }
}

fn tight_limits() -> JsonLimits {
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

fn mid_limits() -> JsonLimits {
    JsonLimits::default()
        .with_max_depth(5)
        .with_max_array_items(4)
        .with_max_object_members(5)
        .with_max_total_nodes(24)
        .with_max_string_bytes(9)
        .with_max_key_bytes(5)
        .with_max_number_bytes(6)
        .with_max_total_decoded_string_bytes(30)
}

// ---------------------------------------------------------------------------
// Corpus
// ---------------------------------------------------------------------------

/// Deterministic xorshift.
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

const HANDWRITTEN: &[&str] = &[
    // valid
    "[]",
    "{}",
    "null",
    "true",
    "false",
    "0",
    "-0",
    "1.5e+3",
    "  7  ",
    "\t\r\n [ 1 , 2 ] \n",
    r#"{"a":{"b":[1,{"c":null}]}}"#,
    r#"[{"a":1},{"a":2}]"#,
    r#"{"":0}"#,
    r#""""#,
    r#""\u0061\uD834\uDD1E\n\t\r\b\f\"\\\/""#,
    "\"h\u{e9}llo \u{20ac} \u{1d11e}\"",
    r#"{"k.with[dots]":1,"\u00e9":2,"é2":3}"#,
    // structure
    "",
    "[",
    "]",
    "{",
    "[}",
    "{]",
    "[1,]",
    "[1,,2]",
    "[1 2]",
    "[1]]",
    r#"{"a":1,}"#,
    r#"{"a" 1}"#,
    r#"{"a":1 "b":2}"#,
    r#"{"a""#,
    r#"{"a":"#,
    "{1:2}",
    "1 1",
    "/* c */ 1",
    "'x'",
    "\u{b}1",
    // numbers
    "01",
    "1.",
    ".1",
    "+1",
    "1e",
    "1e+",
    "1e5e5",
    "0x1",
    "--1",
    "-",
    "NaN",
    "-Infinity",
    "1.2.3",
    // literals
    "tru",
    "nul",
    "truee",
    "fals",
    // strings
    "\"",
    "\"\\",
    "\"\\u",
    "\"\\u12",
    "\"\u{1}\"",
    "\"\u{1f}\"",
    "\"a\nb\"",
    r#""\x""#,
    r#""\uZZZZ""#,
    r#""\u00""#,
    r#""\uD800""#,
    r#""\uDC00""#,
    r#""\uD800a""#,
    r#""\uD800\u0041""#,
    r#""\uD800\""#,
    // duplicate keys and paths
    r#"{"a":1,"a":2}"#,
    r#"{"a":1,"\u0061":2}"#,
    r#"{"\u0061":1,"a":2}"#,
    "{\"a\":1,\n\"a\":2}",
    r#"{"obj":{"arr":[{"x":true,"x":false}]}}"#,
    r#"{"\u0061": [1, x]}"#,
    r#"{"a\nb": {"c\"d": [tru]}}"#,
    r#"{"é": {"€": [1, {"𝄞": x}]}}"#,
    r#"{"k.with[dots]": x}"#,
    r#"{"a": [1, {"b": [true, x]}]}"#,
    "[\n  1,\r\n  {\"a\":\n x}\n]",
];

/// Valid documents to corrupt and truncate. Several span lines, with both
/// `\n` and `\r\n`, so line and column are exercised.
const SEEDS: &[&str] = &[
    "{\n  \"name\": \"reliakit\",\n  \"version\": [1, 1, 0],\n  \"unicode\": \"h\\u00e9llo \\u20ac \\ud834\\udd1e \u{e9}\u{20ac}\u{1d11e}\",\n  \"escapes\": \"\\\"\\\\\\/\\b\\f\\n\\r\\t\",\n  \"nested\": {\"a\": [true, false, null, {\"b\": -12.5e+3}], \"c\": {}},\n  \"k.with[dots]\": 0.000123\n}\n",
    "[1, -0, 2.5E-3,\r\n \"a\",\r\n {\"x\": [ {\"y\": \"z\"} ]}]",
    r#"{"a": 1, "\u0062": 2, "é": 3, "c\n": [4], "d": {"a": 5}}"#,
    r#"[[[[{"a":[[{"b":"c"}]]}]]]]"#,
    "[\"\u{e9}\u{20ac}\u{1d11e}\", \"\\u00e9\\u20AC\", \"plain ascii\", \"\"]",
    "[0, 10, -1, 1e5, 1E+5, 1.0e-5, 123456789012345678901234567890]",
    r#"{"k0":0,"k1":1,"k2":2,"k3":3,"k4":4,"k5":5,"k6":6,"k7":7,"k8":8}"#,
];

/// Bytes written over, or inserted before, each position of a seed.
const PATCHES: &[u8] = b"\"\\}],:\x01x \n\xC3\xFF0{[";

fn seed_mutations(seed: &[u8]) -> Vec<(&'static str, Vec<Vec<u8>>)> {
    let truncated = (0..seed.len()).map(|n| seed[..n].to_vec()).collect();
    let deleted = (0..seed.len())
        .map(|n| {
            let mut v = seed.to_vec();
            v.remove(n);
            v
        })
        .collect();
    let mut replaced = Vec::new();
    let mut inserted = Vec::new();
    for n in 0..=seed.len() {
        for &patch in PATCHES {
            if n < seed.len() && seed[n] != patch {
                let mut v = seed.to_vec();
                v[n] = patch;
                replaced.push(v);
            }
            let mut v = seed.to_vec();
            v.insert(n, patch);
            inserted.push(v);
        }
    }
    vec![
        ("truncated", truncated),
        ("deleted", deleted),
        ("replaced", replaced),
        ("inserted", inserted),
    ]
}

/// Random short inputs from an alphabet of JSON tokens, multi-byte scalars,
/// control bytes and arbitrary bytes.
fn random_inputs(seed: u64, count: usize) -> Vec<Vec<u8>> {
    const PIECES: &[&[u8]] = &[
        b"{",
        b"}",
        b"[",
        b"]",
        b"\"",
        b":",
        b",",
        b"0",
        b"1",
        b"9",
        b"-",
        b"+",
        b".",
        b"e",
        b"E",
        b"true",
        b"false",
        b"null",
        b"t",
        b"n",
        b" ",
        b"\t",
        b"\n",
        b"\r",
        b"\\",
        b"\\u",
        b"\\u00e9",
        b"\\uD834",
        b"\\uDD1E",
        b"/",
        b"a",
        b"k",
        b"\xC3\xA9",
        b"\xE2\x82\xAC",
        b"\xF0\x9D\x84\x9E",
        b"\x01",
        b"\x1F",
        b"\x7F",
    ];
    let mut rng = Rng(seed);
    (0..count)
        .map(|_| {
            let len = rng.below(48);
            let mut v = Vec::new();
            for _ in 0..len {
                if rng.below(10) == 0 {
                    v.push(rng.next() as u8);
                } else {
                    v.extend_from_slice(PIECES[rng.below(PIECES.len())]);
                }
            }
            v
        })
        .collect()
}

/// Random structurally plausible documents: nested values with short
/// strings and keys that often repeat, so duplicate keys and limits trip.
fn random_documents(seed: u64, count: usize) -> Vec<Vec<u8>> {
    fn value(rng: &mut Rng, depth: usize, out: &mut String) {
        const WORDS: &[&str] = &[
            "",
            "a",
            "b",
            "ab",
            "abc",
            "\u{e9}",
            "\u{20ac}",
            "\u{1d11e}",
            "\\u0061",
            "\\n",
            "a\\u00e9",
            "\u{e9}\u{e9}\u{e9}",
            "abcdefghij",
        ];
        match rng.below(if depth > 4 { 5 } else { 8 }) {
            0 => out.push_str("null"),
            1 => out.push_str(if rng.below(2) == 0 { "true" } else { "false" }),
            2 => {
                let n = ["0", "-1", "12", "3.25", "1e3", "-0.5E-2", "1234567"];
                out.push_str(n[rng.below(n.len())]);
            }
            3 | 4 => {
                out.push('"');
                for _ in 0..rng.below(3) {
                    out.push_str(WORDS[rng.below(WORDS.len())]);
                }
                out.push('"');
            }
            5 => {
                out.push('[');
                for i in 0..rng.below(5) {
                    if i > 0 {
                        out.push_str(if rng.below(4) == 0 { ",\n " } else { "," });
                    }
                    value(rng, depth + 1, out);
                }
                out.push(']');
            }
            _ => {
                out.push('{');
                for i in 0..rng.below(6) {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push('"');
                    out.push_str(WORDS[rng.below(6)]);
                    out.push_str("\":");
                    if rng.below(3) == 0 {
                        out.push_str("\r\n");
                    }
                    value(rng, depth + 1, out);
                }
                out.push('}');
            }
        }
    }
    let mut rng = Rng(seed);
    (0..count)
        .map(|_| {
            let mut s = String::new();
            value(&mut rng, 0, &mut s);
            let mut bytes = s.into_bytes();
            // Corrupt a third of them by one byte.
            if !bytes.is_empty() && rng.below(3) == 0 {
                let at = rng.below(bytes.len());
                bytes[at] = PATCHES[rng.below(PATCHES.len())];
            }
            bytes
        })
        .collect()
}

/// Strings and keys of mixed-width scalars and escapes, so the string and
/// key byte limits trip inside every kind of scalar.
fn string_limit_cases(rec: &mut Recorder) {
    const PIECES: &[&str] = &[
        "a",
        "\u{e9}",
        "\u{20ac}",
        "\u{1d11e}",
        "\\n",
        "\\u00e9",
        "\\u20ac",
        "\\ud834\\udd1e",
        "\\\"",
        "\u{1}",
    ];
    let mut rng = Rng(0x0123_4567_89ab_cdef);
    for case in 0..160 {
        let mut text = String::new();
        for _ in 0..rng.below(9) {
            text.push_str(PIECES[rng.below(PIECES.len() - 1)]);
        }
        // One case in eight carries a raw control character somewhere.
        if case % 8 == 0 {
            text.push_str(PIECES[PIECES.len() - 1]);
            text.push_str("bc");
        }
        let docs = [
            format!("\"{text}\""),
            format!("{{\"{text}\":1}}"),
            format!("[\"{text}\",\n\"{text}\"]"),
        ];
        let mut cases = Vec::new();
        for doc in &docs {
            for max in 0..=14 {
                let limits = JsonLimits::default()
                    .with_max_string_bytes(max)
                    .with_max_key_bytes(max)
                    .with_max_total_decoded_string_bytes(2 * max + 1);
                cases.push((doc.as_bytes(), limits));
            }
        }
        rec.folded(&format!("string-limit {case}"), &cases);
    }
}

/// Long strings with runs of plain text between escapes, under limits that
/// trip at, just before and just after their decoded length, and in the
/// middle of a run.
fn long_string_cases(rec: &mut Recorder) {
    const PIECES: &[&str] = &[
        "\\n",
        "\\u00e9",
        "\\ud834\\udd1e",
        "\u{e9}",
        "\u{20ac}",
        "\u{1d11e}",
    ];
    let mut rng = Rng(0x5851_f42d_4c95_7f2d);
    for (case, &len) in [40, 41, 100, 1000, 5000, 70_000, 300_000]
        .iter()
        .enumerate()
    {
        let mut text = String::new();
        while text.len() < len {
            if rng.below(16) == 0 {
                text.push_str(PIECES[rng.below(PIECES.len())]);
            } else {
                text.push(char::from(b'a' + rng.below(26) as u8));
            }
        }
        let doc = format!("[\"{text}\",\n{{\"{text}\": \"{text}\"}}]");
        let decoded =
            match parse_with_limits(format!("\"{text}\"").as_bytes(), JsonLimits::permissive()) {
                Ok(JsonValue::String(s)) => s.len(),
                other => panic!("corpus bug: {other:?}"),
            };
        let mut cases = vec![(doc.as_bytes(), JsonLimits::default())];
        for max in [
            0,
            1,
            decoded / 3,
            decoded / 2 + 1,
            decoded - 1,
            decoded,
            decoded + 1,
        ] {
            cases.push((
                doc.as_bytes(),
                JsonLimits::permissive()
                    .with_max_string_bytes(max)
                    .with_max_key_bytes(max),
            ));
            cases.push((
                doc.as_bytes(),
                JsonLimits::permissive().with_max_total_decoded_string_bytes(max * 2 + 1),
            ));
        }
        rec.folded(&format!("long-string {case}"), &cases);
    }
}

/// One object with `n` keys, optionally with key `dup` written again at
/// position `at`, optionally escaped.
fn wide_object(n: usize, dup: Option<(usize, usize, bool)>) -> String {
    let mut s = String::from("{\n");
    for i in 0..n {
        if i > 0 {
            s.push_str(",\n");
        }
        if let Some((key, at, escaped)) = dup {
            if at == i {
                if escaped {
                    // `\u006b` is `k`.
                    s.push_str(&format!("\"\\u006b{key}\":{i}"));
                } else {
                    s.push_str(&format!("\"k{key}\":{i}"));
                }
                continue;
            }
        }
        s.push_str(&format!("\"k{i}\":{i}"));
    }
    s.push_str("\n}");
    s
}

fn wide_object_cases(rec: &mut Recorder) {
    let sizes = [1, 2, 7, 8, 9, 15, 16, 17, 31, 32, 33, 63, 64, 65, 200, 3000];
    for &n in &sizes {
        rec.case(&format!("wide {n}"), wide_object(n, None).as_bytes());
        for (key, at) in [
            (0, 1),
            (0, n - 1),
            (n / 2, n - 1),
            (n.saturating_sub(2), n - 1),
        ] {
            if at <= key || at >= n {
                continue;
            }
            for escaped in [false, true] {
                let doc = wide_object(n, Some((key, at, escaped)));
                rec.case(
                    &format!("wide {n} dup k{key} at {at} esc {escaped}"),
                    doc.as_bytes(),
                );
            }
        }
        for max in [n.saturating_sub(1), n, n + 1] {
            let limits = JsonLimits::default().with_max_object_members(max);
            rec.one(
                &format!("wide {n} members {max}"),
                wide_object(n, None).as_bytes(),
                limits,
            );
        }
        // Wide objects nested inside an array, and one inside another.
        let doc = format!("[{}, {}]", wide_object(n, None), wide_object(n, None));
        rec.case(&format!("wide {n} twice"), doc.as_bytes());
        let doc = format!("{{\"outer\": {}, \"outer\": 1}}", wide_object(n, None));
        rec.case(&format!("wide {n} nested dup"), doc.as_bytes());
    }
    // A duplicate long after the small-object range, at the very end.
    let doc = wide_object(20_000, Some((19_998, 19_999, true)));
    rec.one(
        "wide 20000 dup at end",
        doc.as_bytes(),
        JsonLimits::default(),
    );
}

fn record_all() -> Vec<String> {
    let mut rec = Recorder::new();

    for (n, input) in HANDWRITTEN.iter().enumerate() {
        rec.case(&format!("hand {n}"), input.as_bytes());
    }
    for (n, input) in [
        &b"\xEF\xBB\xBF1"[..],
        b"\xff\xfe",
        b"[\"\xC3\"]",
        b"[\"\xE2\x82\"]",
    ]
    .iter()
    .enumerate()
    {
        rec.case(&format!("bytes {n}"), input);
    }

    for (s, seed) in SEEDS.iter().enumerate() {
        rec.case(&format!("seed {s}"), seed.as_bytes());
        for (kind, inputs) in seed_mutations(seed.as_bytes()) {
            rec.group(&format!("seed {s} {kind}"), &inputs);
        }
    }

    string_limit_cases(&mut rec);
    long_string_cases(&mut rec);
    wide_object_cases(&mut rec);

    rec.group(
        "random bytes",
        &random_inputs(0xD1B5_4A32_D192_ED03, 12_000),
    );
    rec.group(
        "random documents",
        &random_documents(0x9E37_79B9_7F4A_7C15, 6_000),
    );

    // Deep nesting around the depth limit.
    for depth in [63, 64, 65, 200] {
        let doc = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
        rec.one(
            &format!("depth {depth}"),
            doc.as_bytes(),
            JsonLimits::default(),
        );
    }

    rec.lines
}

#[test]
fn parse_and_streamer_outcomes_are_unchanged() {
    let lines = record_all();

    if std::env::var_os("RELIAKIT_JSON_BLESS").is_some() {
        let mut text = lines.join("\n");
        text.push('\n');
        std::fs::write(GOLDEN_PATH, text).expect("write the golden file");
        return;
    }

    let golden: Vec<&str> = GOLDEN.lines().collect();
    let mut diffs = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        match golden.get(n) {
            Some(expected) if *expected == line => {}
            Some(expected) => diffs.push(format!("expected {expected}\n     got {line}")),
            None => diffs.push(format!("missing from golden: {line}")),
        }
    }
    if golden.len() > lines.len() {
        diffs.push(format!(
            "golden has {} more lines",
            golden.len() - lines.len()
        ));
    }
    assert!(
        diffs.is_empty(),
        "{} outcome(s) changed:\n{}",
        diffs.len(),
        diffs
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
