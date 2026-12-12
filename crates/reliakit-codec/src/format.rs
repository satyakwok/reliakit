//! Canonical binary format rules.
//!
//! Version 0.1 intentionally defines one binary representation per supported
//! value:
//!
//! - integers are fixed-width little-endian,
//! - `bool` is exactly `0x00` or `0x01`,
//! - strings are UTF-8 bytes prefixed by a `u32` little-endian byte length,
//! - vectors and slices are prefixed by a `u32` little-endian item count,
//! - `BTreeMap<K, V>` is prefixed by a `u32` little-endian entry count, followed
//!   by each key and its value, in ascending `Ord` order of the keys,
//! - `BTreeSet<T>` is prefixed by a `u32` little-endian item count, followed by
//!   each item in ascending `Ord` order,
//! - `Option<T>` and `Result<T, E>` use one-byte tags,
//! - fixed arrays and tuples encode fields in declaration order.
//!
//! # Stability
//!
//! This format is stable: the same value always encodes to the same bytes, and
//! the layouts above will not change in a backwards-incompatible way without a
//! major version bump. Encoded bytes are safe to persist, hash, and sign.
//!
//! Decoding a map or set rejects keys that are not strictly increasing, so
//! out-of-order and duplicate keys are errors and each value keeps exactly one
//! valid encoding. The order comes from the key type's `Ord` implementation,
//! which is therefore part of the format: changing it changes the bytes.
//!
//! Floats, pointer-sized integers, `HashMap` and other unordered maps, schema
//! negotiation, and non-canonical alternatives are not part of this initial
//! format. They are omitted because their representation or ordering can be
//! platform-dependent, ambiguous, or outside this crate's first-version scope.
//!
//! To decode untrusted input, use `decode_from_slice_with_limits` or
//! `decode_from_slice_exact_with_limits`: `DecodeLimits` caps the item count of each
//! collection, the byte length of each string, and the total item count of
//! one decode, before anything is allocated or iterated.
//!
//! The vector length prefix is an item count, not a byte length. Decoding a
//! vector performs work proportional to that count. For element types that
//! decode from zero bytes (such as `[u8; 0]`), the declared count is therefore
//! not bounded by the remaining input length; only decode lengths you are
//! willing to iterate over from untrusted sources, or frame such inputs before
//! decoding.
//!
//! Byte containers (`Vec<u8>`, `[u8]`, `[u8; N]`, `Vec<[u8; N]>`) are written
//! and read in bulk instead of one byte at a time. This is an implementation
//! detail of `CanonicalEncode::encode_slice`, `CanonicalDecode::decode_vec`,
//! and `CanonicalDecode::decode_array`: the bytes on the wire are the same as
//! for the item-by-item path, and a declared count never reserves memory past
//! the unread input.
//!
//! Generic fixed-array decoding (`[T; N]`) requires the `alloc` feature in this
//! version because the crate forbids unsafe code and Rust 1.85 does not provide
//! a stable fallible array initializer. In no-alloc builds, `[u8; N]` decoding is
//! available because it can be filled directly from the source without heap
//! allocation.

/// Tag used for `false`.
pub const BOOL_FALSE: u8 = 0x00;
/// Tag used for `true`.
pub const BOOL_TRUE: u8 = 0x01;
/// Tag used for `None`.
pub const OPTION_NONE: u8 = 0x00;
/// Tag used for `Some`.
pub const OPTION_SOME: u8 = 0x01;
/// Tag used for `Ok`.
pub const RESULT_OK: u8 = 0x00;
/// Tag used for `Err`.
pub const RESULT_ERR: u8 = 0x01;
