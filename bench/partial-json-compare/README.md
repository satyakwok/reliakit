# partial-json-compare

The benchmark behind the "How it compares" table in the
[reliakit-json README](../../crates/reliakit-json/README.md): reliakit-json's
`PushStreamer` against other Rust crates that read partial JSON.

It is not part of the reliakit workspace and is never published. It depends on
third-party crates, which reliakit itself must not, so it has its own
`[workspace]` and `Cargo.lock`, and the root `Cargo.toml` excludes it. CI does
not build or run it.

## What it measures

A whole tool call is streamed in chunks, and after every chunk each library
produces the value parsed so far, the way an application shows a tool call's
arguments while a model writes them. The time reported is for the whole
document.

| Contender | After every chunk |
|---|---|
| reliakit-json snapshot | `feed`, `advance`, `snapshot()` |
| reliakit-json events only | `feed`, `advance` (validates, keeps no value) |
| partial-json-fixer `fix_json_parse` | appends to a buffer, `fix_json_parse(&buffer)` |
| partial-json-fixer `fix_json` + serde_json | appends, `fix_json(&buffer)`, `serde_json::from_str` |
| jsonrepair-rs + serde_json | appends, `jsonrepair(&buffer)`, `serde_json::from_str` (what `jsonrepair_value` does) |
| json-stream-parser | `add_char` for each char of the chunk, then `get_result()` |

- **Documents:** a tool call of exactly 1024, 10240 and 102400 bytes,
  `{"name":"write_file","arguments":{"path":"src/main.rs","content":"...","mode":"overwrite","tags":["rust","cli"]}}`,
  whose `content` is lines of Rust with `\n`, `\t`, `\"` and `\\` escapes and
  raw 2 and 4 byte UTF-8.
- **Chunks:** 1, 5, 20 and 50 bytes, each extended to the next char boundary,
  because the other crates take `&str` or `char`. Every library gets the same
  chunks.
- **Runs:** each case runs up to 11 times while its total stays under 20
  seconds, and at least 3 times. The median is reported, with the run count.
- **Check:** every library's final value must equal `reliakit_json::parse` of
  the document, or the run stops. The events-only mode builds no value and is
  not compared.

Versions are pinned exactly in `Cargo.toml` (partial-json-fixer 0.5.5,
jsonrepair-rs 0.2.7, json-stream-parser 0.1.5, serde_json 1.0.157), and
`Cargo.lock` is committed.

## Run it

From this folder:

```sh
cargo run --release --locked > results.md
```

It prints a Markdown table. The slowest cases (100 KiB at 1-byte chunks for the
repair-based crates) take 10 to 50 seconds per run, so a full run takes about 10
minutes.

## Claims about json-stream-parser

The reliakit-json README says json-stream-parser accepts `te` as `true`, and
shows a container that is still open inside an object as `null` (inside an
array, it leaves it out). `tests/claims.rs` checks both against
json-stream-parser 0.1.5, next to what `PushStreamer` does with the same
input:

```sh
cargo test --release --locked
```
