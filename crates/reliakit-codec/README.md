<p align="center">
  <img src="https://raw.githubusercontent.com/satyakwok/reliakit/main/assets/reliakit-logo.png" alt="Reliakit" width="400">
</p>

# reliakit-codec

[![Crates.io](https://img.shields.io/crates/v/reliakit-codec.svg)](https://crates.io/crates/reliakit-codec)
[![Crates.io Downloads](https://img.shields.io/crates/d/reliakit-codec.svg)](https://crates.io/crates/reliakit-codec)
[![Docs.rs](https://docs.rs/reliakit-codec/badge.svg)](https://docs.rs/reliakit-codec)
[![CI](https://github.com/satyakwok/reliakit/actions/workflows/ci.yml/badge.svg)](https://github.com/satyakwok/reliakit/actions/workflows/ci.yml)
[![codecov](https://codecov.io/gh/satyakwok/reliakit/branch/main/graph/badge.svg?flag=reliakit-codec)](https://codecov.io/gh/satyakwok/reliakit/tree/main/crates/reliakit-codec)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/satyakwok/reliakit/blob/main/LICENSE)
[![zero dependencies](https://img.shields.io/badge/dependencies-0-success)](https://github.com/satyakwok/reliakit#footprint)

Deterministic canonical binary encoding and decoding traits for Rust.

`reliakit-codec` is a small codec crate for reliability-oriented Rust code. It
defines one canonical binary representation for each supported type and keeps
encoding explicit through handwritten trait implementations.

The crate has no external dependencies by default, supports `no_std` with
`alloc`, and forbids unsafe code.

## Introduction

Binary codecs are often used at boundaries where ambiguity is expensive:
protocol messages, fixtures, cache keys, deterministic tests, and small storage
formats. This crate focuses on those use cases.

It does not try to infer schemas, derive implementations, or support every Rust
type. Instead, it provides simple traits, strict decode behavior, primitive
implementations, and helpers for exact slice decoding.

## What This Crate Does

This crate provides:

- `CanonicalEncode` for writing values in a deterministic binary format,
- `CanonicalDecode` for strict decoding,
- small sink/source traits that work without `std::io`,
- helpers such as `encode_to_vec` and `decode_from_slice_exact`,
- `DecodeLimits` and `decode_from_slice_with_limits` for untrusted input,
- canonical implementations for integers, `bool`, strings, vectors, slices,
  ordered maps and sets, options, results, fixed arrays, and small tuples,
- bulk encoding and decoding of byte buffers such as `Vec<u8>` and
  `Vec<[u8; 32]>`,
- optional integrations with `reliakit-primitives`.

## When To Use

Use this crate when you want a compact binary representation that is explicit
and deterministic:

- handwritten protocol messages,
- golden test fixtures,
- stable cache keys,
- small local persistence formats,
- library boundaries where canonical encoding matters.

## When Not To Use

Use a different tool when you need schema negotiation, multi-format
serialization, RPC abstractions, or broad ecosystem interoperability. (For
derive support, pair this crate with [`reliakit-derive`](https://crates.io/crates/reliakit-derive).)

`reliakit-codec` is intentionally small. It focuses on explicit canonical binary
encoding, strict decoding, and deterministic byte output.

`HashMap` and other unordered maps are not supported because their iteration
order is not canonical; use `BTreeMap` or `BTreeSet` instead. Floats are not supported because NaN payloads, signed
zero, and normalization rules need an explicit design before they can be
reliably canonical. `usize` and `isize` are not supported because their width is
platform-dependent.

## Installation

```toml
[dependencies]
reliakit-codec = "1.3"
```

With optional `reliakit-primitives` integrations:

```toml
[dependencies]
reliakit-codec = { version = "1.3", features = ["primitives"] }
```

For `no_std` with allocation:

```toml
[dependencies]
reliakit-codec = { version = "1.3", default-features = false, features = ["alloc"] }
```

## Core Concepts

### Canonical Encoding

Every supported type has one valid byte representation. Integers use fixed-width
little-endian encoding. Booleans use exactly `0x00` or `0x01`. Length-prefixed
types use a `u32` little-endian length.

### Explicit Decode

Decode is performed through `CanonicalDecode`. Structs and enums implement the
trait manually so field order, enum tags, and validation rules are visible in
normal Rust code.

### Strict Errors

Invalid bytes fail. Invalid UTF-8 fails. Unknown enum tags fail. Exact decoding
fails when trailing bytes remain.

`CodecErrorKind` provides stable categories for programmatic handling, while
`CodecError::message()` gives a concise explanation.

### Manual Trait Implementations

This crate ships no derive macro of its own; implementations are handwritten, so
field order and validation stay visible. If you prefer to generate the
mechanical cases, the optional [`reliakit-derive`](https://crates.io/crates/reliakit-derive)
crate provides `#[derive(CanonicalEncode, CanonicalDecode)]` for structs and
enums.

```rust
use reliakit_codec::{CanonicalDecode, CanonicalEncode, CodecError, DecodeSource, EncodeSink};

struct Point {
    x: u16,
    y: u16,
}

impl CanonicalEncode for Point {
    fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
        self.x.encode(writer)?;
        self.y.encode(writer)
    }
}

impl CanonicalDecode for Point {
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        Ok(Self {
            x: u16::decode(reader)?,
            y: u16::decode(reader)?,
        })
    }
}
```

## Binary Format Overview

| Type | Encoding |
|---|---|
| `u8`, `i8` | one byte |
| `u16`, `i16` | fixed-width little-endian |
| `u32`, `i32` | fixed-width little-endian |
| `u64`, `i64` | fixed-width little-endian |
| `u128`, `i128` | fixed-width little-endian |
| `bool` | `0x00` for false, `0x01` for true |
| `str`, `String` | `u32` little-endian byte length, then UTF-8 bytes |
| `Vec<T>`, `[T]` | `u32` little-endian item count, then each item |
| `BTreeMap<K, V>` | `u32` little-endian entry count, then each key and value, keys strictly increasing |
| `BTreeSet<T>` | `u32` little-endian item count, then each item, strictly increasing |
| `Option<T>` | `0x00` for `None`, `0x01` then value for `Some` |
| `Result<T, E>` | `0x00` then value for `Ok`, `0x01` then error for `Err` |
| `[T; N]` | items in order |
| tuples up to arity 4 | fields in order |

Any other `bool`, `Option`, or `Result` tag is invalid. Enum tags in user-defined
types should follow the same strict pattern.

Generic `[T; N]` decoding requires the `alloc` feature in this version because
the crate forbids unsafe code and Rust 1.85 does not provide a stable fallible
array initializer. In no-alloc builds, `[u8; N]` decoding is supported directly.

### Byte Buffers

`Vec<u8>`, `[u8]`, `[u8; N]`, and `Vec<[u8; N]>` are written with one
`write_all` and read with bulk `read_exact` calls instead of one call per byte.
The bytes are identical to the item-by-item encoding, so this changes speed
only. `[T]` encodes like `Vec<T>` and is encode-only.

The fast path comes from three provided trait methods:
`CanonicalEncode::encode_slice`, and with `alloc`, `CanonicalDecode::decode_vec`
and `CanonicalDecode::decode_array`. Their defaults handle one item at a time,
so handwritten and derived implementations need no change. A type whose items
are raw bytes can override them the way `u8` does.

A `Vec<u8>` is a collection: under `DecodeLimits` its length counts against
`max_len` and `max_total_items`, not `max_bytes`.

## Examples

Encode and decode a primitive:

```rust
use reliakit_codec::{decode_from_slice_exact, encode_to_vec};

let encoded = encode_to_vec(&8080u16)?;
assert_eq!(encoded, [0x90, 0x1f]);
assert_eq!(decode_from_slice_exact::<u16>(&encoded)?, 8080);
# Ok::<(), reliakit_codec::CodecError>(())
```

Reject trailing bytes:

```rust
use reliakit_codec::{decode_from_slice_exact, CodecErrorKind};

let err = decode_from_slice_exact::<u8>(&[1, 2]).unwrap_err();
assert_eq!(err.kind(), CodecErrorKind::TrailingBytes);
```

See `examples/basic_encoding.rs` and `examples/protocol_message.rs` for complete
examples.

## Feature Flags

| Flag | Default | Description |
|---|---:|---|
| `std` | yes | Enables `std::error::Error` for `CodecError` and enables `alloc` |
| `alloc` | no | Enables allocation-backed helpers and types such as `String`, `Vec<T>`, `BTreeMap<K, V>`, and `BTreeSet<T>` |
| `primitives` | no | Adds optional implementations for supported `reliakit-primitives` types |

The `primitives` feature is optional and is not enabled by default.

## `no_std` Support

The crate supports `no_std` when default features are disabled.

Use `features = ["alloc"]` when you need `String`, `Vec<T>`, `BTreeMap<K, V>`,
`BTreeSet<T>`, arrays decoded via temporary vectors, or `encode_to_vec`.

Without `alloc`, the core traits, byte-slice reader, integer implementations,
`bool`, `Option`, `Result`, tuple implementations, array and slice encoding, and
`[u8; N]` decoding remain available.

## Safety

This crate uses `#![forbid(unsafe_code)]`.

Decode is strict by default:

- invalid bool bytes fail,
- unknown tags should fail in manual enum implementations,
- invalid UTF-8 fails,
- out-of-order or duplicate map keys and set items fail,
- exact slice decoding rejects trailing bytes,
- length prefixes are checked before conversion to `usize`.

Allocation-backed decoders allocate according to canonical `u32` length
prefixes. For untrusted input, decode with `decode_from_slice_with_limits` or
`decode_from_slice_exact_with_limits`: `DecodeLimits` caps the item count of each
collection (`max_len`), the byte length of each string (`max_bytes`), and the
total item count of one decode (`max_total_items`). A prefix over a limit fails
with `CodecErrorKind::LimitExceeded` before anything is allocated or iterated. Start
from `DecodeLimits::new()`, `conservative()`, or `permissive()` and adjust with
the `with_*` builders. The
helpers without limits enforce no `DecodeLimits`, with one exception: a `Vec`
whose items consume no input (such as `Vec<[u8; 0]>`) can declare `u32::MAX`
items in four bytes, so one decode without limits accepts at most 1,048,576 such
items in total and then fails with `LimitExceeded`. Input that decodes under the
default limits always decodes without them.

A declared count never reserves memory by itself. A byte buffer longer than the
unread input fails before anything is reserved, a streaming source is read in
8 KiB chunks, and other vectors start from at most 64 KiB of capacity and grow
as items are decoded.

## MSRV

The minimum supported Rust version is Rust 1.85.

## Status

Stable since `1.0`. The wire format is fixed: existing encodings do not change
without a major version bump, and new types are added without changing the bytes
of existing ones.

Schema negotiation, floats, pointer-sized integers, and unordered maps are
intentionally out of scope. Derive macros live in the separate
[`reliakit-derive`](https://crates.io/crates/reliakit-derive) crate.
