<p align="center">
  <img src="https://raw.githubusercontent.com/satyakwok/reliakit/main/assets/reliakit-logo.png" alt="Reliakit" width="400">
</p>

# reliakit-json

[![Crates.io](https://img.shields.io/crates/v/reliakit-json.svg)](https://crates.io/crates/reliakit-json)
[![Crates.io Downloads](https://img.shields.io/crates/d/reliakit-json.svg)](https://crates.io/crates/reliakit-json)
[![Docs.rs](https://docs.rs/reliakit-json/badge.svg)](https://docs.rs/reliakit-json)
[![CI](https://github.com/satyakwok/reliakit/actions/workflows/ci.yml/badge.svg)](https://github.com/satyakwok/reliakit/actions/workflows/ci.yml)
[![codecov](https://codecov.io/gh/satyakwok/reliakit/branch/main/graph/badge.svg?flag=reliakit-json)](https://codecov.io/gh/satyakwok/reliakit/tree/main/crates/reliakit-json)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/satyakwok/reliakit/blob/main/LICENSE)
[![zero dependencies](https://img.shields.io/badge/dependencies-0-success)](https://github.com/satyakwok/reliakit#footprint)

Read an LLM's JSON while it is still streaming. Feed each token to a
`PushStreamer` and read the partial document with `snapshot`:

<!-- examples/llm_stream.rs -->
```rust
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
```

Output:

```text
note so far: None
note so far: Some("bring an")
note so far: Some("bring an umbrella, rain after")
note so far: Some("bring an umbrella, rain after 3 pm")
```

A **strict, bounded, and deterministic** JSON library for Rust.

`reliakit-json` is built for systems that process **untrusted** JSON or need
**predictable** output, API payloads, protocol messages, config, audit logs,
and signed or hashed documents. It parses a strict subset of [RFC 8259], rejects
duplicate object keys, enforces explicit resource limits, preserves number
precision, reports errors with location and path, and serializes
deterministically. It has **no external dependencies**, forbids unsafe code, and
runs on `no_std` (with `alloc`).

Its scope is deliberately narrow: no derive macros, no schema validation, no
JSON5, no comments, no trailing commas, no lenient parsing, no SIMD. The goal is
predictable behavior on hostile input, not maximum throughput or convenience.

## What it guarantees

- **Strict parsing.** A conservative, I-JSON-oriented subset of RFC 8259.
- **Duplicate keys are rejected**, not silently resolved, and detection happens
  *after* escape decoding, so `"role"` and `"role"` collide.
- **Explicit resource limits** are part of the API. Untrusted parsing cannot run
  away on input size, nesting depth, string/number length, item counts, or total
  nodes.
- **Numbers keep their exact text.** No silent rounding; conversions to
  `i64`/`u64`/`f64` are explicit and fallible. `NaN`/`Infinity` are never
  accepted.
- **Actionable errors** with a stable [kind], byte offset, line, column, and the
  JSON path (`$.users[4].email`) being processed.
- **Deterministic output.** The compact writer preserves member order and exact
  number text; the same value always serializes to the same bytes.
- **`no_std + alloc`, zero dependencies, `#![forbid(unsafe_code)]`.**

## Rejected by default

Invalid UTF-8, a leading byte-order mark, comments, trailing commas, trailing
data, unescaped control characters, invalid escapes, malformed `\uXXXX`,
unpaired UTF-16 surrogates, duplicate keys, `NaN`/`Infinity`, leading `+`,
leading zeros, malformed numbers, and anything exceeding the configured limits.

## Installation

```toml
[dependencies]
reliakit-json = "1.2"
```

This crate is `no_std`-compatible (`default-features = false`); the default
`std` feature only adds `std::error::Error` implementations. It always requires
`alloc`.

## Usage

```rust
use reliakit_json::{parse_str, to_compact_string};

let value = parse_str(r#"{"name":"reliakit","port":8080}"#).unwrap();
let object = value.as_object().unwrap();
assert_eq!(object.get("name").unwrap().as_str(), Some("reliakit"));
assert_eq!(object.get("port").unwrap().as_number().unwrap().to_u64().unwrap(), 8080);

// Deterministic, member-order-preserving output.
assert_eq!(to_compact_string(&value), r#"{"name":"reliakit","port":8080}"#);
```

Parse untrusted input under explicit limits:

```rust
use reliakit_json::{parse_with_limits, JsonLimits};

let limits = JsonLimits::conservative().with_max_depth(16);
let untrusted_bytes = br#"{"user":"ops"}"#;
match parse_with_limits(untrusted_bytes, limits) {
    Ok(value) => { /* use it */ }
    Err(err)  => eprintln!("rejected: {err}"), // e.g. "limit exceeded: nesting depth at byte ..."
}
```

[`parse`] and [`parse_str`] apply [`JsonLimits::new`] automatically. It is the
default profile (`JsonLimits::default()` is the same), looser than
`JsonLimits::conservative()`. There is no implicitly unlimited entry point.

## API

| Item | Purpose |
|---|---|
| `parse(input: &[u8]) -> Result<JsonValue, JsonError>` / `parse_str(input: &str) -> Result<JsonValue, JsonError>` | Parse with default limits. |
| `parse_with_limits(input: &[u8], limits: JsonLimits) -> Result<JsonValue, JsonError>` | Parse with an explicit limit profile. |
| `JsonValue` | Owned value: `Null`, `Bool`, `Number`, `String`, `Array`, `Object`. |
| `JsonNumber` | Precision-preserving number; `to_i64` / `to_u64` / `to_f64` / `try_from_f64`. |
| `JsonObject` | Unique-key, insertion-ordered map (`get`, `insert`, `iter`). |
| `JsonLimits` | `new` / `conservative` / `permissive` profiles + `with_*` builders. |
| `JsonError` / `JsonErrorKind` / `JsonLimitKind` / `JsonPath` | Located, classified errors. |
| `to_compact_string(value: &JsonValue) -> String` / `to_compact_vec(value: &JsonValue) -> Vec<u8>` | Deterministic compact serialization. |
| `JsonEncode` / `JsonDecode` | Map your own types to and from JSON. |
| `to_json_string(value: &T) -> String` / `to_json_vec(value: &T) -> Vec<u8>` / `from_json_str(input: &str) -> Result<T, JsonFromStrError>` | One-call typed encode/decode (`T: JsonEncode` or `T: JsonDecode`). |
| `Streamer` | Pull-based streaming parser (`new`, `next_event`, `decode_string`, `decode_number`) matching `parse` validation and limits. |
| `JsonEvent` | Streamed event: container bounds, decoded `Key`, opaque string/number tokens, literals, and `Eof`. |
| `StringToken` / `NumberToken` | Opaque validated string/number tokens; `span()` exposes the byte range in the input. |
| `PushStreamer` | Push-based parser for input that arrives in chunks (`new`, `with_snapshot`, `feed`, `finish`, `next_event`, `advance`, `snapshot`). |
| `PushEvent` | Owned event from `PushStreamer`, plus `NeedMoreData` when the input fed so far ends. |

## Streaming

For workloads that inspect or filter untrusted JSON without building a full
`JsonValue` tree, `Streamer` yields [`JsonEvent`] values incrementally under
the same validation rules and `JsonLimits` as `parse`.

Strings and numbers are validated during `Streamer::next_event` and returned as
opaque `StringToken` / `NumberToken` values holding the validated input slices.
Their `span()` methods expose byte ranges without allowing callers to forge
tokens, and nothing is allocated unless you call `decode_string` or
`decode_number`. Object keys are decoded eagerly so
duplicate keys are rejected identically to `parse`; memory is therefore bounded
by `JsonLimits` rather than constant. Cumulative limits (such as total nodes
and total decoded string bytes) still trip during the scan even if spans are
never decoded.

An input that `parse` rejects is rejected by the streamer with the same error:
same kind, byte offset, line, column, and JSON path (`$.users[4].email`).

```rust
use reliakit_json::{JsonEvent, JsonLimits, Streamer};

let input = br#"{"service":"api","port":8080}"#;
let mut streamer = Streamer::new(input, JsonLimits::conservative()).unwrap();
let mut key = None;

loop {
    match streamer.next_event().unwrap() {
        JsonEvent::Key(k) => key = Some(k),
        JsonEvent::String(token) => {
            if key.as_deref() == Some("service") {
                assert_eq!(streamer.decode_string(token), "api");
            }
            key = None;
        }
        JsonEvent::Number(token) => {
            if key.as_deref() == Some("port") {
                assert_eq!(streamer.decode_number(token).to_u64().unwrap(), 8080);
            }
            key = None;
        }
        JsonEvent::Eof => break,
        _ => {}
    }
}
```

## Incremental parsing for LLM streaming

An LLM streams a tool call a few bytes at a time. `PushStreamer` takes those
chunks as they arrive, split anywhere (inside a key, an escape, or a UTF-8
character), and keeps the document parsed so far. With `with_snapshot`, the
arguments can be shown while they are still being written:

```rust
use reliakit_json::{JsonLimits, PushEvent, PushStreamer};

let mut streamer = PushStreamer::with_snapshot(JsonLimits::default());
streamer.feed(br#"{"path":"a.txt","content":"line 1\nli"#).unwrap();
assert_eq!(streamer.advance().unwrap(), PushEvent::NeedMoreData);

let doc = streamer.snapshot().unwrap().as_object().unwrap();
assert_eq!(doc.get("content").unwrap().as_str(), Some("line 1\nli"));
```

It is the same strict parser, not a repair tool: invalid JSON is an error at
the byte where it is found, never guessed into shape. Fed any chunks and then
finished, it returns the events of `Streamer` and the error of `parse`, with
the same offset, line, column and path. The one difference is that a byte
`parse` rejects before parsing (invalid UTF-8, a byte-order mark, input over
`max_input_bytes`) is reported when the parse reaches it, so an earlier error
can win; the `PushStreamer` docs list each case. Each byte is examined a
bounded number of times whatever the chunk sizes, so the total work is linear
in the input length, and parsed bytes are dropped. See
[`examples/push_stream.rs`](https://github.com/satyakwok/reliakit/blob/main/crates/reliakit-json/examples/push_stream.rs).

### How it compares

Time to stream a whole tool call, keeping a current partial value after
every chunk. The libraries that repair partial JSON re-read the whole buffer
after each chunk, so their time grows with the square of the document size;
`PushStreamer` and json-stream-parser read each byte once.
At 1-byte chunks json-stream-parser is about level: faster on the 1 KiB
document, slower on 10 KiB, within 1% of the events-only mode on 100 KiB. It
is lenient, though: it accepts `te` as `true`, and shows a container that is
still open inside an object as `null` (inside an array, it leaves it out).

| Document | Chunk | reliakit-json snapshot | reliakit-json events only | partial-json-fixer `fix_json_parse` | partial-json-fixer `fix_json` + serde_json | jsonrepair-rs + serde_json | json-stream-parser |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 KiB | 1 B | 0.104 ms | 0.087 ms | 1.237 ms | 4.391 ms | 6.480 ms | 0.072 ms |
| 1 KiB | 5 B | 0.029 ms | 0.022 ms | 0.188 ms | 0.850 ms | 1.872 ms | 0.112 ms |
| 1 KiB | 20 B | 0.031 ms | 0.019 ms | 0.096 ms | 0.331 ms | 0.437 ms | 0.093 ms |
| 1 KiB | 50 B | 0.027 ms | 0.015 ms | 0.042 ms | 0.104 ms | 0.147 ms | 0.097 ms |
| 10 KiB | 1 B | 0.838 ms | 0.728 ms | 80.5 ms | 328.3 ms | 502.6 ms | 1.117 ms |
| 10 KiB | 5 B | 0.332 ms | 0.263 ms | 18.2 ms | 61.4 ms | 92.6 ms | 0.711 ms |
| 10 KiB | 20 B | 0.166 ms | 0.118 ms | 3.941 ms | 15.4 ms | 24.7 ms | 0.685 ms |
| 10 KiB | 50 B | 0.143 ms | 0.083 ms | 1.464 ms | 5.683 ms | 8.646 ms | 0.656 ms |
| 100 KiB | 1 B | 7.867 ms | 7.225 ms | 8.46 s (3 runs) | 32.34 s (3 runs) | 51.80 s (3 runs) | 7.264 ms |
| 100 KiB | 5 B | 2.731 ms | 2.148 ms | 1.66 s | 6.09 s (4 runs) | 10.16 s (3 runs) | 7.601 ms |
| 100 KiB | 20 B | 1.773 ms | 1.167 ms | 460.1 ms | 1.67 s | 2.62 s (8 runs) | 8.045 ms |
| 100 KiB | 50 B | 1.444 ms | 1.032 ms | 173.3 ms | 652.3 ms | 998.5 ms | 7.053 ms |

Median of up to 11 runs (fewer where a run takes seconds, as noted), each
library given the same chunks; the final value of every library was checked
against `parse`. Run on an AMD EPYC VM with 6 vCPUs (shared, so small rows
vary by 20% or more between runs), Ubuntu 24.04, rustc 1.100.1, release
profile. Source, pinned versions and the command:
[`bench/partial-json-compare`](https://github.com/satyakwok/reliakit/tree/main/bench/partial-json-compare).

## Using it with an LLM client

LLM client libraries hand over a tool call's arguments as raw JSON text in
pieces. Feed those pieces to a `PushStreamer` as they come, from any client,
and show its snapshot from time to time:

```rust
use reliakit_json::{JsonError, JsonLimits, PushEvent, PushStreamer, to_compact_string};

fn main() -> Result<(), JsonError> {
    // Raw argument fragments, as a client hands them over.
    let fragments = [r#"{"path":"notes.md","#, r#""content":"line 1\nli"#, r#"ne 2"}"#];

    let mut streamer = PushStreamer::with_snapshot(JsonLimits::default());
    let mut since_render = 0;
    for fragment in fragments {
        streamer.feed(fragment.as_bytes())?;
        streamer.advance()?;
        // Render now and then, not after every fragment.
        since_render += fragment.len();
        if since_render >= 16 {
            if let Some(snapshot) = streamer.snapshot() {
                println!("so far: {}", to_compact_string(snapshot));
            }
            since_render = 0;
        }
    }

    // The call ended: invalid or cut-off JSON is an error here.
    streamer.finish()?;
    assert_eq!(streamer.advance()?, PushEvent::Eof);
    let args = streamer.snapshot().and_then(|doc| doc.as_object());
    let content = args.and_then(|args| args.get("content")).and_then(|c| c.as_str());
    assert_eq!(content, Some("line 1\nline 2"));
    Ok(())
}
```

A client does not need reliakit-json for this: rig-core, for one, has its own
`parse_partial_arguments` for display. What `PushStreamer` adds is a strict
parser that reads each byte a bounded number of times, and a precise error
(byte offset, line, column, path) from `finish` when the model wrote invalid
JSON.

Check what your client hands over before feeding it. Some clients give only
the new fragment (a delta), others the whole argument text so far
(cumulative), and the same client can do both depending on the adapter or its
configuration. genai 0.7 is an example: its Anthropic and Bedrock adapters
send cumulative text, its OpenAI adapter sends cumulative text only when
`capture_tool_calls` is on and a delta otherwise. Feeding cumulative text as
if it were a delta repeats data and the parse fails. For cumulative text,
keep how many bytes were fed and feed only the rest.

### Showing the snapshot

`to_compact_string(snapshot)` gives the arguments received so far as JSON
text. If the rest of the code wants a `serde_json::Value`, pass that text to
`serde_json::from_str`. This writes the whole snapshot and parses it again,
so it is slower than reading the snapshot directly, and too slow to do after
every token of a large document. For a display refreshed now and then it is
fine.

Feeding is linear in the document length, but each render writes the whole
snapshot. Rendering after every delta therefore costs, in total, time that
grows with the square of the document size. Render on a timer or every few
KiB instead. Totals for one document of 71,047 bytes (about 71 KB) fed in
4-byte chunks, rendered with `to_compact_string` (no serde_json):

| Rendering | Renders | Total time |
|---|---:|---:|
| After every delta | 17,762 | about 2.45 s |
| Every 4 KiB | 17 | about 5 ms |
| None (`feed` + `advance` only) | 0 | about 2.1 ms |

Run on the same machine as the table above (AMD EPYC VM, 6 vCPUs, rustc
1.100.1, release profile). These numbers measure rendering cost only; they
are not a comparison with other parsers.

## Typed encoding

`JsonEncode` turns a value into a deterministic `JsonValue`, and `JsonDecode`
reads it back strictly. `to_json_string` and `from_json_str` do both ends in one
call. Implementations are provided for the integer types, `bool`, `String`/`str`,
`Option<T>`, `Vec<T>`, and slices; the `reliakit-derive` crate provides
`#[derive(JsonEncode, JsonDecode)]` for your own structs.

```rust
use reliakit_json::{from_json_str, to_json_string};

assert_eq!(to_json_string(&vec![1u8, 2, 3]), "[1,2,3]");
assert_eq!(from_json_str::<Vec<u8>>("[1,2,3]").unwrap(), vec![1u8, 2, 3]);

// Strict: a fractional number is rejected for an integer target.
assert!(from_json_str::<u8>("25.0").is_err());
```

Decoding is strict: the JSON type must match the target, required object fields
must be present (unknown fields are ignored), and numbers must be plain integers
that fit the target type.

## Numbers

JSON numbers are kept as their exact source text and never auto-converted to
`f64`. Equality is **structural**: `1.0`, `1`, and `1e0` are distinct values;
compare numerically by converting first. Conversions report whether they failed
on range, integer-ness, or finiteness.

## Limits

`JsonLimits` bounds *logical* decoded data (counts and byte lengths), not exact
allocator memory. Profiles: `conservative()` (small, low-trust payloads),
`new()` (the default), and `permissive()` (larger trusted documents), all
explicit and finite. Tune individual fields with the `with_*` builders.

## When to use it

- Parsing untrusted JSON where predictable failure matters more than speed.
- Producing stable, deterministic JSON for hashing, signing, or content
  addressing.
- Embedded or `no_std` services that still need a careful JSON reader/writer.

## When not to use it

- You want automatic struct (de)serialization driven by derive macros.
- You need the fastest possible parsing throughput above all else.
- You need JSON5, comments, or lenient parsing; this crate rejects them by design.

## Canonical output (RFC 8785 / JCS)

Behind the off-by-default `canonical` feature, `to_canonical_string` and
`to_canonical_vec` produce [RFC 8785] (JSON Canonicalization Scheme) output: a
single deterministic byte sequence suitable for hashing or signing. Object keys
are sorted by UTF-16 code units, whitespace is removed, strings use minimal
escaping, and numbers use the shortest ECMAScript `Number.toString` form.

```toml
[dependencies]
reliakit-json = { version = "1.2", features = ["canonical"] }
```

```rust
use reliakit_json::{parse_str, to_canonical_string};

let value = parse_str(r#"{ "b": 1, "a": 1.0 }"#).unwrap();
assert_eq!(to_canonical_string(&value).unwrap(), r#"{"a":1,"b":1}"#);
```

Numbers are treated as IEEE-754 doubles, as the scheme requires: a value with
more precision than an `f64` (e.g. an integer above 2^53) is canonicalized as
the nearest double, and a magnitude that overflows to infinity returns an error.

Number formatting is checked against the RFC 8785 examples and round-trips every
canonical number back to the same `f64` across a large randomized sample; key
ordering, escaping, and idempotence are covered by tests.

## Feature flags

| Feature | Default | Effect |
|---|---|---|
| `std` | yes | Implements `std::error::Error` for the error types. |
| `canonical` | no | Enables RFC 8785 canonical serialization. |
| `primitives` | no | Typed extraction into `reliakit-primitives` constrained types. |
| `validate` | no | Accumulating field validation into a `reliakit-validate` error (implies `primitives`). |

Disable default features for `no_std`; the crate always requires `alloc`.

### Typed extraction (`primitives`)

With the `primitives` feature, pull a value out of a parsed document and run it
through a [`reliakit-primitives`](https://crates.io/crates/reliakit-primitives)
validating constructor in one step. Failures carry the offending field's path.

```toml
reliakit-json = { version = "1.2", features = ["primitives"] }
reliakit-primitives = "1.1"
```

```rust
use reliakit_json::parse_str;
use reliakit_primitives::{Email, Hostname};

let doc = parse_str(r#"{ "email": "ops@example.com", "host": "api.example.com" }"#).unwrap();
let obj = doc.as_object().unwrap();

let email: Email = obj.get_str_as("email").unwrap();
let host: Hostname = obj.get_str_as("host").unwrap();

// A bad value points at the field: "$.email: ..."
let bad = parse_str(r#"{ "email": "nope" }"#).unwrap();
assert!(bad.as_object().unwrap().get_str_as::<Email>("email").is_err());
```

### Accumulating validation (`validate`)

The `validate` feature adds `JsonForm`, which collects every field failure into
one `reliakit-validate` error instead of stopping at the first:

```toml
reliakit-json = { version = "1.2", features = ["validate"] }
reliakit-primitives = "1.1"
```

```rust
use reliakit_json::{JsonForm, parse_str};
use reliakit_primitives::{Email, Hostname};

let doc = parse_str(r#"{ "email": "nope", "host": 42 }"#).unwrap();
let mut form = JsonForm::new(doc.as_object().unwrap());

let _email: Option<Email> = form.str_field("email");
let _host: Option<Hostname> = form.str_field("host");

// Both failures are reported together.
let errors = form.finish().unwrap_err();
assert_eq!(errors.violations().len(), 2);
```

## Safety

`#![forbid(unsafe_code)]`. Parsing uses depth-bounded descent and saturating
arithmetic; there is no known input that causes a panic or unbounded work.

## Minimum Supported Rust Version

Rust `1.85` and newer. No nightly features are used.

## License

Licensed under the MIT License. See [`LICENSE`](https://github.com/satyakwok/reliakit/blob/main/LICENSE).

[RFC 8259]: https://www.rfc-editor.org/rfc/rfc8259
[RFC 8785]: https://www.rfc-editor.org/rfc/rfc8785
[kind]: https://docs.rs/reliakit-json/latest/reliakit_json/enum.JsonErrorKind.html
[`parse`]: https://docs.rs/reliakit-json/latest/reliakit_json/fn.parse.html
[`parse_str`]: https://docs.rs/reliakit-json/latest/reliakit_json/fn.parse_str.html
[`JsonLimits::new`]: https://docs.rs/reliakit-json/latest/reliakit_json/struct.JsonLimits.html
