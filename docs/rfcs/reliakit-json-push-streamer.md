# RFC: incremental push parsing in reliakit-json

Status: Accepted on 2026-12-13, all decisions of section 15. No tracking
issue: the pull request that adds this RFC tracks it.

## Summary

Add `PushStreamer` to `reliakit-json`: a strict JSON parser that accepts its
input in chunks of any size, keeps its state between chunks, and lets the
caller read the document while it is still arriving, either as events or as a
live `JsonValue` tree. Total work over a stream is linear in its length, also
when the caller looks at the partial value after every chunk.

The main user is code that consumes LLM output: tool-call arguments and
structured output arrive as JSON in small pieces, often one long string (a
file's content) a few bytes at a time. A truncated stream is treated as a valid
prefix of a strict document, not as broken JSON to repair.

`PushStreamer` gives the same events as `Streamer` and the same errors as
`parse`, in any chunking, for every input that passes `parse`'s up-front checks
(valid UTF-8, no byte-order mark, at most `max_input_bytes` long).
Those three checks cannot run up front on a stream; they run when the scan
reaches the offending byte. That is the only behavioral difference (section 7).

This is additive and minor: version `1.2.0`. No existing public item changes.
This RFC proposes the design only. Nothing is implemented until it is accepted.

## Source this RFC is based on

| | |
|---|---|
| Repository commit | `007d966` (`main`), crate version `1.1.0` |
| Files read in full | `src/stream.rs`, `src/parse.rs`, `src/value.rs`, `src/error.rs`, `src/limits.rs`, `src/lib.rs`, `src/stream/differential_tests.rs`, `tests/frozen_behavior.rs`, `crates/reliakit-json/Cargo.toml`, the workspace `Cargo.toml` |
| Also read | `src/number.rs`, `tests/frozen_behavior.txt` (format), `benches/serialization.rs`, `docs/rfcs/reliakit-chunk.md` (format) |

`src/` at `007d966` differs from the published `1.1.0` only by test imports
(`git diff reliakit-json-v1.1.0..HEAD`: five `use alloc::...` lines in test
modules), so the published source and HEAD behave the same.

Line numbers written as `parse.rs:L123` refer to commit `007d966`. Competitor
sources were downloaded from crates.io into a directory outside the repository;
see section 3 for versions and checksums.

## 1. Purpose and users

- Agents and tools that show or act on an LLM's tool call before it finishes:
  render the file being written, validate arguments early, cancel early.
- Structured output (an array of records) that should be processed record by
  record.
- Any producer that delivers JSON in pieces: sockets, pipes, chunked HTTP,
  `no_std` devices reading a UART.

It is not a fit when the whole document is available anyway (`parse` is
faster and simpler), or when the input is not JSON and needs repair (comments,
single quotes, missing commas): `PushStreamer` rejects it exactly like
`parse`.

## 2. The brief checked against HEAD

Every claim in the brief was checked. These hold as written: `Streamer<'a>`
borrows the whole input (`stream.rs:L161-190`), runs `validate_input` up front
(`stream.rs:L182`), and its tokens borrow the input (`stream.rs:L54-82`);
`JsonErrorKind` and `JsonLimitKind` are `#[non_exhaustive]`; `JsonObject` keeps
members in insertion order with no way to mutate a member (`value.rs:L99-158`);
`parse(b"")` fails with `UnexpectedEof` at offset 0.

Differences and details the brief does not mention:

1. `line_column` (`parse.rs:L72-84`) rescans from offset 0, but only when an
   error is built (`parse.rs:L230-233`), not during the scan.
2. `validate_input` (`parse.rs:L42-70`) checks, in this order: size, UTF-8,
   BOM. A size error is reported at offset 0, line 1, column 1 with an empty
   path, not at the byte that crosses the limit. A BOM is reported as
   `InvalidUtf8` at offset 0. Because these run first, `parse` reports
   `InvalidUtf8` even when an earlier grammar error exists (verified:
   `[1,]` followed by `0xFF` gives `InvalidUtf8` at 4).
3. Limits at a value position are checked before the value's first byte is
   looked at, even at the end of input (`parse.rs:L277-309`,
   `stream.rs:L231-268`). So `parse` of an empty input with
   `max_total_nodes(0)` gives `LimitExceeded(TotalNodes)` at 0, not
   `UnexpectedEof`. "Empty input gives `UnexpectedEof` at 0" holds for every
   limit profile that allows one node.
4. After a high surrogate, the end of input gives `LoneSurrogate`, not
   `UnexpectedEof` (`parse.rs:L535-541`; verified: an input of `"` then a
   high-surrogate escape gives `LoneSurrogate` at 7). `finish()` must
   reproduce that.
5. A string or key limit is reported after the scalar (or escape) that holds
   the first byte over the limit, not at the string's start
   (`parse.rs:L448-458`, `L484-486`).
6. `KeySet` (`parse.rs:L95-127`) is already `pub(super)` and generic over a
   lifetime, so it is reusable with owned keys (`KeySet<'static>`).
   `hex_value` (`parse.rs:L631-638`) is private and needs `pub(super)`.
7. `tests/frozen_behavior.txt` stores outcomes, not inputs. The inputs are
   generated in `tests/frozen_behavior.rs` and all pass through one function,
   `summary` (`frozen_behavior.rs:L109-122`). Section 12 proposes how to run
   the push checks over them.
8. The case lists in `src/stream/differential_tests.rs` (`VALID`, `INVALID`,
   `tight_limits`) are private to that test module.
9. Defaults matter for the tests: `max_input_bytes` is 1 MiB and
   `max_string_bytes` 256 KiB (`limits.rs:L33-44`), so the 1 MiB string test
   needs explicit limits.
10. Of the two existing examples, `basic.rs` is registered in `Cargo.toml` as
    `json_basic`; `stream.rs` is not registered (Cargo discovers it as
    `stream`). Section 14 proposes registering the new one like `json_basic`.
11. `parse.rs` itself has panicking paths (`expect` at L462, L548, L552, L593,
    L603, L622, and slice indexing). `PushStreamer` does not call them.
12. The jsonrepair-rs claim holds: its README says the reader API buffers
    input and waits for EOF (`README.md:L57-58`, `L236-239`), and the code
    reads to the end (`src/lib.rs:L248`, `L259`).

## 3. Existing work

Four crates were read from their published `.crate` files and then run (see
"Verification done for this RFC"):

| Crate | Version | sha256 of the `.crate` (prefix) |
|---|---|---|
| `partial-json-fixer` | 0.5.5 | `f084e464d667` |
| `jsonrepair-rs` | 0.2.7 | `14bd602a32b4` |
| `stream-rs` | 0.1.0 | `4f90dcb675f2` |
| `json-stream-parser` | 0.1.5 | `2327efb493c4` |

| | State between chunks | Cost when the partial value is read after every chunk | Strict or repairing | Runtime dependencies | `no_std` |
|---|---|---|---|---|---|
| partial-json-fixer | None: functions over the whole text | O(n) per read, O(n^2/c) per stream for chunk size c | Repairing, lenient | none | no |
| jsonrepair-rs | None: functions over the whole text | O(n) per read, O(n^2/c) per stream | Repairing; a strict mode rejects truncated input | none by default; `serde` feature: serde, serde_json | no |
| stream-rs | Yes, per byte | O(n), but it exposes no partial value | Neither: a non-validating splitter | none by default; `stream` feature: futures-core | yes |
| json-stream-parser | Yes, per `char` | O(n * key length) for strings inside objects | Lenient | serde_json | no |

Details, with sources:

**partial-json-fixer 0.5.5.** `fix_json(partial_json: &str) -> String`
(`src/lib.rs:L26`) walks the whole text on every call (`L33`);
`fix_json_parse(&str)` (`L13`) tokenizes and parses it. Nothing is kept
between calls, so a caller that wants the value after each chunk passes the
whole buffer each time. The crate describes itself as "very lenient"
(`src/lib.rs:L1-6`): verified, `[1,,2` becomes `[1]` and `{a:1}` becomes
`{null: 1}`. No runtime dependencies (`Cargo.toml:L53`; dev-dependencies
criterion and serde_json, `L55-59`). It uses `std` (`src/lib.rs:L8`) and has no
`no_std` attribute.

**jsonrepair-rs 0.2.7.** `jsonrepair(input: &str)` (`src/lib.rs:L292`) and
`jsonrepair_value(input: &str)` (`L339`) work on the whole text; the
reader-to-writer API reads to EOF first (`L248`, `L259`; README `L57-58`,
`L236-239`). It repairs by default. `RepairOptions::with_strict`
(`src/lib.rs:L71`) rejects input that would need repair; verified: a truncated
tool call is rejected in strict mode ("Strict mode rejected input that requires
JSON repair"), so strict mode cannot show a partial value. Duplicate keys are
kept in the output text (verified). Dependencies: none by default, `serde` and
`serde_json` with the `serde` feature (`Cargo.toml:L42-47`, `L143-151`). It uses
`std` (`src/parser/mod.rs:L1`, `std::io` in `src/lib.rs`).

**stream-rs 0.1.0.** `JsonSplitter::feed` handles each byte once and keeps its
state (`src/incremental_json.rs:L62-81`, `L117-121`, `L181-244`), so it is
O(n). It finds the boundaries of complete top-level values; it does not check
the grammar (`L10-21`) and does not expose a partial value: a value is emitted,
as a lossy UTF-8 `String`, only when it is complete (`L246-252`). Strict mode
only rejects a closing bracket at depth 0 (`L90-105`). Verified: `{,}` and
`[1,,2]` are emitted as values, and a truncated tool call yields nothing. Its
Anthropic accumulator appends `input_json_delta` text without parsing it
(`src/accumulators/anthropic.rs:L129-140`). `#![no_std]` with `alloc`
(`src/lib.rs:L43`). No runtime dependencies by default; the `stream` feature
adds `futures-core` (`Cargo.toml:L54-57`, `L92-95`).

**json-stream-parser 0.1.5.** `JsonStreamParser::add_char(char)`
(`src/lib.rs:L643`) keeps state between calls and `get_result()` (`L662`)
borrows the current value, so it is incremental. Each character of a string
inside an object rebuilds the key and looks it up in the map (`L412-416`), so
the cost per character grows with the key length. Its partial values differ
from what this RFC proposes: a nested container is built on a separate stack
and attached to its parent only when it closes (`L545-575`), so until then it
shows as `null` (verified: `{"name":"write","args":null}` for a tool call
inside `"args"`); a string in progress holds its raw escape text and is decoded
with serde_json at the closing quote (`L7-9`, `L403-409`; verified). It is
lenient: `t` followed by `e` is accepted as `true` (`L125`, the arm has no
guard; verified), and a repeated key silently replaces the earlier one
(verified). Depends on `serde_json` (`Cargo.toml:L51`); no `no_std`. The caller
must decode UTF-8 into `char`s across chunk boundaries.

What this RFC therefore claims, and does not claim:

- Not claimed: being the only O(n) option. stream-rs and json-stream-parser
  keep state between chunks.
- Not claimed: being the only strict option. jsonrepair-rs has a strict mode,
  but it rejects incomplete input.
- Claimed, against these four crates: none is both strict (RFC 8259 grammar,
  duplicate keys, limits) and able to expose the partial value, including
  nested containers and decoded string prefixes, in O(n). `PushStreamer` is
  designed to be both; the test plan (section 12) is what will show it.

## 4. Public API

```rust
/// A strict JSON parser that takes its input in chunks.
#[derive(Debug)]
pub struct PushStreamer { /* private */ }

impl PushStreamer {
    /// A streamer that produces events only.
    pub fn new(limits: JsonLimits) -> Self;

    /// A streamer that also keeps a live `JsonValue` of the document so far.
    pub fn with_snapshot(limits: JsonLimits) -> Self;

    /// Appends bytes. Any number of calls, any split, empty chunks allowed.
    pub fn feed(&mut self, chunk: &[u8]) -> Result<(), JsonError>;

    /// Declares the end of input.
    pub fn finish(&mut self) -> Result<(), JsonError>;

    /// The next event, or `NeedMoreData`.
    pub fn next_event(&mut self) -> Result<PushEvent, JsonError>;

    /// Scans everything buffered without producing events. Returns
    /// `NeedMoreData` or `Eof`.
    pub fn advance(&mut self) -> Result<PushEvent, JsonError>;

    /// The document as scanned so far. `None` without snapshot, or before
    /// the root value starts.
    pub fn snapshot(&self) -> Option<&JsonValue>;
}

/// One step of a pushed JSON document.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushEvent {
    ArrayStart(usize),
    ArrayEnd(usize),
    ObjectStart(usize),
    ObjectEnd(usize),
    Key(String),
    String(String),
    Number(JsonNumber),
    Bool(bool),
    Null,
    /// The buffered bytes end before the next event; feed more or finish.
    NeedMoreData,
    /// The document is complete, `finish` was called, and only whitespace
    /// followed. Repeats on further calls.
    Eof,
}
```

`JsonErrorKind` gains one variant:

```rust
/// `feed` was called after `finish`.
FeedAfterFinish,
```

with the `Display` text "input fed after finish", in the style of the existing
messages, followed by the usual " at byte N, line L, column C".

Changes from the brief's API, each listed in section 15:

- `with_snapshot` is a constructor instead of `with_snapshot(self, bool)`.
  The builder could be called after bytes were scanned, which leaves a tree
  that misses the start of the document. A constructor makes that state
  impossible, as the repository's design rules ask.
- `advance` is added. `feed` only buffers (section 5.1), so a caller that only
  wants the snapshot needs a way to scan without allocating events.
- `PushEvent` derives `Eq` as well, since `JsonNumber` is `Eq`.

Events are owned and decoded. Offsets are absolute over all chunks, equal to
what `Streamer` reports on the concatenated input. Strings and numbers carry no
span, as in the brief; `Streamer`'s tokens have spans, but a span is of little
use once the input is gone.

## 5. Semantics

### 5.1 Feeding, finishing, pulling

`feed` appends bytes to an internal buffer and returns. It does not scan, so
it never reports a grammar error. It returns an error only if the streamer has
already failed (the latched error) or `finish` was called (`FeedAfterFinish`,
section 7.5).

`next_event` and `advance` scan. `next_event` scans until it has one event, or
until the buffered bytes run out (`NeedMoreData`). `advance` scans until the
buffer runs out or the document ends, updates the snapshot, and drops the
events it passes.

Why pull instead of scanning inside `feed`: scanning in `feed` needs a queue
of events and errors between `feed` and the caller, whose size depends on the
chunk. Pulling holds at most one event, matches `Streamer` and the repository's
sans-IO style, and keeps the result independent of how calls are interleaved.

The typical loops:

```rust
// Events.
streamer.feed(chunk)?;
loop {
    match streamer.next_event()? {
        PushEvent::NeedMoreData => break,
        event => handle(event),
    }
}

// Snapshot only.
streamer.feed(chunk)?;
streamer.advance()?;
render(streamer.snapshot());
```

After the last chunk the caller calls `finish` and drains the same way; the
loop then ends with `Eof` or an error, never `NeedMoreData`.

**Determinism.** Leaving out `NeedMoreData`, the events and the error are a
function of the concatenated bytes alone. Chunk boundaries and the order of
`feed`, `next_event` and `advance` calls do not change them. The test plan
checks this.

### 5.2 Events

For an input with no wall (section 7.1) the events are exactly `Streamer`'s,
mapped: `JsonEvent::String(token)` becomes `PushEvent::String` of
`decode_string(token)`, `Number(token)` becomes `Number(decode_number(token))`,
the rest map one to one. `NeedMoreData` is new.

An event is returned only once it is final. A number needs the byte after it
or `finish` (`12` may become `123`), so a root number arrives only after
`finish`. After the root value, `next_event` returns `NeedMoreData` until
`finish`, because trailing bytes could still arrive and turn the result into
`TrailingData`; only then does it return `Eof`. A caller that wants to stop at
the closing bracket can count container events.

### 5.3 Snapshot

With `with_snapshot`, the streamer keeps `Option<JsonValue>` and updates it
in place as it scans; `snapshot()` borrows it, with no copy.

- `None` until the root value starts.
- Arrays and objects appear when their opening bracket is scanned and grow as
  members complete.
- A key is inserted when its value starts, never before. So a key whose value
  is a number or literal in progress is absent until that value completes.
- A string appears at its opening quote, as `""`, and its decoded text grows
  in place. Text that is not yet a complete scalar is held back: an escape
  whose letter or hex digits are still missing, a high surrogate waiting for
  its low half, and a UTF-8 sequence split across chunks. So every string in
  the snapshot is valid Unicode text at every point.
- A number is inserted only when complete (`-`, `1.` and `1e` are not numbers;
  `12` may still become `123`).
- A literal (`tru`) is inserted only when complete.
- After an error the snapshot stays as it was; it is not cleared. It may then
  hold a string that a later check (for example the total string-bytes limit
  at the closing quote) rejected.
- After `Eof`, the snapshot equals what `parse` returns for the input.

The snapshot is the data scanned so far, not a validated document: until
`Eof`, a later byte can still make the document invalid.

## 6. State machine

### 6.1 Structural states

The structural states are `Streamer`'s (`stream.rs:L89-100`): `ExpectValue`,
`AfterArrOpen`, `AfterObjOpen`, `AfterObjComma`, `AfterKey`, `AfterObjValue`,
`AfterArrValue`, `Done`, with the same transitions on `,`, `:`, brackets and
values (`stream.rs:L313-355`). Two things are added because input can run out
anywhere:

- a token in progress, at most one at a time (section 6.3);
- a flag `value_begun`: the checks that run at the first byte of a value
  (array item limit, path segment, node count, `stream.rs:L245-268`) have run,
  but the value's first byte has not been consumed yet. It stops them from
  running twice when the scan stops at that point and resumes.

Other state: the open containers with their item counts, one `KeySet` per
open object plus a pool of emptied ones (as `parse.rs:L184-193`), the path
(section 6.5), the key waiting for its value, the node count, the decoded
string byte count, the line and column of the next byte, the `finished` flag,
and the latched error.

### 6.2 Value start

At a value position (`ExpectValue`, or `AfterArrOpen` with a next byte that is
not `]`), the scan first skips whitespace. Then, as `Streamer` does: array item
limit, path segment, node count, node limit. These need to know only that the
next byte is not whitespace (and not `]`), or that the input ended. Before
`finish`, with only whitespace buffered, the scan returns `NeedMoreData`
without running them, because more whitespace would move the offset at which
`parse` reports a limit (verified: `[1,   2]` with one allowed item reports at
6, `[1, ` at 4).

### 6.3 Tokens and how each one resumes

No token is rescanned from its start. The table lists what is kept when the
buffer runs out inside a token.

| Token | State kept between chunks | Bytes read again later |
|---|---|---|
| Whitespace | none (line and column counters) | none |
| `{ } [ ] , :` | none (one byte, consumed whole) | none |
| Literal | the word, the start position, how many of its bytes matched | none |
| Number | the start position and the text so far (at most `max_number_bytes`) | none |
| String or key | the start position, the decoded text so far (in the token, which the event needs; with a snapshot, a string value's text is also appended to the tree), its decoded length, and the escape state below | none, except a split UTF-8 sequence |
| Escape state | `Backslash`; `Hex { digits: 0..=3, value, high: Option<u16> }`; `AfterHigh(u16)`; `AfterHighBackslash(u16)` | none |
| Split UTF-8 scalar | nothing: the scan stops before its lead byte and leaves it in the buffer | up to 3 bytes, once per chunk that does not complete it |

Strings are scanned in runs, as `walk_string` does (`parse.rs:L438-490`): the
longest stretch of the buffer without `"`, `\`, or a byte below `0x20` is
checked as UTF-8 with `core::str::from_utf8`, checked against the limit, and
appended in one step. If the run ends inside a UTF-8 sequence because the
buffer ended, the complete part is taken and the scan stops before the partial
sequence. If it ends inside a sequence because a delimiter follows, the
sequence is invalid (section 7.2).

Escapes follow `parse_escape` (`parse.rs:L519-576`) one byte at a time:

- `Backslash`: a simple escape letter appends its character; `u` moves to
  `Hex { digits: 0, high: None }`; anything else is `InvalidEscape` at that
  byte.
- `Hex`: a hex digit is added (`hex_value`); anything else is
  `InvalidUnicodeEscape` at that byte. After the fourth digit: with no `high`,
  a value in `D800..=DBFF` moves to `AfterHigh`, one in `DC00..=DFFF` is
  `LoneSurrogate` at the next offset, any other appends its character. With a
  `high`, a value outside `DC00..=DFFF` is `LoneSurrogate` at the next offset;
  otherwise the pair appends its character.
- `AfterHigh`: `\` moves to `AfterHighBackslash`; any other byte is
  `LoneSurrogate` at that byte.
- `AfterHighBackslash`: `u` moves to `Hex { digits: 0, high: Some(..) }`; any
  other byte is `LoneSurrogate` at that byte.

Each appended character is counted against the string or key limit right
away, as `parse` does after each escape (`parse.rs:L484-486`).

At `finish`, an unfinished token ends as `parse` ends at the end of input: a
string, escape or hex digit run gives `UnexpectedEof` at the end;
`AfterHigh` and `AfterHighBackslash` give `LoneSurrogate` at the end (item 4
of section 2); a literal gives `UnexpectedEof`; a number is complete and is
validated like any other.

### 6.4 Input buffer

A `Vec<u8>` and a read position. Consumed bytes are never needed again, since
every token keeps what it needs (section 6.3). `feed` compacts before
appending: if everything was consumed it clears the buffer; otherwise, if the
consumed part is at least as long as the unconsumed part, it moves the
unconsumed part to the front. Each move copies at most as many bytes as were
consumed since the last one, so compaction costs O(1) per byte, amortized,
whatever the caller's pattern of `feed` and `next_event` calls.

`feed` keeps at most `max_input_bytes` bytes of input in total, plus the first
byte after that limit (section 7.2). Later bytes are dropped.

### 6.5 Line, column and path

Line and column follow `line_column` (`parse.rs:L72-84`) exactly: both start at
1, `\n` adds a line and resets the column, any other byte, not character, adds
1 to the column. They are updated as bytes are consumed. An error located
before the current position is always at the start of a token (number, key,
string), and no token contains a `\n` byte (control bytes are rejected inside
strings), so the token's start position is enough: offset `o` inside a token
that starts at line `l`, column `c`, offset `s`, is at line `l`, column
`c + (o - s)`.

The path is kept like `Streamer`'s (`stream.rs:L245-281`), with one change:
`Streamer` stores a key as a byte range of the input and decodes it when an
error is built (`parse.rs:L236-256`); the input is gone here, so a path
segment holds the decoded key. Same text, since only keys that passed
validation enter the path.

## 7. Error parity

### 7.1 Inputs without a wall: exact parity

Let the input be the concatenation of all fed bytes. If it is valid UTF-8,
does not start with `EF BB BF`, and is at most `max_input_bytes` long, then
for every way of splitting it into chunks, after `finish`:

- the events, leaving out `NeedMoreData`, equal `Streamer`'s, mapped as in
  section 5.2;
- the error, if any, equals `parse_with_limits`'s: kind, offset, line, column
  and path;
- if there is no error, the snapshot at `Eof` equals `parse`'s value.

This holds because the scan makes the same decisions as `walk_string`,
`parse_escape`, `walk_number`, `parse_literal` and `Streamer`'s state machine,
in the same order, and only ever waits for bytes those functions would read
anyway.

### 7.2 Walls: UTF-8, BOM and input size

`parse` runs three checks over the whole input before it parses
(`parse.rs:L42-70`). A stream does not have the whole input, so `PushStreamer`
checks each byte when the scan gets to it. The first byte that fails one of
these checks is the **wall**, at offset `W`:

- the start of the first invalid UTF-8 sequence, as
  `core::str::from_utf8(input).valid_up_to()` gives it. A sequence cut off by
  the end of input counts as invalid only after `finish`;
- offset 0, if the input starts with `EF BB BF`;
- offset `max_input_bytes`, if more bytes than that were fed.

The rule: **the scan never consumes the byte at `W`.** It may look at it to
learn that it is not a JSON byte the grammar expects. A non-ASCII byte is
never whitespace, a digit, a bracket or a quote, so it ends a number and stops
a whitespace run. For the size wall the byte at `W` is the real byte, which is
why `feed` keeps the first byte after the limit.

- When the scan would consume the byte at `W`, or report an error that blames
  it (`UnexpectedByte`, `TrailingData`, `InvalidEscape`,
  `InvalidUnicodeEscape`, or `LoneSurrogate` at that byte), it reports the wall
  error instead: `InvalidUtf8` (UTF-8 and BOM) or
  `LimitExceeded(InputBytes)` (size), at offset `W`, with the line and column
  of `W` and an empty path. These are the fields `parse` uses for these errors,
  except that `parse` reports a size error at offset 0.
- Any error the scan finds first is reported instead of the wall error. That
  includes errors located at `W` that did not need to look at the byte there,
  such as a string limit crossed by the scalar just before it.
- To tell whether a non-ASCII byte starts a wall, the scan needs its whole
  sequence (up to 4 bytes) or `finish`. A sequence split across chunks
  therefore waits for the next chunk, as with string content. The BOM check
  works the same way when `EF BB BF` is split 1+2 or 2+1.

**The behavioral difference from `parse`**, and the only one: `parse` makes
these three checks before anything else, so for an input with a wall it
reports the wall error, reports `InputBytes` at offset 0, and `Streamer::new`
returns no events. `PushStreamer` makes them when the scan reaches the byte.
Therefore:

1. it can return events for the part of the document before the wall;
2. an error the scan finds before reaching the wall wins over the wall error
   (for example `[1,]` followed by an invalid byte: `parse` reports
   `InvalidUtf8` at 4, `PushStreamer` reports `UnexpectedByte` at 3);
3. `InputBytes` is reported at offset `max_input_bytes`, the first byte that
   does not fit, instead of 0.

The `PushStreamer` rustdoc lists each of these differences, with the cases of
test 13 in section 12 as examples, and each case has its own test that pins the
exact error.

### 7.3 Truncation and `finish`

Before `finish`, running out of bytes inside anything returns `NeedMoreData`,
never `UnexpectedEof`. After `finish`, the end of input is handled as `parse`
handles it (section 6.3), at the same offset. An empty input followed by
`finish` gives `UnexpectedEof` at 0, or a limit error at 0 under limits that
allow no node, like `parse`.

### 7.4 Trailing data

After the root value, whitespace is consumed. Any other byte gives
`TrailingData` at its offset, as in `parse` (`parse.rs:L32-35`), subject to
section 7.2 for a non-ASCII byte.

### 7.5 Latching and misuse

As in `Streamer` (`stream.rs:L303-310`): once any method returns an error,
`feed`, `finish`, `next_event` and `advance` return that same error from then
on. `snapshot` keeps working.

`feed` after `finish`, including with an empty chunk, returns
`FeedAfterFinish` and latches it. Its offset is the number of bytes fed before
the call, with the line and column of that offset and no path (it is not a
position in the document). `finish` twice is allowed and does nothing.

### 7.6 Limits

Every limit is checked at the point and in the order `parse` checks it:

| Limit | Checked | Offset | Path |
|---|---|---|---|
| `InputBytes` | when the scan reaches the byte at `max_input_bytes` (section 7.2) | `max_input_bytes` (`parse`: 0) | empty, as `parse` |
| `Depth` | at `{` or `[` | that byte | includes the value's segment |
| `StringBytes`, `KeyBytes` | as each scalar or escape is appended | the end of the scalar or escape that crossed the limit | the value's path (a key: the object's path) |
| `NumberBytes` | as soon as the number text is longer than the limit | the number's start | the value's path |
| `ArrayItems` | at the value start (section 6.2) | the value start | the array's path |
| `ObjectMembers` | after a key's closing quote and duplicate check | after the closing quote | the object's path |
| `TotalNodes` | at the value start, after `ArrayItems` | the value start | includes the new segment |
| `TotalDecodedStringBytes` | at the closing quote of every string and key | after the quote | the value's path (a key: the object's path) |

`NumberBytes` is reported as soon as the text is too long, without waiting for
the end of the number; `parse` gives the same result, since the text only
grows. This also bounds the memory a number can take.

## 8. Memory

Without a snapshot, memory is bounded by `JsonLimits` and the caller's chunk
size, not by the input length:

| Part | Bound |
|---|---|
| Unconsumed input | the bytes fed since the last `NeedMoreData`; after a drain, at most 3 bytes (a split sequence). In any case at most `max_input_bytes + 1`. |
| Current string or key | `max_string_bytes` or `max_key_bytes` |
| Current number | `max_number_bytes` |
| Open containers | `max_depth` entries |
| Path | `max_depth` segments, keys within `max_key_bytes` |
| Key sets of open objects | their keys; all keys count toward `max_total_decoded_string_bytes` |
| Pool of emptied key sets | at most one per nesting level |
| Pending event | one |

With a snapshot, add the tree: the same size as `parse`'s result for the part
scanned so far. A completed string is then copied once into its event.

## 9. Complexity

Let `n` be the number of bytes fed, `k` the number of calls, `d` the maximum
depth.

- Every byte is consumed once. A byte that is only looked at (the byte after a
  number, the first byte of a value) is looked at again at most once per call.
  A split UTF-8 sequence is read again at most 3 times per chunk that does not
  complete it. Compaction is amortized O(1) per byte. Total: O(n + k).
- String runs are checked with `core::str::from_utf8` and copied with
  `push_str`, as in `walk_string`.
- With a snapshot, each call that changes the tree walks from the root to the
  innermost open container: O(d) per call, at most once per call (decoded text
  is gathered during the call and written once). Total: O(n + k*d). `d` is at
  most `max_depth` (64 by default). The innermost open container is always the
  last child of its parent, so the walk follows "last child" at every level
  and needs no stored indices.
- No step depends on the length of the document scanned so far.

## 10. Implementation plan

New:

- `src/push.rs`: `PushStreamer`, `PushEvent`, and the scanner. Exported from
  `lib.rs` next to `Streamer`.
- `examples/push_stream.rs`.

Changed, without changing behavior:

- `src/error.rs`: the `FeedAfterFinish` variant and its `Display` arm.
- `src/parse.rs`: `hex_value` becomes `pub(super)`. Nothing else.
- `src/value.rs`: `pub(crate) fn last_value_mut(&mut self) -> Option<&mut JsonValue>`
  on `JsonObject`, for the snapshot. No public API.
- `src/stream.rs` and `src/stream/differential_tests.rs`: test-only visibility
  so the push tests can reuse `VALID`, `INVALID` and `tight_limits` (section
  12).

Reused: `JsonLimits`, `JsonError::new` and `with_path`, `JsonPath`,
`KeySet<'static>` (in the end not reused, see the follow-up), `is_valid_json_number`, `decode_number`, `hex_value`, the
surrogate arithmetic. The escape and number walks in `parse.rs` cannot pause
in the middle of a token, so the scanner has its own resumable versions, and
the differential tests prove they agree with `parse`.

`parse` and `Streamer` are not touched: their code paths do not change, and
`frozen_behavior` plus the existing benchmarks (`json::parse ...`,
`json::stream mixed 1MiB`) are compared before and after.

## 11. Repository rules

- Zero dependencies, including dev-dependencies. The benchmark against other
  crates lives outside the repository (section 13).
- No `unsafe`. `no_std` + `alloc`; built and tested with
  `--no-default-features`.
- MSRV 1.85.
- No panics in non-test code: `src/push.rs` denies `clippy::unwrap_used`,
  `clippy::expect_used`, `clippy::indexing_slicing`, `clippy::panic`,
  `clippy::unreachable`, `clippy::todo`, `clippy::unimplemented` and
  `clippy::arithmetic_side_effects` at module level. Counters use saturating or
  checked arithmetic. A broken invariant returns an error, as
  `stream.rs:L405-409` does. The module's tests live outside it so the lints
  stay in force for all of it.
- Every public item has a doc comment and a doctest.
- No em-dashes or en-dashes, no `#[allow]`.

## 12. Test plan

These are the acceptance criteria. "Agrees" means: events equal `Streamer`'s
(mapped, `NeedMoreData` left out), the error equals `parse_with_limits`'s
field by field, and on success the snapshot at `Eof` equals `parse`'s value.

1. **Differential.** Every `VALID` and `INVALID` input of
   `src/stream/differential_tests.rs` and every input of
   `tests/frozen_behavior.rs`, under each limit profile those tests use, fed
   whole, in fixed chunk sizes 1, 2, 3, 7 and 64, and in pseudo-random splits;
   for inputs without a wall it must agree, for inputs with a wall it must
   match the wall oracle (item 9). For `frozen_behavior.rs`, see decision 7.
2. **Every split point.** For each document below, every split into two
   chunks at every byte index, and byte by byte: a string with the
   `\u00e9` escape, the surrogate pair `\ud83d\ude00`, raw 2, 3 and
   4 byte UTF-8, `-0.5e+10`, `0`, `-0`, `true`, `false`, `null`, nesting at
   exactly `max_depth` and one past it, `[]`, `{}`, a duplicate key, and the
   BOM split 1+2 and 2+1.
3. **Snapshot table.** A list of (prefix, expected snapshot) pairs covering
   every rule of section 5.3: `None` before the root; open containers; a key
   absent until its value starts; a string prefix that holds back a partial
   escape, a partial `\u` escape at each digit count, a high surrogate
   waiting for its low half, and a split UTF-8 sequence at each split point;
   a number absent until complete (`-`, `1`, `1.`, `1e`, `1e+`); a literal
   absent until complete; the snapshot after an error.
4. **LLM fixture.** A tool-call arguments object with a long multi-line
   `content` string holding escapes (`\n`, `\"`, `\\`, `\t`, `\u` escapes)
   and raw Unicode, fed in chunks of every size from 1 to 50. After each
   chunk, the previous snapshot's `content` is a prefix of the current one
   (it only grows); at the end the snapshot equals `parse`'s value.
5. **Linear time.** Under `cfg(test)`, the scanner counts the bytes it
   inspects (consumed, looked at, and read again). Feeding a 1 MiB string one
   byte at a time, with limits that allow it, must inspect at most `4n + c`
   bytes for a small constant `c`; the same with a snapshot, and the tree walks
   must be at most one per call.
6. **Limits.** Every `JsonLimitKind` at its boundary and one past it, every
   chunking of item 1, compared with `parse`; `InputBytes` against section 7.2
   (offset `max_input_bytes`), including a number that crosses the limit.
7. **Random documents.** An xorshift generator in the test module (no
   proptest, no rand) builds valid documents and mutated copies (byte flips,
   truncations, insertions, invalid UTF-8), each checked as in item 1.
8. **Determinism.** For random inputs, random chunkings and random
   interleavings of `feed`, `next_event` and `advance`: the same events and
   error every time.
9. **Wall oracle.** For an input with a wall at `W`, the expected result is
   `parse` (and `Streamer`) on the input cut at `W` with one `0x01` byte
   appended: `0x01` is, like a non-ASCII byte, not whitespace, not part of any
   token, and an error wherever it is consumed. If that error is located before
   `W`, or at `W` without blaming the byte, it is expected as is; if it blames
   the byte at `W`, the wall error is expected. Cases the substitution cannot
   model (a number running into the size wall, `LoneSurrogate` at `W`) have
   hand-written expectations.
10. **Misuse and latching.** `feed` after `finish` (empty and non-empty
    chunk), every method after an error, `finish` twice, calls after `Eof`.
11. **Existing tests.** All pass unchanged, including `frozen_behavior` with
    `frozen_behavior.txt` byte for byte.
12. **Builds and quality.** `cargo test --no-default-features`, the MSRV build,
    the four `no_std` CI targets, the repository's coverage target, and
    `cargo mutants` on `src/push.rs` with no surviving mutant other than
    timeouts.
13. **Pinned differences from `parse`.** One test per difference of section
    7.2, each asserting the full error (kind, offset, line, column, path) of
    both `parse` and `PushStreamer`, for every chunking of item 1:

    | Difference | Input and limits | `parse` | `PushStreamer` |
    |---|---|---|---|
    | `InputBytes` offset | `[1, 2]`, `max_input_bytes(3)` | `InputBytes` at 0, 1:1, `$` | `InputBytes` at 3, 1:4, `$` |
    | Earlier grammar error before invalid UTF-8 | `[1,]` then `0xFF` | `InvalidUtf8` at 4, 1:5, `$` | `UnexpectedByte` at 3, 1:4, `$[1]` |
    | Error at the wall that does not look at it | `"abc` then `0xFF`, `max_string_bytes(2)` | `InvalidUtf8` at 4, 1:5, `$` | `StringBytes` at 4, 1:5, `$` |
    | Earlier error before a BOM | `EF BB BF 31`, `max_total_nodes(0)` | `InvalidUtf8` at 0, 1:1, `$` | `TotalNodes` at 0, 1:1, `$` |
    | Events before the wall | `[1,` then `0xFF` | `Streamer::new` fails, no events | `ArrayStart(0)`, `Number(1)`, then `InvalidUtf8` at 3, 1:4, `$` |

    The test also checks the same input without the difference (a BOM with
    default limits, invalid UTF-8 with no earlier error) gives `parse`'s exact
    error.

## 13. Benchmark plan

A standalone crate in a temporary directory outside the repository, with its
own `[workspace]` and lockfile, depending on `reliakit-json` by path and on the
competitors from crates.io. Nothing of it is committed; the repository's
`Cargo.lock` and the zero-dependency CI check stay untouched. The follow-up
section of this RFC will contain its full `Cargo.toml`, source, and the command
that runs it.

**Inputs.** A tool-call arguments object,
`{"path": "...", "content": "..."}`, whose `content` is generated source code
(multiple lines, `\n`, `\"`, `\\` and `\t` escapes, raw non-ASCII text), sized
to 1 KiB, 10 KiB and 100 KiB in total. Chunk sizes 1, 5, 20 and 50 bytes.

**What each library does after every chunk**, so that it has the current
partial value:

| Library | After each chunk |
|---|---|
| `reliakit-json` | `feed(chunk)`, `advance()`, `snapshot()` |
| `partial-json-fixer` | `fix_json_parse(whole buffer)`; and separately `fix_json(whole buffer)` then `serde_json::from_str` |
| `jsonrepair-rs` | `jsonrepair_value(whole buffer)` (repair, then serde_json) |
| `json-stream-parser` | `add_char` for each character of the chunk, then `get_result()` |
| `stream-rs` | not measured: it exposes no partial value |

**Measures.** Total time for the whole stream, as the median of repeated runs
(`std::time::Instant`); the number of runs is recorded per row and reduced for
rows where one run takes more than 20 seconds. Bytes processed: the sum of the
bytes each library reads (for the re-parsing libraries, the sum of the buffer
lengths). Before timing, the harness checks that every library's final value
equals `parse`'s. The table reports the numbers as measured, with the CPU,
`rustc` version and profile; no rounding in our favor, and rows where another
library is faster stay in the table.

**No regression.** `cargo bench -p reliakit-benches` (the `json::parse` and
`json::stream` rows) before and after, reported side by side.

## 14. Docs and release prep

- Crate docs and `README.md`: a section "Incremental parsing for LLM
  streaming" with a runnable example (a doctest), the snapshot rules, and the
  difference from `parse` (section 7.2), plus the benchmark table.
- `examples/push_stream.rs`, registered in `Cargo.toml` as
  `[[example]] name = "json_push_stream"`, like `json_basic`.
- `Cargo.toml`: version `1.2.0`; keywords
  `["json", "strict", "no-std", "llm", "reliability"]`; description, for
  example: "Strict, bounded, and deterministic JSON for reliability-sensitive
  Rust, with incremental parsing for LLM streaming. no_std + alloc,
  zero-dependency."
- `CHANGELOG.md`: an entry under Unreleased in the existing format.
- Version mentions that must match `Cargo.toml` (repository rule): root
  `README.md` and `README.id.md` (install block and crate table), the crate
  `README.md` (four `version = "1.1"` lines), and `skills/reliakit/SKILL.md`
  (version column).
- Not published.

## 15. Decisions

All accepted on 2026-12-13:

1. **`advance`** is added (section 5.1). `feed` only buffers.
2. **Snapshot constructor**: `with_snapshot(limits)`, not
   `with_snapshot(self, bool)` (section 4).
3. **`Eof` only after `finish`**: after a complete root, `NeedMoreData` until
   `finish` (section 5.2).
4. **`InputBytes` position**: offset `max_input_bytes`, its line and column,
   empty path (section 7.2).
5. **Which error wins at a wall**: whatever the scan finds first, including an
   error at `W` that does not look at the byte there (section 7.2). Every
   difference from `parse` is listed in the `PushStreamer` rustdoc and pinned
   by its own test (section 12, item 13).
6. **`FeedAfterFinish`**: that name, the text "input fed after finish",
   latched, offset = bytes fed so far, no path (section 7.5). `JsonErrorKind`
   is `#[non_exhaustive]`, so the variant is additive and fits `1.2.0`.
7. **Push checks over the `frozen_behavior.rs` inputs**: one call in `summary`
   to a new helper in the same file; `frozen_behavior.txt` stays byte for byte
   the same.
8. **Test-only visibility**: `VALID`, `INVALID` and `tight_limits` become
   `pub(crate)` and their module `pub(crate)` under `#[cfg(test)]`.
9. **Clippy restriction lints in `src/push.rs`** (section 11).
10. **Example name** `json_push_stream`.
11. **Version mentions** go to `1.2` in the same change as `Cargo.toml`: the
    root `README.md` and `README.id.md` together, the crate `README.md`, and
    `skills/reliakit/SKILL.md`.
12. **Benchmark extras**: partial-json-fixer both ways (section 13), and our
    streamer with and without snapshot.
13. **Tracking issue**: none. The RFC's pull request is enough.

## Verification done for this RFC

- Every competitor claim in section 3 was read in the published source of the
  listed version, downloaded from crates.io into a directory outside the
  repository; the checksums are listed there.
- A throwaway program outside the repository, depending on the four crates at
  those versions, ran the behaviors marked "verified" in section 3 and
  produced:

  ```text
  jsp nested partial      : {"args":null,"name":"write"}
  jsp lenient 'te'        : true
  jsp dup keys            : {"a":2}
  pjf invalid '[1,,2'     : Ok("[1]")
  pjf lenient '{a:1}'     : Ok("{null: 1}")
  jr  strict partial      : Err("JSON repair error at position 59 (line 1, col 60): Strict mode rejected input that requires JSON repair")
  jr  dup keys            : Ok("{\"a\":1,\"a\":2}")
  srs nested partial      : out=[] has_partial=true
  srs invalid '{,}[1,,2]' : out=["{,}", "[1,,2]"]
  ```

- A second throwaway program, depending on `reliakit-json` at `007d966` by
  path, confirmed every `parse` result this RFC quotes: empty input
  (`UnexpectedEof` at 0; `TotalNodes` at 0 with no node allowed), the
  `LoneSurrogate` offsets at the end of input (7 and 8), after a non-low escape
  (13) and for a lone low surrogate (7), the BOM (`InvalidUtf8` at 0,
  and at 6 when a later byte is invalid), a truncated scalar (`InvalidUtf8` at
  3), `InputBytes` at 0, the string limit offsets (after the crossing scalar,
  also for truncated input), `ArrayItems` at 4 for `[1, ` and at 6 for
  `[1,   2]`, `TrailingData` at 2 after `12` and a non-ASCII byte,
  `InvalidNumber` at 0 for `1.` followed by `0x01`, `UnexpectedByte` at 0 for a
  valid non-ASCII root, the key total limit, the member limit, the duplicate
  key offset, and a line and column after a newline.

## Follow-up (filled in after implementation)

### What was built, and where it differs from the plan

The public API is the one of section 4: `PushStreamer::{new, with_snapshot,
feed, finish, next_event, advance, snapshot}`, `PushEvent` (11 variants,
`#[non_exhaustive]`) and `JsonErrorKind::FeedAfterFinish`. Three changes
from the plan:

1. **Own duplicate-key set.** Section 10 planned to reuse the parser's
   `KeySet<'static>`. Comparing the bench binaries before and after showed
   that sharing it changed the parser's machine code: `KeySet::clear` and the
   `BTreeMap<Cow<str>, _>` insert were no longer inlined into
   `parse_object`, because they had a second caller. `PushStreamer` now has
   its own `Keys` set over `String`, with the same small-then-`BTreeSet`
   scheme and the same threshold (32). `parse.rs` keeps only the change
   planned (`hex_value` is `pub(super)`).
2. **String text in the token.** The token always holds the decoded text,
   which the event needs; with a snapshot the text of a string value is also
   appended to the tree. Section 6.3 is updated to say so.
3. **Test time.** The frozen-behavior hook runs every input at chunk sizes
   1, 2, 3, 7, 64 and a random mix; the call pattern (drain after each feed,
   once per feed, only at the end) varies at sizes 1 and the mix only, and
   inputs over 16 KiB run at 7 and the mix only. The test takes about 40 s
   in a debug build instead of 4 s (113,044 small inputs).

### Tests

All in `src/push_tests.rs` (unit, so they can use `VALID`, `INVALID`,
`tight_limits` and the `cfg(test)` counters), the shared oracle
`tests/support/push_oracle.rs`, and one call in `tests/frozen_behavior.rs`:

| Section 12 item | Test |
|---|---|
| 1 differential | `differential_corpus_agrees_with_parse`; every `frozen_behavior` input through the hook |
| 2 split points | `every_split_point_agrees_with_parse`, `bom_split_one_two_and_two_one` |
| 3 snapshot table | `snapshot_table` |
| 4 LLM fixture | `llm_tool_call_content_grows_and_ends_equal_to_parse` (chunk sizes 1..=50) |
| 5 linear time | `one_byte_at_a_time_is_linear` (1 MiB string, 1 byte per feed: bytes inspected <= 4n + 64; with a snapshot, tree walks <= calls + 2, the 2 being the insert of the root and the final flush), `whole_document_is_inspected_about_once`, `parsed_bytes_are_dropped` (1 MiB fed 10 bytes at a time: the buffer never holds more than 40 bytes), `partly_parsed_buffer_is_compacted` (the caller leaves bytes unparsed: the buffer stays within a chunk plus twice the tail) |
| 6 limits | `every_limit_trips_like_parse`, `input_bytes_trips_at_the_first_byte_over_the_limit`, `duplicate_keys_in_small_and_large_objects` |
| 7 random | `fuzz_agrees_with_parse`, `random_documents_and_mutations_agree_with_parse` |
| 8 determinism | `random_call_patterns_give_the_same_result`, `random_interleavings_with_advance_give_the_same_result`; every `check` also runs three call patterns |
| 9 wall oracle | `tests/support/push_oracle.rs`; hand-written cases in `walls_the_oracle_does_not_model`, `input_bytes_trips_at_the_first_byte_over_the_limit`, `misplaced_valid_character_before_invalid_utf8_is_unexpected_byte`, `truncated_character_in_a_string_fails_before_finish` |
| 10 misuse and latching | `truncated_input_needs_more_data_until_finish`, `empty_input_is_unexpected_eof_at_zero`, `complete_root_waits_for_finish_then_eof_repeats`, `errors_are_latched_by_every_method`, `feed_after_finish_is_an_error_and_latched` |
| 11 existing tests | unchanged and passing; `frozen_behavior.txt` byte-identical |
| 12 builds and quality | `--no-default-features` tests, MSRV 1.85 check (all features and none), `cargo check` on the four no_std CI targets; `cargo mutants` (see below) |
| 13 pinned differences | `difference_input_bytes_offset`, `difference_earlier_grammar_error_wins_over_invalid_utf8`, `difference_error_found_without_reading_the_invalid_byte_wins`, `difference_earlier_error_wins_over_a_byte_order_mark`, `difference_events_before_the_invalid_byte`, plus `without_the_difference_the_error_is_parse_error` |

**Mutation testing.** `cargo mutants -f crates/reliakit-json/src/push.rs
-p reliakit-json -- --lib --all-features` (cargo-mutants 27.1.0, unit tests
only, so each mutant takes seconds): 265 mutants, 77 unviable. The first run
missed 14. Nine showed gaps in the tests and are now caught: `compact` (the
memory test read the unparsed byte count instead of the bytes held), two
branches of `blame` (a valid character before invalid UTF-8; a character cut
by `max_input_bytes`), and two of the string scan (a truncated character
followed by a quote, which must fail before `finish`; a string running into
`max_input_bytes`). Five were equivalent, no test can tell them
apart: `|` replaced by `^` in `value << 4 | digit` and `hi << 10 | lo` (the
low bits are zero), now written with `wrapping_add` so no such mutant is
generated; and the three variants of the small-to-`BTreeSet` threshold in
`Keys::insert` (only the data structure changes), now excluded in
`.cargo/mutants.toml` with that reason, like the existing exclusions. Three
mutants (`finish` returning `Ok(())` without finishing, and two in the loop
condition of `scan`) first timed out, because a test waited for `Eof` without
a bound; the tests now fail on `NeedMoreData` after `finish`, so they are
caught. The CI job over the pull request's diff (full test suite) ends with
261 mutants: 183 caught, 78 unviable, none missed, no timeouts.

The two random-input tests also assert that the oracle gives an exact
expectation (not only the consistency checks across chunkings) for more than
93% of their inputs. The surrogate-pair bug found by
`random_documents_and_mutations_agree_with_parse` during development (the
pair was combined with `|` instead of `+`, wrong for high surrogates from
`U+D840`) is fixed and covered by that test.

### Existing benchmarks, before and after

`benches/serialization.rs`, rows `json::*`, built from `113cdbd` (before any
code change) and from the implementation, run alternately 7 times each on the
same machine (the bench binaries were copied out and run directly with the
filter `json`). Median and range of the 7 runs:

| Row | Before, median | After, median | Change | Before, range | After, range |
|---|---:|---:|---:|---:|---:|
| `json::parse` | 0.185 ms | 0.196 ms | +6.4% | 0.165 to 0.202 | 0.173 to 0.205 |
| `json::parse mixed 1MiB` | 34.551 ms | 33.745 ms | -2.3% | 33.447 to 37.299 | 33.017 to 37.263 |
| `json::parse long strings 1MiB` | 5.469 ms | 5.605 ms | +2.5% | 5.255 to 6.248 | 5.405 to 6.498 |
| `json::parse numbers 1MiB` | 17.382 ms | 16.653 ms | -4.2% | 16.123 to 18.283 | 15.581 to 17.643 |
| `json::parse small objects` | 52.923 ms | 50.599 ms | -4.4% | 50.093 to 56.608 | 48.915 to 59.902 |
| `json::parse wide object 50k` | 38.638 ms | 40.041 ms | +3.6% | 36.956 to 43.763 | 36.622 to 49.213 |
| `json::stream mixed 1MiB` | 14.208 ms | 13.263 ms | -6.7% | 12.403 to 14.555 | 12.439 to 17.196 |

The changes go both ways and every "after" range overlaps its "before"
range; an earlier 3-run comparison had `numbers` at +7.1% and `long strings`
at -5.0%, a 5-run rerun of `numbers` gave +3.7%, and this 7-run one gives
-4.2%. The machine is a shared VM (load average about 6 on 6 vCPUs), so a
few percent is noise. The parser's source is unchanged (only `hex_value`
became `pub(super)`), `size_of` of `JsonError`, `JsonErrorKind`, `JsonValue`
and `Result<JsonValue, JsonError>` is the same before and after (56, 1, 32,
56 bytes). Comparing the symbol sizes of the two bench binaries (`nm -S`),
every parser and streamer function has the same size except
`Parser::parse_object` (0x14d5 to 0x1479 bytes), `Parser::release_key_set`,
`KeySet::insert` (+6 bytes), `Streamer::on_literal_value` (0x292 to 0x243)
and some drop glue: inlining and codegen-unit partitioning shift when the
crate has more code. Same size does not prove identical instructions; the
benchmark is the measure.

### Competitor benchmark

The benchmark is now in the repository, in `bench/partial-json-compare/`
(its own workspace, exact version pins, committed lockfile; edition 2024 and
two clippy fixes that do not change what is measured), with a check of the
json-stream-parser claims. The reliakit-json README shows a later run of it;
the numbers below are the run this RFC was written with.

Set up as in section 13, with these details:

- The documents are tool calls of exactly 1024, 10240 and 102400 bytes:
  `{"name":"write_file","arguments":{"path":"src/main.rs","content":"...","mode":"overwrite","tags":["rust","cli"]}}`,
  whose `content` repeats a line of Rust with `\n`, `\t`, `\"` and `\\`
  escapes and raw 2 and 4 byte UTF-8, padded with `x` to the size.
- A chunk is the chunk size in bytes, extended to the next char boundary,
  because the competitors take `&str` or `char`. Every library gets the same
  chunks.
- `jsonrepair-rs` is called as `jsonrepair` then `serde_json::from_str`,
  which is what its `jsonrepair_value` does (`src/lib.rs` L339 and L521-530 in
  0.2.7), so the `serde` feature is not needed.
- `reliakit-json events only` is `feed` + `advance` without a snapshot: it
  validates but keeps no value, so it is not checked against `parse` at the
  end; every other library's final value is, and all matched.
- Each case runs up to 11 times while its total stays under 20 seconds, and
  at least 3 times; the median is reported, with the run count where it is
  below 11.
- Machine: shared VM, 6 vCPUs, AMD EPYC, load average about 6 from other
  jobs during the run; rustc 1.100.1; release profile (default settings);
  serde_json 1.0.157 resolved.

`Cargo.toml`:

```toml
[package]
name = "push-bench"
version = "0.0.0"
edition = "2021"
publish = false

# Standalone: not part of the reliakit workspace, so the repository's
# Cargo.lock and its zero-dependency check are not involved.
[workspace]

[dependencies]
reliakit-json = { path = "/path/to/reliakit/crates/reliakit-json" }
partial-json-fixer = "=0.5.5"
jsonrepair-rs = "=0.2.7"
json-stream-parser = "=0.1.5"
serde_json = "1"

[profile.release]
debug = false
```

`src/main.rs`:

```rust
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
                s.feed(doc[a..b].as_bytes()).unwrap();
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
                s.feed(doc[a..b].as_bytes()).unwrap();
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
                if let Ok(fixed) = jsonrepair_rs::jsonrepair(&buf) {
                    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&fixed) {
                        last = black_box(value);
                    }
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
```

Run from the crate's directory, with `path` pointing at a reliakit checkout:

```sh
cargo run --release > results.md
```

Results (time for the whole document):

| Document | Chunk | reliakit-json snapshot | reliakit-json events only | partial-json-fixer `fix_json_parse` | partial-json-fixer `fix_json` + serde_json | jsonrepair-rs + serde_json | json-stream-parser |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 KiB | 1 B | 0.121 ms | 0.107 ms | 1.349 ms | 4.960 ms | 9.540 ms | 0.110 ms |
| 1 KiB | 5 B | 0.052 ms | 0.075 ms | 0.347 ms | 1.163 ms | 2.364 ms | 0.104 ms |
| 1 KiB | 20 B | 0.028 ms | 0.018 ms | 0.107 ms | 0.266 ms | 0.360 ms | 0.069 ms |
| 1 KiB | 50 B | 0.021 ms | 0.015 ms | 0.029 ms | 0.104 ms | 0.135 ms | 0.088 ms |
| 10 KiB | 1 B | 1.102 ms | 1.066 ms | 119.2 ms | 384.3 ms | 529.9 ms | 0.945 ms |
| 10 KiB | 5 B | 0.389 ms | 0.302 ms | 22.1 ms | 74.5 ms | 98.5 ms | 0.735 ms |
| 10 KiB | 20 B | 0.213 ms | 0.130 ms | 5.092 ms | 20.1 ms | 30.8 ms | 0.842 ms |
| 10 KiB | 50 B | 0.146 ms | 0.100 ms | 2.035 ms | 8.488 ms | 11.0 ms | 0.748 ms |
| 100 KiB | 1 B | 12.0 ms | 14.6 ms | 10.93 s (3 runs) | 31.98 s (3 runs) | 48.83 s (3 runs) | 9.212 ms |
| 100 KiB | 5 B | 3.769 ms | 3.019 ms | 1.94 s | 7.45 s (3 runs) | 11.68 s (3 runs) | 8.024 ms |
| 100 KiB | 20 B | 1.862 ms | 1.286 ms | 541.9 ms | 1.93 s | 3.16 s (7 runs) | 8.481 ms |
| 100 KiB | 50 B | 1.605 ms | 1.035 ms | 210.0 ms | 803.3 ms | 1.19 s | 7.615 ms |

What the numbers show:

- The three repair-based contenders re-read the whole buffer after every
  chunk: their time grows with the square of the document size (100 KiB at
  1-byte chunks: 11 s to 49 s). `PushStreamer` and json-stream-parser grow
  linearly.
- json-stream-parser is faster than `PushStreamer` at 1-byte chunks on the
  10 and 100 KiB documents (0.945 ms against 1.066 and 1.102 ms; 9.2 ms
  against 12.0 and 14.6 ms) and about level on 1 KiB. From 5-byte chunks on,
  `PushStreamer` is faster, because it handles a chunk at once while
  json-stream-parser takes one `char` at a time. json-stream-parser is
  lenient and shows open nested containers as `null` (section 3).
- The two `PushStreamer` modes are within noise of each other at 1-byte
  chunks (the snapshot mode was faster on 100 KiB in this run). On the 10
  and 100 KiB documents at 5 to 50-byte chunks the snapshot costs 25% to 64%
  more; on 1 KiB the times are too small to separate from noise (at 5-byte
  chunks the snapshot run was the faster one).

