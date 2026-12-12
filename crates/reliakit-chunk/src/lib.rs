//! Content-defined chunking with FastCDC 2020.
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
//! # Security
//!
//! A chunker is not a cryptographic primitive. With the default table, chunk
//! boundaries are a public function of the content, so someone who sees chunk
//! sizes can test whether a known file is present. [`GearTable::with_seed`]
//! and [`GearTable::from_array`] make that harder; neither is a secret-key
//! guarantee. Hostile input can force every chunk to `min` or `max` bytes, and
//! nothing beyond that: no panic and no unbounded work.
//!
//! # Features
//!
//! - `std` (default): [`ReadChunker`]. Everything else needs only `core`.
//!
//! The crate is `no_std`, has no dependencies, allocates only in
//! [`ReadChunker`], uses no floating point, and forbids unsafe code.

#![cfg_attr(not(feature = "std"), no_std)]
#![warn(missing_docs)]

#[cfg(all(test, not(feature = "std")))]
extern crate std;

mod chunker;
mod chunks;
mod config;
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
pub use read::{ChunkData, ReadChunker};
pub use table::GearTable;

/// Compiles and runs the examples in the README as doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
