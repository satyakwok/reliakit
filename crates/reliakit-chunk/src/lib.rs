//! Content-defined chunking with FastCDC 2020, and a keyed mode.
//!
//! `reliakit-chunk` splits a byte stream into chunks whose boundaries depend on
//! the content, so an insert or a delete changes only the chunks around it.
//! That is the building block of deduplication, backup and sync: store or send
//! each distinct chunk once.
//!
//! The cut points are the same as those of the `fastcdc` crate's `v2020`
//! module for the same sizes, normalization level and seed, and they are
//! permanent: see [Stability](#stability).
//!
//! # One-shot
//!
//! ```
//! use reliakit_chunk::{chunks, ChunkConfig, GearTable};
//!
//! let data: Vec<u8> = (0..200_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
//!
//! for chunk in chunks(&data, &ChunkConfig::avg_16k(), &GearTable::DEFAULT) {
//!     let bytes = &data[chunk.range()];
//!     assert_eq!(bytes.len(), chunk.len());
//! }
//! ```
//!
//! # Streaming
//!
//! [`Chunker`] takes buffers of any size and reports cut points as offsets in
//! the whole stream. It allocates nothing and keeps no copy of the data. See
//! its documentation for the two usual loops.
//!
//! With the `std` feature, [`ReadChunker`] does the buffering for any
//! `std::io::Read`.
//!
//! # Choosing sizes
//!
//! [`ChunkConfig`] validates the sizes: `min` 64 B to 1 MiB, `avg` 256 B to
//! 4 MiB, `max` 1 KiB to 16 MiB, all even, `min <= avg <= max`. The presets
//! [`ChunkConfig::avg_4k`], [`ChunkConfig::avg_16k`] and
//! [`ChunkConfig::avg_64k`] use `min = avg / 4` and `max = avg * 4`.
//!
//! # Stability
//!
//! For a given [`ChunkConfig`] (sizes and level), [`GearTable`] and input, the
//! cut points never change within a major version. That covers the default
//! table, the mask table, the mask selection rule and the presets.
//!
//! # Keyed mode
//!
//! If chunk sizes are visible to someone you do not trust, use the keyed mode:
//! [`KeyedConfig`], [`ChunkKey`], [`keyed_chunks`], [`KeyedChunker`] and
//! [`KeyedReadChunker`]. It implements Chk-PHTE from Truong, Merz, Scarlata,
//! Günther, Paterson, "Breaking and Fixing Content-Defined Chunking", IACR
//! ePrint 2025/558, section 4.2, with a block cipher you provide through
//! [`ChunkPrf`]. The crate contains no cipher. Its cut points are unrelated
//! to those of the FastCDC mode. The README has an AES-128 example, what the
//! paper proves and what it does not, and how much data one key should cover.
//!
//! # Security
//!
//! The FastCDC mode is not a cryptographic primitive. With the default table,
//! chunk boundaries are a public function of the content, so someone who sees
//! chunk sizes can test whether a known file is present.
//! [`GearTable::with_seed`] XORs one `u64` into the table and is not a
//! security feature; neither is [`GearTable::from_array`] a secret-key
//! guarantee. Use the keyed mode instead. In both modes hostile input can force
//! every chunk to the smallest or the largest size, and nothing beyond that:
//! no panic and no unbounded work.
//!
//! # Features
//!
//! - `std` (default): [`ReadChunker`], [`KeyedReadChunker`], and [`ChunkPrf`]
//!   for `Box`, `Rc` and `Arc`. Everything else needs only `core`.
//!
//! The crate is `no_std`, has no dependencies, allocates only in
//! [`ReadChunker`] and [`KeyedReadChunker`], uses no floating point, and
//! forbids unsafe code.

#![cfg_attr(not(feature = "std"), no_std)]
#![warn(missing_docs)]

#[cfg(all(test, not(feature = "std")))]
extern crate std;

mod chunker;
mod chunks;
mod config;
mod keyed;
mod mask;
#[cfg(feature = "std")]
mod read;
mod table;

pub use chunker::{Chunker, Push};
pub use chunks::{Chunk, Chunks, chunks};
pub use config::{
    AVERAGE_MAX, AVERAGE_MIN, ChunkConfig, ChunkConfigError, MAXIMUM_MAX, MAXIMUM_MIN, MINIMUM_MAX,
    MINIMUM_MIN, Normalization,
};
#[cfg(feature = "std")]
pub use keyed::KeyedReadChunker;
#[cfg(reliakit_ct_check)]
#[doc(hidden)]
pub use keyed::ct_symbols;
pub use keyed::{
    BITS_MAX, BITS_MIN, ChunkKey, ChunkKeyError, ChunkPrf, KeyedChunker, KeyedChunks, KeyedConfig,
    KeyedConfigError, keyed_chunks,
};
#[cfg(feature = "std")]
pub use read::{ChunkData, ReadChunker};
pub use table::GearTable;

/// Compiles and runs the examples in the README as doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
