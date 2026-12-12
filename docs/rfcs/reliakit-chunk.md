# RFC: reliakit-chunk

Status: Draft (not implemented). Tracking issue: #233.

## Summary

`reliakit-chunk` is a content-defined chunker: it splits a byte stream into
chunks whose boundaries depend on the content, so an insert or delete changes
only the chunks around it. It implements FastCDC 2020 and produces **the same
cut points as the `fastcdc` crate's `v2020` module** for the same sizes,
normalization level and seed.

Priorities: deterministic and permanent cut points, validated configuration,
no allocation in the core, no panic path, zero third-party dependencies,
`#![forbid(unsafe_code)]`, `no_std`.

This RFC proposes the design only. Nothing is implemented until it is accepted.

## Source this RFC is based on

Every statement below about what `fastcdc` does points at its source, read from
a clone kept outside this workspace. `fastcdc` is not a dependency or a
dev-dependency of anything here.

| | |
|---|---|
| Repository | `github.com/nlfiedler/fastcdc-rs` |
| Released version | `5.0.0` (tag commit `eeb3cbe8ed4e`) |
| Commit read | `b025a70229a13d9482c943d27e494c40e84e0892` (6 commits after the tag) |
| File | `src/v2020/mod.rs` |
| License | MIT, Copyright (c) 2019 Nathan Fiedler |

Line numbers written as `L123` refer to `src/v2020/mod.rs` at commit `b025a70`.
Between the `5.0.0` tag and that commit the scan loop was unrolled
(`scan_region`, L408-461) and the returned hash changed for odd-length tails
(L401-403). The cut points did not change: the research program described in
"Verification done for this RFC" gives identical results against both.

## 1. Purpose and users

Deterministic chunking for deduplication, backup and sync: store or send each
distinct chunk once, and find the changed region of a file by comparing chunk
lists. The crate is meant to run everywhere reliakit runs: servers, WASM,
embedded and other `no_std` targets.

It is **not** a fit when:

- fixed-size blocks are enough (no inserts or deletes in the data, or the
  consumer needs seekable equal-size blocks),
- the chunker must be compatible with a tool that uses another algorithm
  (Rabin, Buzhash, FastCDC 2016, ronomon),
- chunk boundaries must be secret against a capable attacker (see section 7),
- content hashing, compression or encryption is wanted from the same crate
  (see non-goals).

## 2. Algorithm

FastCDC 2020 with normalized chunking, levels 0 to 3, default 1. All hash
arithmetic uses `wrapping_*` and shifts that discard high bits. There is no
panic path: no indexing that can go out of bounds, no `unwrap`/`expect` on
input-dependent values, no arithmetic that can overflow.

### 2.1 What `fastcdc` does

For one chunk starting at the head of `source`, with sizes `min`, `avg`, `max`:

**(d) Short input and clamping** (L365-374). `remaining = source.len()`. If
`remaining <= min` the whole rest is one chunk and nothing is hashed (L366-367).
Otherwise `center = avg`; if `remaining > max` then `remaining = max`, else if
`remaining < center` then `center = remaining`.

**(c) Even rounding** (L377-379). `center &= !1`, `end = remaining & !1`,
`scan_start = min & !1`. When `remaining` is odd its last byte is never tested
as a cut candidate; the comment at L395-400 says so.

**(a) Two bytes per step** (L422-434, the `scan_pair_or_return` macro). The
hash starts at 0 at `scan_start`; bytes before `min` are not hashed at all. For
each pair of bytes:

1. `hash = (hash << 2).wrapping_add(GEAR_LS[first])`, then test
   `hash & mask_ls == 0` (L424-425).
2. `hash = hash.wrapping_add(GEAR[second])`, then test `hash & mask == 0`
   (L429-430).

`mask_ls` is `mask << 1` (L641-642) and `GEAR_LS[i]` is `GEAR[i] << 1` (checked
for all 256 entries). This is not an ordinary one-byte-at-a-time gear hash.

**(b) What a hit returns** (L427, L432). A hit on the first byte returns the
index of that byte; a hit on the second returns the index of the second. The
returned value is the chunk length, so the byte that was just hashed is **not**
part of the chunk: it becomes the first byte of the next one. The cut point is
therefore one byte behind the read position for a second-byte hit and two bytes
behind it (after the pair) for a first-byte hit.

**Regions** (L380-394). Pairs in `scan_start..center` use the strict mask
`mask_s`; pairs in `center..end` use the loose mask `mask_l`. If nothing hits,
the chunk is `remaining` bytes long (L404), which is `max` or the end of input.

**(e) Even sizes** (L362-364, L627-629). `min`, `avg` and `max` must be even;
an odd value "truncates when halved and silently shifts those boundaries by one
byte" (L356-361). This is a `debug_assert!` only.

**(f) Mask selection** (L467-486). `bits = (avg as f64).log2().round() as u32`,
`mask_s = MASKS[bits + level]`, `mask_l = MASKS[bits - level]`, with `MASKS` the
26-entry table at L83-110.

**(g) Seed** (L268-287). A zero seed uses the built-in tables. Otherwise every
`GEAR` entry is XORed with `seed` and every `GEAR_LS` entry with `seed << 1`.

**(h) Bounds** (L55-65, L621-629). `min` in `64..=1_048_576`, `avg` in
`256..=4_194_304`, `max` in `1024..=16_777_216`. All nine checks are
`debug_assert!`, so release builds accept anything.

Two things the list above does not say, both found while reading:

- **Ordering is not checked at all.** Nothing compares `min`, `avg` and `max`
  with each other. With `avg > max`, a release build indexes past the clamped
  window and panics (`FastCDC::new(&data, 64, 4096, 1024)` on 5000 bytes:
  "index out of bounds: the len is 1024 but the index is 1024"). With
  `min = 2`, below the documented bound, a release build runs and returns
  chunks.
- **Only the low 48 bits of a seed matter.** The highest bit set in any entry
  of `MASKS` is bit 47, and the hash is built only from shifts left and
  additions, so bits 48 to 63 of a gear value can never reach a tested bit.
  Changing seed bits 48 to 63 left every cut point unchanged in 400 of 400
  runs. Separately, `seed << 1` drops bit 63.

### 2.2 What `reliakit-chunk` does

The same computation, specified per byte so that the one-shot and streaming
paths share one definition. Let `i` be the index of a byte inside the current
chunk (the first byte is 0):

1. If `i < min`, the byte is not hashed.
2. Otherwise pick the mask by position: `mask_s` when `i < avg`, else `mask_l`.
   Because `avg` is even, both bytes of a pair always use the same mask, which
   is what the `center` split in `fastcdc` does. The `center = remaining` case
   (d) needs no special handling: it only applies when `remaining < avg`, and
   then every tested position is below `avg` anyway.
3. If `i` is even: `hash = (hash << 2).wrapping_add(table[byte] << 1)`. If
   `hash & (mask << 1) == 0` the position is a **pending** candidate. It becomes
   a cut at `i` only if at least one more byte of input follows. If the input
   ends here, it is not a cut. This is exactly (c): a pair is scanned only when
   both of its bytes exist.
4. If `i` is odd: `hash = hash.wrapping_add(table[byte])`. If
   `hash & mask == 0`, cut at `i`.
5. If no cut was found and the chunk has reached `max` bytes, cut at `max`.
6. After a cut at `i`, the byte at `i` is byte 0 of the next chunk and the hash
   restarts at 0. That byte falls in the unhashed `min` prefix of the next
   chunk, so nothing is hashed twice.
7. At the end of input, whatever is left is the final chunk, of any length from
   1 byte up.

The left-shifted table is not stored: `table[byte] << 1` is computed from the
one 256-entry table. An implementation is free to scan in pairs or unrolled
blocks over a slice, as `fastcdc` does, as long as the result is the same.

**Integer mask selection (f).** `f64::log2` is not in `core`, and the crate
uses no floating point. `round(log2(avg))` is computed as

```text
k    = floor(log2(avg))                      // 31 - leading_zeros
bits = k + (avg * avg >= 2^(2k + 1) ? 1 : 0) // u64 arithmetic
```

`log2(avg) >= k + 0.5` exactly when `avg >= 2^k * sqrt(2)`, that is
`avg^2 >= 2^(2k+1)`. The two sides are never equal for an integer `avg`, so
there is no tie to break. `avg <= 2^22`, so `avg^2 <= 2^44` fits in `u64`.

This was checked against `fastcdc::v2020::select_masks` for **every** `avg`
from 256 to 4_194_304 at all four levels (16_776_196 comparisons, all equal).
The bucket boundaries, the first `avg` of each bucket after the first, are:
363, 725, 1449, 2897, 5793, 11586, 23171, 46341, 92682, 185364, 370728,
741456, 1482911, 2965821. With `avg` in bounds, `bits` is 8 to 22 and the two
table indexes stay within 5 to 25.

Note that `f64::log2` is not guaranteed bit-identical across platforms. The
integer rule above is the exact mathematical rounding, and it is what the
contract in section 6 pins.

## 3. Public API

Small, and final once released. Names below are the proposal; section 13 lists
the ones still open.

### 3.1 `ChunkConfig` and `Normalization`

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkConfig { /* private: min, avg, max, level */ }

impl ChunkConfig {
    pub const fn new(min: u32, avg: u32, max: u32) -> Result<Self, ChunkConfigError>;

    // Presets: min = avg / 4, max = avg * 4, level 1.
    pub const fn avg_4k() -> Self;   // 1 KiB / 4 KiB / 16 KiB
    pub const fn avg_16k() -> Self;  // 4 KiB / 16 KiB / 64 KiB
    pub const fn avg_64k() -> Self;  // 16 KiB / 64 KiB / 256 KiB

    pub const fn with_level(self, level: Normalization) -> Self;

    pub const fn min(&self) -> u32;
    pub const fn avg(&self) -> u32;
    pub const fn max(&self) -> u32;
    pub const fn level(&self) -> Normalization;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Normalization { Level0, #[default] Level1, Level2, Level3 }
```

Fields are private and every constructor validates, so an invalid configuration
cannot exist. All of these can be `const fn` at MSRV 1.85. Sizes are `u32`
because the largest legal value is 16 MiB. `Normalization` is a closed set: the
mask table has no room for a level 4 at the bounds in section 4.

There is no way to change a size after construction; build a new config. There
is no `Default` for `ChunkConfig` in this proposal (see section 13).

### 3.2 `GearTable`

```rust
#[derive(Clone)]
pub struct GearTable { /* private: [u64; 256] */ }

impl GearTable {
    pub const DEFAULT: GearTable;
    pub const fn with_seed(seed: u64) -> Self;
    pub const fn from_array(table: [u64; 256]) -> Self;
}
```

- `DEFAULT` is the `fastcdc` `GEAR` table (L120-185). `with_seed(0)` equals it.
- `with_seed(seed)` XORs every entry with `seed`. Because the left-shifted
  table is derived (`entry << 1`), this gives `(GEAR[i] ^ seed) << 1`, which
  equals `fastcdc`'s `GEAR_LS[i] ^ (seed << 1)` (checked for several seeds,
  including ones with bit 63 set).
- `from_array` takes a complete custom table. The left-shifted table is derived
  inside. There is no validation of table quality: the size bounds and all the
  properties in section 10 hold for any table, including a degenerate one, but
  a poor table gives poor deduplication. The crate does **not** derive tables
  from cryptographic keys; a caller who wants that brings their own KDF.
- `Debug` prints `GearTable(default)` for the default table and
  `GearTable(custom)` for anything else. It never prints entries.
- `GearTable` is `Clone` but not `Copy`, and has no `PartialEq`, so a secret
  table is not copied or compared by accident.
- Erasing the table from memory on drop is **not** promised. `reliakit-secret`
  states that it "does not claim memory zeroization", and without `unsafe`
  there is no volatile write, so a wipe could be optimized away. See section 13.

### 3.3 One-shot

```rust
pub fn chunks<'a>(data: &'a [u8], config: &ChunkConfig, table: &'a GearTable) -> Chunks<'a>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chunk { /* private */ }
impl Chunk {
    pub const fn offset(&self) -> u64;
    pub const fn len(&self) -> usize;
    pub const fn range(&self) -> core::ops::Range<usize>; // offset..offset + len
}

impl Iterator for Chunks<'_> { type Item = Chunk; }
impl core::iter::FusedIterator for Chunks<'_> {}
```

No allocation. `size_hint` is `(1 if any bytes remain, ceil(remaining / min))`,
as in `fastcdc` (L729-733).

**The per-chunk gear hash is not exposed.** `fastcdc` returns it (`Chunk::hash`,
L539). This crate does not, for three reasons:

1. With a secret table the value is a direct function of the table and the
   bytes before the cut. Publishing it next to the data helps recover table
   bits.
2. It is not stable in `fastcdc` itself: the value for odd-length tails changed
   after `5.0.0` (L401-403), and it is 0 for any chunk at or below `min`.
3. It is not a content hash and is easy to mistake for one.

It can be added later without breaking anything; it cannot be removed.

### 3.4 Streaming push

```rust
pub struct Chunker<'t> { /* private */ }

impl<'t> Chunker<'t> {
    pub fn new(config: &ChunkConfig, table: &'t GearTable) -> Self;
    #[must_use]
    pub fn push(&mut self, input: &[u8]) -> Push;
    #[must_use]
    pub fn finish(self) -> Option<u64>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Push { /* private */ }
impl Push {
    pub const fn consumed(&self) -> usize;
    pub const fn cut(&self) -> Option<u64>;
}
```

State is four values and a table reference: the hash (`u64`), the number of
bytes in the current chunk (`u32`), the absolute offset where the current chunk
starts (`u64`), and the pending marker (`bool`). Parity and phase (below `min`,
strict mask, loose mask) are read off the byte count, so they are not stored
separately. No allocation, no buffering of input.

`push` reads `input` until it finds one cut or runs out of bytes, and reports:

- `consumed()`: how many bytes of `input` were read. At least 1 when `input` is
  not empty. Bytes after that were not looked at; pass them to the next call.
- `cut()`: `Some(offset)` when a chunk ended, where `offset` is the **absolute
  offset in the whole stream** of the end of that chunk, which is also the
  start of the next.

The cut is an absolute offset, not an index into `input`, because of (b) and
(c): a pending candidate at the last byte of one buffer is confirmed by the
first byte of the next, so the cut then lies **one byte before the start of the
buffer being pushed**. In the research run over 18_000 streams the cut was never
more than 1 byte before the current buffer, and never more than 2 bytes behind
the consumed position. Those two numbers are part of the contract.

`finish` returns `Some(total)` when bytes remain after the last cut (the final
chunk, which may be shorter than `min`), and `None` when the stream was empty or
ended exactly on a cut. A pending candidate at the very last byte is dropped,
per step 3 in section 2.2.

Usage. A caller that only needs boundaries tracks one number:

```rust
let mut chunker = Chunker::new(&config, &GearTable::DEFAULT);
let mut start = 0u64;
for buffer in buffers {
    let mut rest: &[u8] = buffer;
    while !rest.is_empty() {
        let step = chunker.push(rest);
        rest = &rest[step.consumed()..];
        if let Some(end) = step.cut() {
            emit(start..end);
            start = end;
        }
    }
}
if let Some(end) = chunker.finish() {
    emit(start..end);
}
```

A caller that needs the bytes keeps the unfinished chunk in a carry buffer of
at most `max` bytes. Append each consumed slice to the carry, and on a cut
split the carry at `(end - start) as usize`: the front is the finished chunk,
and whatever is after the split (0, 1 or 2 bytes) stays as the head of the next
chunk. That one rule covers every case, including the cut that falls one byte
before the current buffer:

```rust
let step = chunker.push(rest);
carry.extend_from_slice(&rest[..step.consumed()]);
rest = &rest[step.consumed()..];
if let Some(end) = step.cut() {
    let len = (end - start) as usize;   // always <= carry.len()
    store(&carry[..len]);
    carry.drain(..len);                 // leaves the 0..=2 trailing bytes
    start = end;
}
```

The README will carry this loop as a tested example.

### 3.5 `std::io::Read` adapter

Behind the `std` feature:

```rust
pub struct ReadChunker<'t, R> { /* private */ }

impl<'t, R: std::io::Read> ReadChunker<'t, R> {
    pub fn new(reader: R, config: &ChunkConfig, table: &'t GearTable) -> Self;
    pub fn next_chunk(&mut self) -> std::io::Result<Option<ChunkData<'_>>>;
    pub fn into_inner(self) -> R;
}

pub struct ChunkData<'a> { /* offset: u64, data: &'a [u8] */ }
```

One buffer of exactly `max` bytes is allocated at construction and never grown.
`next_chunk` lends a slice of it, so there is no allocation per chunk; that is
why this is a method and not an `Iterator`. `max` bytes are enough: a confirmed
pending cut at `i` needs byte `i + 1`, and `i + 1 <= max - 1`. `fastcdc`
allocates the same `max` buffer (L882) plus a `Vec` per chunk. `Interrupted`
reads are retried; every other error is returned as is.

### 3.6 Edge cases

| Input | Result |
|---|---|
| empty | 0 chunks; `finish` returns `None` |
| length `<= min` | 1 chunk |
| last chunk | may be shorter than `min` |
| `push(&[])` | `consumed() == 0`, `cut() == None`, state unchanged |
| `push` of 1 byte | valid; `consumed() == 1`; may report a cut |
| stream of exactly `max` bytes with no hit | 1 chunk of `max`; `finish` returns `None` |

## 4. Bounds and errors

The bounds from (h) are enforced through `Result` in every build profile.
`ChunkConfig::new` rejects, in this order:

1. `min` outside `64..=1_048_576`,
2. `avg` outside `256..=4_194_304`,
3. `max` outside `1024..=16_777_216`,
4. an odd `min`, `avg` or `max`,
5. `min > avg`,
6. `avg > max`.

Zero is rejected by the range checks. `min == avg` and `avg == max` are allowed,
as in `fastcdc`; they make one of the two mask regions empty.

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChunkConfigError {
    MinOutOfRange,
    AvgOutOfRange,
    MaxOutOfRange,
    MinOdd,
    AvgOdd,
    MaxOdd,
    MinAboveAvg,
    AvgAboveMax,
}
```

Exact variants, no strings, `Display`, and `impl core::error::Error`. The
bounds are also exported as `pub const`s so callers can validate user input
before constructing.

Chunking itself cannot fail: `chunks`, `push` and `finish` return no `Result`.
Only `ReadChunker` can fail, with the reader's own `std::io::Error`.

## 5. Repository rules

- Zero third-party dependencies, including dev- and build-dependencies. No
  dependency on another `reliakit-*` crate is needed.
- `#![forbid(unsafe_code)]` through the workspace lint.
- `core` only for everything except `ReadChunker`. One feature, `std`, which
  enables `ReadChunker`. There is no `alloc` feature because nothing needs
  `alloc` without `std`.
- MSRV 1.85. No floating point.
- Every public item has a doc comment and a doctest.
- Starts at `0.1.0`, wired into the umbrella crate, CI, coverage, publish
  workflows and READMEs per the "Adding a new crate" checklist.

Where this RFC departs from the task brief because the repository convention
differs:

| Topic | Brief | Repository | This RFC |
|---|---|---|---|
| Default features | `core` only by default | every crate with a `std` feature has `default = ["std"]` | `default = ["std"]`; `no_std` with `default-features = false` |
| Fuzzing | a fuzz target | no `fuzz/` directory; `reliakit-json` uses a dependency-free in-test fuzzer with a hand-written PRNG, and its RFC rules out coverage-guided fuzzing as third-party | in-test deterministic fuzzer, same pattern |
| Embedded target | `thumbv7em-none-eabihf` | CI checks `thumbv7em-none-eabi`, `riscv32imac-unknown-none-elf`, `aarch64-unknown-none`, `wasm32-unknown-unknown` | the CI list |
| Error trait | `core::error::Error` | existing crates implement `std::error::Error` behind `std` | `core::error::Error`, unconditionally (allowed at MSRV 1.85; see section 13) |

## 6. Stability contract

For a given `ChunkConfig` (sizes and level), `GearTable` and input, the cut
points are **permanent** once the crate is released. Changing any of them,
including the default table, the mask table, the mask selection rule or a
preset's sizes, is a breaking change and needs a major version.

Cut points are identical to `fastcdc` `v2020` at `5.0.0` and at commit
`b025a70` for every configuration this crate accepts. If `fastcdc` changes its
cut points later, this crate does not follow.

The contract covers cut points only. It does not cover speed, the size of
`Chunker`, or the `Debug` output.

## 7. Security notes

A chunker is not a cryptographic primitive.

- **Default table.** Chunk boundaries are a public function of the content.
  Someone who sees chunk sizes can test whether a known file is present.
- **Seed.** `with_seed` changes the boundaries, but it is one `u64` XORed into a
  public table, only its low 48 bits have any effect, and an observer of chunk
  sizes for known content can work towards it. It raises the cost; it is not a
  secret-key guarantee.
- **Custom table.** A full random table is stronger than a seed, but the same
  caveat applies: boundaries leak information about the table over time. The
  crate makes no claim about how much.
- **Hostile input.** An attacker who controls the data can force every chunk to
  be `min` bytes or `max` bytes. They cannot go outside those bounds, cause a
  panic, or cause unbounded work: each byte is handled once, in constant time.
- **Memory.** No promise that table contents are erased on drop (section 3.2).

## 8. Comparison with `fastcdc`

The same:

- cut points (FastCDC 2020, levels 0 to 3, seed),
- zero dependencies by default,
- no `unsafe`,
- a `Read` adapter.

Different in this crate:

- `no_std`: `fastcdc` uses `std` (`Cow`, `Vec`, `std::io`),
- a push-based streaming chunker with no allocation and no internal buffer,
- configuration validated through `Result` in all builds, including ordering,
  where `fastcdc` uses `debug_assert!` and does not check ordering,
- a complete custom gear table,
- a written cut-point stability contract.

Not offered here that `fastcdc` has: async adapters (tokio, futures), the 2016
and ronomon variants, the per-chunk gear hash, and a maintained performance
record. No claim is made that this crate is faster.

## 9. Non-goals

Content hashing, compression, encryption, async adapters, the FastCDC 2016 and
ronomon variants, parallel chunking, chunk storage or indexing, and deriving
gear tables from keys.

## 10. Test plan

These are the acceptance criteria for the implementation.

**Exact vectors from `fastcdc` v2020.** Generated by a script outside the
workspace and hardcoded, with the `fastcdc` version and commit recorded next to
them. They cover:

- all four levels,
- seed 0 and non-zero seeds, including one with bits above 47 set,
- configurations at the lower and upper bounds of `min`, `avg` and `max`,
- inputs: seeded pseudo-random, all zeros, all `0xFF`, empty, shorter than
  `min`, exactly `min`, exactly `max`, odd and even lengths.

**Mask selection.** The integer rule compared against a table generated from
`fastcdc` for every `avg` from 256 to 4_194_304, all levels.

**Properties**, with a hand-written deterministic PRNG and no crates:

- the chunks concatenate to the input,
- every chunk except the last is at least `min`,
- every chunk is at most `max`,
- streaming equals one-shot for arbitrary buffer splits, including one byte per
  `push` and empty pushes,
- the reported cut is never more than 1 byte before the pushed buffer and never
  more than 2 bytes behind the consumed position,
- an insert or delete in the middle changes only nearby chunks: chunks that end
  before the edit are unchanged, and the lists resynchronize after it.

**Custom tables.** All properties hold for random tables and for degenerate
ones (all zero, all equal, all ones).

**In-test fuzzing.** Arbitrary bytes, configs and splits: never panics, all
properties hold.

**Builds.** `--no-default-features` and `--features std`; the four CI `no_std`
targets; tests on a 32-bit target (section 13).

**Coverage and mutants.** The repository's 90% target and `cargo mutants` with
no surviving mutant other than timeouts.

## 11. README plan

In the order the repository's README rules require, with the extra sections
this crate needs:

1. What it is and why, in three sentences.
2. Install line.
3. When to use it and when not to.
4. Quick start, three examples that compile as doctests: one-shot, streaming
   (the loop from section 3.4), custom table.
5. Choosing `min`/`avg`/`max` by use case.
6. Compatibility with `fastcdc` and how to migrate (same sizes, level and seed
   give the same cut points; what to change in calling code).
7. Security notes from section 7.
8. Stability contract from section 6.
9. Feature flags, `no_std` status, MSRV, license, and the attribution below.

Performance numbers appear only if they were measured as described in section
12.

**Attribution.** The default gear table and the mask table are copied from
`fastcdc` (MIT). The crate ships the `fastcdc` copyright and permission notice
and says where each table comes from: `fastcdc` documents `GEAR` as the high 8
bytes of the MD5 digest of each value 0 to 255 (L112-117), and `MASKS` as taken
from the destor C reference implementation and restic-FastCDC (L76-78).

## 12. Performance

No performance claim is made in this RFC, and none goes in the README before
it is measured.

Method, to be run outside the workspace so `fastcdc` never becomes a
dependency: a standalone benchmark project that depends on both crates, runs
each over the same inputs (random, all zeros, a real mixed corpus) at several
`avg` sizes and all levels, reports MB/s with the toolchain, target CPU and
flags, and first asserts that both produce the same cut points.

## 13. Open questions

1. **Version of `fastcdc` to pin vectors to.** Recommendation: generate from the
   released `5.0.0` and cross-check against `b025a70`; record both.
2. **Where the vector generator lives.** It depends on `fastcdc`, so it cannot
   be a workspace member, and a `Cargo.toml` naming a third-party crate anywhere
   in the repository may trip the zero-dependency check. Recommendation: keep
   it out of the repository, and record its source, the `fastcdc` version and
   the commit in a comment above the vectors.
3. **Default features.** Recommendation: `default = ["std"]`, matching every
   other crate, although the brief asked for `core` only by default.
4. **`core::error::Error` or `std::error::Error` behind `std`.**
   Recommendation: `core::error::Error`, so `no_std` users get it too. This
   differs from the existing crates, which predate the choice.
5. **Erasing custom tables on drop.** `reliakit-secret` does not claim
   zeroization, and a wipe without `unsafe` cannot be guaranteed.
   Recommendation: promise nothing in `0.1.0`, document it, and revisit if
   `reliakit-secret` gains a best-effort wipe.
6. **Preset names and sizes.** Recommendation: `avg_4k`, `avg_16k`, `avg_64k`
   with `min = avg / 4` and `max = avg * 4`. They become permanent under the
   stability contract, so fewer is better.
7. **`Default` for `ChunkConfig`.** Recommendation: none. A default that can
   never change is a trap, and naming the size is one call.
8. **Type of a chunk length.** Recommendation: `usize` for the one-shot `Chunk`
   (it indexes a slice) and `u64` for stream offsets.
9. **Validating custom tables.** Recommendation: no validation. Quality cannot
   be defined simply, and the safety properties hold for any table.
10. **Exposing the gear hash.** Recommendation: do not, for the reasons in
    section 3.3. Additive later if someone needs it.
11. **`finish(self)` or `finish(&mut self)` with a reset.** Recommendation:
    `finish(self)`; a new `Chunker` is four words and a reference.
12. **Tests on a 32-bit target.** CI only checks the `no_std` targets, it does
    not run tests on them. Recommendation: add a test run for
    `i686-unknown-linux-gnu`, since offsets are `u64` and lengths `usize`.
13. **Attribution file.** Recommendation: a "Third-party notices" section in the
    crate README plus the notice in the source file that holds the tables,
    unless a separate `NOTICE` file is preferred.
14. **Crate name.** `reliakit-chunk` is free on crates.io (no result for an
    exact search on 2026-12-13).

## Verification done for this RFC

A research program outside the workspace, depending on the `fastcdc` clone by
path, was run in release mode against both `5.0.0` and `b025a70`, with the same
output for each:

- integer `round(log2(avg))` equals `select_masks` for 16_776_196
  `(avg, level)` pairs;
- `GEAR_LS[i] == GEAR[i] << 1`; seeded tables match the derivation in 3.2;
- a byte-at-a-time model of section 2.2 produced the same cut points as the
  `FastCDC` iterator in 18_000 streaming runs (106_173 cut points) across six
  configurations, four levels, zero and random seeds, four kinds of data, and
  three ways of splitting the input including one byte per push;
- the cut was at most 1 byte before the pushed buffer and at most 2 bytes behind
  the consumed position;
- an odd-length input gains a cut at its last byte only once another byte
  follows (3 of 4000 random odd-length inputs);
- seed bits 48 to 63 do not affect cut points (400 of 400 runs);
- `avg > max` panics in a `fastcdc` release build, and `min = 2` is accepted.
