//! Integration tests for `reliakit-chunk`.
//!
//! - `vectors`: exact cut points from the `fastcdc` crate.
//! - `properties`: properties and a deterministic in-test fuzzer, driven by a
//!   hand-written PRNG.

mod properties;
mod support;
mod vectors;
