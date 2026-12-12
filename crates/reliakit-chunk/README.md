<p align="center">
  <img src="https://raw.githubusercontent.com/satyakwok/reliakit/main/assets/reliakit-logo.png" alt="Reliakit" width="400">
</p>

# reliakit-chunk

[![Crates.io](https://img.shields.io/crates/v/reliakit-chunk.svg)](https://crates.io/crates/reliakit-chunk)
[![Crates.io Downloads](https://img.shields.io/crates/d/reliakit-chunk.svg)](https://crates.io/crates/reliakit-chunk)
[![Docs.rs](https://docs.rs/reliakit-chunk/badge.svg)](https://docs.rs/reliakit-chunk)
[![CI](https://github.com/satyakwok/reliakit/actions/workflows/ci.yml/badge.svg)](https://github.com/satyakwok/reliakit/actions/workflows/ci.yml)
[![codecov](https://codecov.io/gh/satyakwok/reliakit/branch/main/graph/badge.svg?flag=reliakit-chunk)](https://codecov.io/gh/satyakwok/reliakit/tree/main/crates/reliakit-chunk)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/satyakwok/reliakit/blob/main/LICENSE)
[![zero dependencies](https://img.shields.io/badge/dependencies-0-success)](https://github.com/satyakwok/reliakit#footprint)

Content-defined chunking for Rust, with FastCDC 2020.

`reliakit-chunk` splits a byte stream into chunks whose boundaries depend on the
content, so an insert or a delete changes only the chunks around it.
Deduplication, backup and sync tools use this to store or send each distinct
chunk once. The cut points are the same as those of the `fastcdc` crate's `v2020`
module and are fixed for good, and the crate runs anywhere: `no_std`, no
allocation in the core, no dependencies, no unsafe code.

## Installation

```toml
[dependencies]
reliakit-chunk = "0.1"
```

## When to use it

Use it when you need the same data to give the same chunks every time, on every
platform and in every later version: a backup store, a sync protocol, a
content-addressed cache.

Do not use it when:

- fixed-size blocks are enough, because the data never has inserts or deletes or
  the consumer needs equal blocks it can seek to,
- you must match a tool that uses another algorithm (Rabin, Buzhash, FastCDC
  2016, ronomon),
- chunk boundaries must stay secret from a capable attacker (see
  [Security](#security)),
- you want content hashing, compression or encryption from the same crate. This
  one only finds boundaries.

## Quick start

Chunk a buffer you already hold:

```rust
use reliakit_chunk::{chunks, ChunkConfig, GearTable};

let data: Vec<u8> = (0..200_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();

for chunk in chunks(&data, &ChunkConfig::avg_16k(), &GearTable::DEFAULT) {
    let bytes = &data[chunk.range()];
    assert_eq!(bytes.len(), chunk.len());
}
```

Chunk a stream, one buffer at a time, with no allocation in the chunker. `push`
reports each cut as an offset in the whole stream. Keep the unfinished chunk in
a carry buffer and split it at the chunk length on every cut: the 0, 1 or 2
bytes left after the split are the head of the next chunk.

```rust
use reliakit_chunk::{ChunkConfig, Chunker, GearTable};

let data: Vec<u8> = (0..100_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
let mut chunker = Chunker::new(&ChunkConfig::avg_4k(), &GearTable::DEFAULT);

let mut stored: Vec<Vec<u8>> = Vec::new();
let mut carry: Vec<u8> = Vec::new();
let mut start = 0u64;
for buffer in data.chunks(700) {
    let mut rest = buffer;
    while !rest.is_empty() {
        let step = chunker.push(rest);
        carry.extend_from_slice(&rest[..step.consumed()]);
        rest = &rest[step.consumed()..];
        if let Some(end) = step.cut() {
            let len = (end - start) as usize;
            stored.push(carry[..len].to_vec());
            carry.drain(..len);
            start = end;
        }
    }
}
if chunker.finish().is_some() {
    stored.push(carry);
}

assert_eq!(stored.concat(), data);
```

Use your own gear table, owned by the chunker so both can live in one struct:

```rust
use reliakit_chunk::{ChunkConfig, Chunker, GearTable};

// Fill the table from a good random source. This is only a stand-in.
let mut values = [0u64; 256];
let mut state = 0x9E37_79B9_7F4A_7C15u64;
for value in values.iter_mut() {
    state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    *value = state;
}

struct Session {
    chunker: Chunker<GearTable>,
}

let mut session = Session {
    chunker: Chunker::new(&ChunkConfig::avg_16k(), GearTable::from_array(values)),
};
let step = session.chunker.push(b"hello");
assert_eq!((step.consumed(), step.cut()), (5, None));
assert_eq!(session.chunker.finish(), Some(5));
```

With the `std` feature, `ReadChunker` wraps any `std::io::Read`, allocates one
buffer of `max` bytes, and lends each chunk from it.

## Choosing min, avg and max

`ChunkConfig::new(min, avg, max)` takes sizes in bytes. Every chunk except the
last is at least `min`, every chunk is at most `max`, and `avg` is what the
chunker aims for on ordinary data. All three must be even, with
`min <= avg <= max`, `min` in 64 B to 1 MiB, `avg` in 256 B to 4 MiB and `max` in
1 KiB to 16 MiB. Anything else is an `Err`, in every build.

A smaller average finds more duplicate data and costs more chunks to index. A
larger one does the opposite. As a starting point:

| Use | Start with |
|---|---|
| Syncing documents, source trees, small files | `ChunkConfig::avg_4k()` (1 KiB / 4 KiB / 16 KiB) |
| General backup and deduplication | `ChunkConfig::avg_16k()` (4 KiB / 16 KiB / 64 KiB) |
| Large files, disk images, media | `ChunkConfig::avg_64k()` (16 KiB / 64 KiB / 256 KiB), or larger through `new` |
| Memory-constrained targets | any, with `Chunker`: it buffers nothing, so `max` costs no RAM |

The presets use `min = avg / 4` and `max = avg * 4`. A `max` close to `avg`
forces many cuts at `max`, and forced cuts do not move with the content, so keep
`max` well above `avg`.

`with_level` sets the normalization level, 0 to 3, default 1. Higher levels
narrow the spread of chunk sizes. In this crate's tests they also took longer to
fall back in step after an edit, so stay at level 1 unless you have measured a
reason to change.

Sizes, level and table decide the cut points together. Changing any of them
changes the chunks, so pick once per data set.

## Compatibility with `fastcdc`

For the same sizes, level and seed, the cut points equal those of
`fastcdc::v2020` (checked against fastcdc 5.0.0 with 295 test vectors and an
exhaustive test of mask selection). Chunks made with one can be matched against
chunks made with the other.

| `fastcdc` | `reliakit-chunk` |
|---|---|
| `FastCDC::new(&data, min, avg, max)` | `chunks(&data, &ChunkConfig::new(min, avg, max)?, &GearTable::DEFAULT)` |
| `FastCDC::with_level(.., level)` | `ChunkConfig::new(..)?.with_level(level)` |
| `FastCDC::with_level_and_seed(.., seed)` | pass `GearTable::with_seed(seed)` as the table |
| `chunk.offset`, `chunk.length` | `chunk.offset()` (`u64`), `chunk.len()`, `chunk.range()` |
| `chunk.hash` | not available |
| `StreamCDC::new(reader, ..)`, owned `Vec` per chunk | `ReadChunker::new(reader, ..)`, `next_chunk()` lends a slice |
| sizes as `usize`, checked by `debug_assert!` | sizes as `u32`, checked by `Result` |

What to watch for when moving over:

- `fastcdc` checks sizes only in debug builds and never checks their order. A
  release build may be running with odd sizes, sizes out of range, or
  `min > avg`. This crate rejects those, so such data cannot be re-chunked to
  the same boundaries.
- The per-chunk gear hash is not exposed. It is not a content hash, and with a
  private table it would leak information about the table.
- The 2016 and ronomon variants and the async adapters are not provided.

## Security

A chunker is not a cryptographic primitive.

- With the default table, chunk boundaries are a public function of the content.
  Someone who sees chunk sizes can test whether a known file is present.
- `GearTable::with_seed` changes the boundaries, but it is one `u64` mixed into
  a public table, and only its low 48 bits have any effect. It raises the cost
  of that test. It is not a secret-key guarantee.
- `GearTable::from_array` with a random table is stronger, but boundaries still
  leak information about the table over time. The crate makes no claim about
  how much, and it does not derive tables from keys.
- Hostile input can force every chunk to be `min` bytes or `max` bytes. It
  cannot go outside those bounds, cause a panic, or cause unbounded work.
- `Debug` never prints a table. The crate does not promise to erase a table from
  memory when it is dropped.

## Stability

For a given `ChunkConfig` (sizes and level), `GearTable` and input, the cut
points are permanent. Changing them, including the default table, the mask
table, the mask selection rule or the sizes of a preset, needs a new major
version. The contract covers cut points only, not speed, type sizes or `Debug`
output.

## Feature Flags

| Feature | Default | Effect |
|---|---|---|
| `std` | yes | Adds `ReadChunker` and `ChunkData`. |

## `no_std`

`no_std` with `default-features = false`. Everything except `ReadChunker` needs
only `core`: no allocation, no floating point. `ChunkConfigError` implements
`core::error::Error` in every configuration.

## Safety

This crate is `#![forbid(unsafe_code)]`. Hash arithmetic wraps, and there is no
panic path for any input.

## Minimum Supported Rust Version

Rust `1.85` and newer. No nightly features are used.

## Third-party notices

The default gear table and the mask table are copied from the
[`fastcdc`](https://crates.io/crates/fastcdc) crate, version 5.0.0. `fastcdc`
describes the gear table as the high 8 bytes of the MD5 digest of each value
from 0 to 255, and the mask table as taken from the C reference implementation
of FastCDC (the destor repository) and from restic-FastCDC. `fastcdc` is
distributed under this license:

```text
The MIT License (MIT)

Copyright (c) 2019 Nathan Fiedler

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## License

Licensed under the MIT License. See [`LICENSE`](https://github.com/satyakwok/reliakit/blob/main/LICENSE).
