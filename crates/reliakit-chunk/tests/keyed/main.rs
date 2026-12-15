//! Integration tests for the keyed mode of `reliakit-chunk`.
//!
//! - `vectors`: per-byte state and cut decisions from the reference code of
//!   ePrint 2025/558, replayed through the public API.
//! - `model`: every front end against a direct transcription of Fig. 1 of the
//!   paper.
//! - `properties`: splits, bounds, hostile input, keys, and work done.

mod model;
mod properties;
mod support;
mod vectors;
