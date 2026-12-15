//! The keyed mode: Chk-PHTE from Truong, Merz, Scarlata, Günther, Paterson,
//! "Breaking and Fixing Content-Defined Chunking", IACR ePrint 2025/558,
//! section 4.2, with the caller's block cipher.
//!
//! This mode is separate from the FastCDC mode and shares no cut logic with
//! it. See `docs/rfcs/reliakit-chunk-keyed.md` for the construction, the
//! instantiation and every difference from the paper.

mod chunker;
mod config;
mod ct;
mod engine;
mod field;
mod key;
#[cfg(feature = "std")]
mod read;
mod window;

pub use chunker::{KeyedChunker, KeyedChunks, keyed_chunks};
pub use config::{BITS_MAX, BITS_MIN, KeyedConfig, KeyedConfigError};
#[cfg(reliakit_ct_check)]
#[doc(hidden)]
pub use ct::symbols as ct_symbols;
pub use key::{ChunkKey, ChunkKeyError, ChunkPrf};
#[cfg(feature = "std")]
pub use read::KeyedReadChunker;
