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

Content-defined chunking for Rust, with FastCDC 2020 and a keyed mode.

`reliakit-chunk` splits a byte stream into chunks whose boundaries depend on the
content, so an insert or a delete changes only the chunks around it.
Deduplication, backup and sync tools use this to store or send each distinct
chunk once. The cut points are the same as those of the `fastcdc` crate's `v2020`
module and are fixed for good, and the crate runs anywhere: `no_std`, no
allocation in the core, no dependencies, no unsafe code.

If chunk sizes are visible to someone you do not trust, such as a storage
server, a cloud bucket or a network observer, use the
[keyed mode](#keyed-mode). `GearTable::with_seed` is not a security feature.

## Installation

```toml
[dependencies]
reliakit-chunk = "0.2"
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
- chunk boundaries must stay secret from a capable attacker and you cannot
  bring a block cipher (the [keyed mode](#keyed-mode) needs one),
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

## Keyed mode

Use the keyed mode if chunk sizes are visible to someone you do not trust.
With the FastCDC mode, even with `GearTable::with_seed`, an observer who sees
chunk sizes can test whether known data is stored (see Alexeev, Percival, Zhang,
"Chunking Attacks on File Backup Services using Content-Defined Chunking", IACR
ePrint 2025/532, and Truong, Merz, Scarlata, Günther, Paterson, "Breaking and
Fixing Content-Defined Chunking", IACR ePrint 2025/558).

The keyed mode implements Chk-PHTE from section 4.2 of ePrint 2025/558: a
rolling polynomial hash over the last 64 bytes, modulo `p = 2^64 - 2^32 + 1`,
whose value is encrypted with a block cipher, and a cut where the low `bits`
bits of the ciphertext are zero. You bring the cipher, AES-128 from an audited
crate, through the `ChunkPrf` trait. This crate contains no cipher code. Its
per-byte hash values and cut decisions equal those of the authors' reference
code ([secure-kcdc](https://github.com/AppliedCrypto-ETHZ/secure-kcdc), commit
`f3d9c50`), checked against vectors from that code with a stand-in cipher in
this crate's tests and with real AES-128 in the example below.

<!-- examples/chunk-keyed-aes/src/main.rs -->
```rs
//! Keyed chunking with AES-128 from the `aes` crate and keys from HKDF-SHA256.

use aes::Aes128;
use aes::cipher::{BlockEncrypt, KeyInit};
use hkdf::Hkdf;
use reliakit_chunk::{ChunkKey, ChunkPrf, KeyedConfig, keyed_chunks};
use sha2::Sha256;

/// AES-128 encryption of one block, the pseudorandom function of the chunker.
pub struct Aes128Prf(pub Aes128);

impl ChunkPrf for Aes128Prf {
    fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
        let mut block = aes::Block::from(*block);
        self.0.encrypt_block(&mut block);
        block.into()
    }

    // The chunker passes up to 16 blocks; AES hardware encrypts them in parallel.
    fn eval_blocks(&self, blocks: &mut [[u8; 16]]) {
        let mut batch = [aes::Block::default(); 16];
        for part in blocks.chunks_mut(16) {
            let batch = &mut batch[..part.len()];
            for (to, from) in batch.iter_mut().zip(part.iter()) {
                *to = aes::Block::from(*from);
            }
            self.0.encrypt_blocks(batch);
            for (to, from) in part.iter_mut().zip(batch.iter()) {
                *to = (*from).into();
            }
        }
    }
}

/// Derives a chunk key from a secret of at least 32 random bytes: an AES-128
/// key and a polynomial key, from HKDF-SHA256 under two labels.
pub fn chunk_key(secret: &[u8], config: &KeyedConfig) -> ChunkKey<Aes128Prf> {
    let hkdf = Hkdf::<Sha256>::new(None, secret);
    let mut counter = 0u32;
    loop {
        let mut aes_key = [0u8; 16];
        let mut poly_key = [0u8; 16];
        let count = counter.to_be_bytes();
        hkdf.expand_multi_info(&[b"reliakit-chunk aes", &count], &mut aes_key)
            .expect("16 bytes is a valid HKDF-SHA256 output length");
        hkdf.expand_multi_info(&[b"reliakit-chunk poly", &count], &mut poly_key)
            .expect("16 bytes is a valid HKDF-SHA256 output length");
        let prf = Aes128Prf(Aes128::new(&aes_key.into()));
        if let Ok(key) = ChunkKey::new(config, poly_key, prf) {
            return key;
        }
        // About one key in 2^bits is rejected: derive the next one.
        counter += 1;
    }
}

pub fn main() {
    // Use your own secret from a key store. One key per bounded data set:
    // see "How much data per key" in the README.
    let secret = [0x42u8; 32];
    let config = KeyedConfig::new(16 * 1024, 256 * 1024, 14).expect("valid sizes");
    let key = chunk_key(&secret, &config);

    let data: Vec<u8> = (0..1_000_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 11) as u8)
        .collect();
    let mut count = 0;
    for chunk in keyed_chunks(&data, &key) {
        assert!(chunk.len() <= 256 * 1024);
        count += 1;
    }
    println!("{} bytes in {count} chunks", data.len());
}
```

This file is
[`examples/chunk-keyed-aes/src/main.rs`](https://github.com/satyakwok/reliakit/tree/main/examples/chunk-keyed-aes).
CI builds, runs and tests it on every change, and checks that this README
shows it exactly.

`KeyedConfig::new(min, max, bits)` takes `min` in 64 B to 1 MiB, `max` in
1 KiB to 16 MiB and `bits` in 8 to 22. The mean chunk length is about
`min + 2^bits`. There is no normalization: the proof covers one cut probability
at every position. `KeyedChunker` (push, no allocation) and `KeyedReadChunker`
(`std::io::Read`) give the same chunks as `keyed_chunks`.

### What the paper proves, and what it does not

Theorem 4.5 of ePrint 2025/558 shows that, if the block cipher is a secure PRF
and the two keys are secret, uniform and independent, the cut decisions are
indistinguishable from random coins that are 1 with probability `2^-bits`,
one coin per distinct 64-byte window, up to the bound below. By Theorem 4.3,
chunk lengths other than the last are then indistinguishable from `min` plus a
geometric number of bytes, capped at `max`. A window that repeats, as in a
long run of one byte value or a file stored twice, repeats its decision, so the
guarantee is like that of deterministic encryption (section 5 of the paper).
Nothing more is claimed here, and this crate makes no claim about any other
product.

It does not hide:

- the total length, the number of chunks, or the length of the last chunk;
- which chunks are equal. Deduplication shows that by design;
- the content of chunks. Encrypt them yourself;
- anything once the key is known. Keep the secret in a key store.

Two places differ from the paper:

- `ChunkKey::new` rejects a key whose cipher output for the empty window is a
  cut (about one key in `2^bits`), since with it every chunk would be exactly
  `min` bytes. Derive another key, as the example does. This adds about
  `2^-(bits + 1)` to the bound and multiplies it by about `1 / (1 - 2^-bits)`
  (see the [RFC](https://github.com/satyakwok/reliakit/blob/main/docs/rfcs/reliakit-chunk-keyed.md)).
  It also rejects a polynomial key that is 0 mod `p`.
- The block layout is fixed: the hash value as 8 bytes little-endian, then 8
  zero bytes. The reference code uses the machine's byte order there.

The field arithmetic, the rolling update and the block encoding have no
branches, table lookups or early exits that depend on the key or the data, and
CI checks the compiled code branch-free on x86_64 and aarch64. The chunk loop
itself stops at cuts, which reveals chunk lengths, the thing the cut decisions
produce anyway. Whether the cipher runs in constant time is up to the cipher
crate you choose.

`ChunkKey` has no `Display` and no `PartialEq`, and its `Debug` shows only the
sizes. The crate does not promise to erase key material from memory when a
key is dropped.

### How much data per key

The bound of Theorem 4.5 has a term `q^2 (w - 1) / (2 p 2^bits)`, where `q` is
the number of different 64-byte windows chunked under one key, about one per
byte. This term grows with the data. This is a limit of the proof, not a
known attack: past these amounts the paper's theorem says nothing, which is not
the same as being broken.

| `bits` | term `2^-20` at | term `2^-10` at | term 1 at |
|---:|---:|---:|---:|
| 12 | 46 MiB | 1.4 GiB | 46 GiB |
| 14 | 91 MiB | 2.9 GiB | 91 GiB |
| 16 | 182 MiB | 5.7 GiB | 182 GiB |
| 20 | 730 MiB | 23 GiB | 730 GiB |

Use one key per bounded data set, for example per repository or per user,
and pick the limit from this table.

### Speed

The keyed mode is much slower than the FastCDC mode. On one shared AMD EPYC
virtual machine with AES-NI, it chunked about 85 MB/s with AES-128 in batches
of 16 blocks and 65 MB/s one block per call, against about 1,700 MB/s for the
FastCDC mode: about 20 times slower. Most of that is the polynomial hash, which
alone runs at about 100 MB/s. The full table and how to run it are in
[`bench/chunk-keyed`](https://github.com/satyakwok/reliakit/tree/main/bench/chunk-keyed).

## Security

A chunker is not a cryptographic primitive.

- With the default table, chunk boundaries are a public function of the content.
  Someone who sees chunk sizes can test whether a known file is present.
- `GearTable::with_seed` XORs one `u64` into a public table, as `fastcdc`
  does, and only its low 48 bits have any effect. It is not a security feature.
  Use the [keyed mode](#keyed-mode) when chunk sizes must not reveal the
  content.
- `GearTable::from_array` with a random table is stronger, but boundaries still
  leak information about the table over time. The crate makes no claim about
  how much, and it does not derive tables from keys.
- Hostile input can force every chunk to be `min` bytes or `max` bytes. It
  cannot go outside those bounds, cause a panic, or cause unbounded work.
- `Debug` never prints a table. The crate does not promise to erase a table from
  memory when it is dropped.

## Stability

For a given `ChunkConfig` (sizes and level), `GearTable` and input, the cut
points are permanent. So are the keyed cut points for a given `KeyedConfig`,
key and input. Changing them, including the default table, the mask
table, the mask selection rule or the sizes of a preset, needs a new major
version. The contract covers cut points only, not speed, type sizes or `Debug`
output.

## Feature Flags

| Feature | Default | Effect |
|---|---|---|
| `std` | yes | Adds `ReadChunker`, `KeyedReadChunker`, `ChunkData`, and `ChunkPrf` for `Box`, `Rc` and `Arc`. |

## `no_std`

`no_std` with `default-features = false`. Everything except `ReadChunker` and
`KeyedReadChunker` needs only `core`: no allocation, no floating point. The
error types implement `core::error::Error` in every configuration.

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
