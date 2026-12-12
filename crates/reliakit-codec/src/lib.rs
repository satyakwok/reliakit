//! Deterministic canonical binary encoding and decoding.
//!
//! `reliakit-codec` provides small traits and strict primitive implementations
//! for one canonical binary representation per supported type. It is intended
//! for simple protocols, fixtures, cache keys, and reliability-oriented library
//! boundaries where handwritten implementations are preferable to schema or
//! derive machinery.
//!
//! # Example
//!
//! ```
//! # #[cfg(feature = "alloc")]
//! # {
//! use reliakit_codec::{decode_from_slice_exact, encode_to_vec, CanonicalDecode, CanonicalEncode};
//!
//! #[derive(Debug, PartialEq)]
//! struct Point {
//!     x: u16,
//!     y: u16,
//! }
//!
//! impl CanonicalEncode for Point {
//!     fn encode<W: reliakit_codec::EncodeSink + ?Sized>(
//!         &self,
//!         writer: &mut W,
//!     ) -> Result<(), reliakit_codec::CodecError> {
//!         self.x.encode(writer)?;
//!         self.y.encode(writer)
//!     }
//! }
//!
//! impl CanonicalDecode for Point {
//!     fn decode<R: reliakit_codec::DecodeSource + ?Sized>(
//!         reader: &mut R,
//!     ) -> Result<Self, reliakit_codec::CodecError> {
//!         Ok(Self {
//!             x: u16::decode(reader)?,
//!             y: u16::decode(reader)?,
//!         })
//!     }
//! }
//!
//! let encoded = encode_to_vec(&Point { x: 10, y: 20 })?;
//! assert_eq!(encoded, [10, 0, 20, 0]);
//! assert_eq!(decode_from_slice_exact::<Point>(&encoded)?, Point { x: 10, y: 20 });
//! # Ok::<(), reliakit_codec::CodecError>(())
//! # }
//! # #[cfg(not(feature = "alloc"))]
//! # Ok::<(), reliakit_codec::CodecError>(())
//! ```

#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

#[cfg(feature = "alloc")]
extern crate alloc;

/// Decoding traits and byte-slice readers.
pub mod decode;
/// Encoding traits and byte sinks.
pub mod encode;
/// Error types.
pub mod error;
/// Wire format constants and documentation.
pub mod format;
/// Convenience helpers.
pub mod helpers;
mod impls;
/// Optional `reliakit-primitives` integrations.
#[cfg(feature = "primitives")]
pub mod primitives;

pub use decode::{CanonicalDecode, DecodeLimits, DecodeSource, LimitedReader, SliceReader};
pub use encode::{CanonicalEncode, EncodeSink};
pub use error::{CodecError, CodecErrorKind};
pub use helpers::{
    decode_from_slice, decode_from_slice_exact, decode_from_slice_exact_with_limits,
    decode_from_slice_with_limits,
};

#[cfg(feature = "alloc")]
pub use helpers::encode_to_vec;

#[cfg(all(test, feature = "alloc"))]
mod tests {
    use super::*;
    use alloc::collections::{BTreeMap, BTreeSet};
    use alloc::string::{String, ToString};
    use alloc::vec;
    use alloc::vec::Vec;
    use core::fmt::Write as _;

    #[derive(Debug, PartialEq, Eq)]
    struct Message {
        id: u32,
        body: String,
        urgent: bool,
    }

    impl CanonicalEncode for Message {
        fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
            self.id.encode(writer)?;
            self.body.encode(writer)?;
            self.urgent.encode(writer)
        }
    }

    impl CanonicalDecode for Message {
        fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
            Ok(Self {
                id: u32::decode(reader)?,
                body: String::decode(reader)?,
                urgent: bool::decode(reader)?,
            })
        }
    }

    #[test]
    fn primitive_roundtrips_are_little_endian() {
        assert_eq!(encode_to_vec(&0x1234u16).unwrap(), vec![0x34, 0x12]);
        assert_eq!(
            decode_from_slice_exact::<u16>(&[0x34, 0x12]).unwrap(),
            0x1234
        );
        assert_eq!(encode_to_vec(&-2i16).unwrap(), (-2i16).to_le_bytes());
    }

    #[test]
    fn integer_widths_roundtrip() {
        macro_rules! assert_integer {
            ($ty:ty, $value:expr) => {
                let value = $value as $ty;
                let encoded = encode_to_vec(&value).unwrap();
                assert_eq!(encoded, value.to_le_bytes());
                assert_eq!(decode_from_slice_exact::<$ty>(&encoded).unwrap(), value);
            };
        }

        assert_integer!(u8, 200);
        assert_integer!(i8, -12);
        assert_integer!(u16, 0x1234);
        assert_integer!(i16, -1234);
        assert_integer!(u32, 0x1234_5678);
        assert_integer!(i32, -123_456);
        assert_integer!(u64, 0x1234_5678_9abc_def0);
        assert_integer!(i64, -123_456_789);
        assert_integer!(u128, 0x1234_5678_9abc_def0_1111_2222_3333_4444);
        assert_integer!(i128, -123_456_789_123_456_789);
    }

    #[test]
    fn bool_decode_is_strict() {
        assert!(!decode_from_slice_exact::<bool>(&[0x00]).unwrap());
        assert!(decode_from_slice_exact::<bool>(&[0x01]).unwrap());
        let err = decode_from_slice_exact::<bool>(&[0x02]).unwrap_err();
        assert_eq!(err.kind(), CodecErrorKind::InvalidValue);
    }

    #[test]
    fn string_rejects_invalid_utf8() {
        let err = decode_from_slice_exact::<String>(&[1, 0, 0, 0, 0xff]).unwrap_err();
        assert_eq!(err.kind(), CodecErrorKind::InvalidValue);
    }

    #[test]
    fn string_rejects_impossible_length_before_allocating() {
        let err = decode_from_slice_exact::<String>(&u32::MAX.to_le_bytes()).unwrap_err();
        assert_eq!(err.kind(), CodecErrorKind::UnexpectedEof);
    }

    #[test]
    fn length_prefix_controls_string_bytes() {
        assert_eq!(
            encode_to_vec("abc").unwrap(),
            vec![3, 0, 0, 0, b'a', b'b', b'c']
        );
        assert_eq!(
            decode_from_slice_exact::<String>(&[3, 0, 0, 0, b'a', b'b', b'c']).unwrap(),
            "abc"
        );
    }

    #[test]
    fn exact_decode_rejects_trailing_bytes() {
        let err = decode_from_slice_exact::<u8>(&[1, 2]).unwrap_err();
        assert_eq!(err.kind(), CodecErrorKind::TrailingBytes);
        assert_eq!(decode_from_slice::<u8>(&[1, 2]).unwrap(), (1, 1));
    }

    #[test]
    fn slice_reader_reports_remaining_and_eof() {
        let mut reader = SliceReader::new(&[1, 2]);
        assert!(!reader.is_empty());

        let mut one = [0u8; 1];
        reader.read_exact(&mut one).unwrap();
        assert_eq!(one, [1]);
        assert_eq!(reader.remaining(), 1);

        let mut two = [0u8; 2];
        let err = reader.read_exact(&mut two).unwrap_err();
        assert_eq!(err.kind(), CodecErrorKind::UnexpectedEof);
    }

    #[test]
    fn manual_struct_roundtrip() {
        let message = Message {
            id: 7,
            body: String::from("ready"),
            urgent: true,
        };
        let encoded = encode_to_vec(&message).unwrap();
        assert_eq!(
            decode_from_slice_exact::<Message>(&encoded).unwrap(),
            message
        );
    }

    #[test]
    fn invalid_tags_fail() {
        assert_eq!(
            decode_from_slice_exact::<Option<u8>>(&[3])
                .unwrap_err()
                .kind(),
            CodecErrorKind::InvalidValue
        );
        assert_eq!(
            decode_from_slice_exact::<Result<u8, u8>>(&[3])
                .unwrap_err()
                .kind(),
            CodecErrorKind::InvalidValue
        );
    }

    #[test]
    fn option_and_result_encode_all_branches() {
        let none: Option<u16> = None;
        assert_eq!(encode_to_vec(&none).unwrap(), vec![0]);
        assert_eq!(decode_from_slice_exact::<Option<u16>>(&[0]).unwrap(), None);

        let some = Some(0x1234u16);
        assert_eq!(encode_to_vec(&some).unwrap(), vec![1, 0x34, 0x12]);
        assert_eq!(
            decode_from_slice_exact::<Option<u16>>(&[1, 0x34, 0x12]).unwrap(),
            some
        );

        let ok: Result<u8, u16> = Ok(9);
        assert_eq!(encode_to_vec(&ok).unwrap(), vec![0, 9]);
        assert_eq!(
            decode_from_slice_exact::<Result<u8, u16>>(&[0, 9]).unwrap(),
            ok
        );

        let err: Result<u8, u16> = Err(0x1234);
        assert_eq!(encode_to_vec(&err).unwrap(), vec![1, 0x34, 0x12]);
        assert_eq!(
            decode_from_slice_exact::<Result<u8, u16>>(&[1, 0x34, 0x12]).unwrap(),
            err
        );
    }

    #[test]
    fn vec_and_array_roundtrip() {
        let values = vec![1u16, 2, 3];
        let encoded = encode_to_vec(&values).unwrap();
        assert_eq!(
            decode_from_slice_exact::<Vec<u16>>(&encoded).unwrap(),
            values
        );

        let array = [1u8, 2, 3, 4];
        let encoded = encode_to_vec(&array).unwrap();
        // Fixed arrays carry no length prefix: items are written in order.
        assert_eq!(encoded, vec![1, 2, 3, 4]);
        assert_eq!(decode_from_slice_exact::<[u8; 4]>(&encoded).unwrap(), array);
    }

    #[test]
    fn vec_of_zero_sized_elements_roundtrips() {
        // A `Vec` of zero-sized elements encodes to just its `u32` item-count
        // prefix; decoding reconstructs the same count. This pins the documented
        // behavior that the prefix is an item count, not a byte length.
        let values: Vec<[u8; 0]> = vec![[], [], []];
        let encoded = encode_to_vec(&values).unwrap();
        assert_eq!(encoded, vec![3, 0, 0, 0]);
        assert_eq!(
            decode_from_slice_exact::<Vec<[u8; 0]>>(&encoded).unwrap(),
            values
        );
    }

    /// Asserts the exact encoding of `value` and that it decodes back.
    fn assert_bytes<T>(value: &T, expected: &[u8])
    where
        T: CanonicalEncode + CanonicalDecode + PartialEq + core::fmt::Debug,
    {
        assert_eq!(encode_to_vec(value).unwrap(), expected);
        assert_eq!(&decode_from_slice_exact::<T>(expected).unwrap(), value);
    }

    #[test]
    fn existing_container_bytes_are_unchanged() {
        assert_bytes(&vec![1u16, 2, 3], &[3, 0, 0, 0, 1, 0, 2, 0, 3, 0]);
        assert_bytes(&String::from("abc"), &[3, 0, 0, 0, b'a', b'b', b'c']);
        assert_bytes(&Some(0x1234u16), &[1, 0x34, 0x12]);
        assert_bytes(&None::<u16>, &[0]);
    }

    #[test]
    fn btree_map_exact_bytes() {
        assert_bytes(&BTreeMap::<u8, u16>::new(), &[0, 0, 0, 0]);
        assert_bytes(
            &BTreeMap::from([(7u8, 0x1234u16)]),
            &[1, 0, 0, 0, 7, 0x34, 0x12],
        );
        // Insertion order does not matter: entries are written in key order.
        assert_bytes(
            &BTreeMap::from([(3u8, 30u16), (1, 10), (2, 20)]),
            &[3, 0, 0, 0, 1, 10, 0, 2, 20, 0, 3, 30, 0],
        );
    }

    #[test]
    fn btree_set_exact_bytes() {
        assert_bytes(&BTreeSet::<u16>::new(), &[0, 0, 0, 0]);
        assert_bytes(&BTreeSet::from([0x1234u16]), &[1, 0, 0, 0, 0x34, 0x12]);
        // `Ord` order, not byte order: 0x0100 encodes as [0, 1] but sorts last.
        assert_bytes(
            &BTreeSet::from([0x0100u16, 2, 1]),
            &[3, 0, 0, 0, 1, 0, 2, 0, 0, 1],
        );
    }

    #[test]
    fn nested_btree_collections_exact_bytes() {
        assert_bytes(
            &BTreeMap::from([(2u8, vec![]), (1, vec![5u8, 6])]),
            &[2, 0, 0, 0, 1, 2, 0, 0, 0, 5, 6, 2, 0, 0, 0, 0],
        );
        assert_bytes(
            &vec![BTreeMap::from([(1u8, 9u8)]), BTreeMap::new()],
            &[2, 0, 0, 0, 1, 0, 0, 0, 1, 9, 0, 0, 0, 0],
        );
        assert_bytes(
            &BTreeMap::from([(String::from("a"), BTreeSet::from([2u8, 1]))]),
            &[1, 0, 0, 0, 1, 0, 0, 0, b'a', 2, 0, 0, 0, 1, 2],
        );
    }

    #[test]
    fn btree_decode_rejects_out_of_order_and_duplicate_keys() {
        for bytes in [[2, 0, 0, 0, 2, 0, 1, 0], [2, 0, 0, 0, 1, 0, 1, 9]] {
            let err = decode_from_slice_exact::<BTreeMap<u8, u8>>(&bytes).unwrap_err();
            assert_eq!(
                err,
                CodecError::invalid_value("map keys must be strictly increasing")
            );
        }
        for bytes in [[2, 0, 0, 0, 2, 1], [2, 0, 0, 0, 1, 1]] {
            let err = decode_from_slice_exact::<BTreeSet<u8>>(&bytes).unwrap_err();
            assert_eq!(
                err,
                CodecError::invalid_value("set items must be strictly increasing")
            );
        }
    }

    #[test]
    fn btree_decode_rejects_every_truncation() {
        let map = encode_to_vec(&BTreeMap::from([(1u8, 10u16), (2, 20)])).unwrap();
        for end in 0..map.len() {
            let err = decode_from_slice_exact::<BTreeMap<u8, u16>>(&map[..end]).unwrap_err();
            assert_eq!(err.kind(), CodecErrorKind::UnexpectedEof);
        }
        let set = encode_to_vec(&BTreeSet::from([1u16, 2])).unwrap();
        for end in 0..set.len() {
            let err = decode_from_slice_exact::<BTreeSet<u16>>(&set[..end]).unwrap_err();
            assert_eq!(err.kind(), CodecErrorKind::UnexpectedEof);
        }
    }

    /// Limits with all three values set through the builders.
    fn limits(max_len: usize, max_bytes: usize, max_total_items: usize) -> DecodeLimits {
        DecodeLimits::new()
            .with_max_len(max_len)
            .with_max_bytes(max_bytes)
            .with_max_total_items(max_total_items)
    }

    /// Decodes under an item cap and item budget, with bytes unconstrained.
    fn limited<T: CanonicalDecode>(
        bytes: &[u8],
        max_len: usize,
        max_total_items: usize,
    ) -> Result<T, CodecError> {
        decode_from_slice_exact_with_limits(bytes, limits(max_len, usize::MAX, max_total_items))
    }

    /// Decodes under a byte cap, with items unconstrained.
    fn limited_bytes<T: CanonicalDecode>(bytes: &[u8], max_bytes: usize) -> Result<T, CodecError> {
        decode_from_slice_exact_with_limits(bytes, limits(usize::MAX, max_bytes, usize::MAX))
    }

    const MAX_LEN: CodecError =
        CodecError::limit_exceeded("item count exceeds DecodeLimits::max_len");
    const MAX_BYTES: CodecError =
        CodecError::limit_exceeded("byte length exceeds DecodeLimits::max_bytes");
    const BUDGET: CodecError =
        CodecError::limit_exceeded("decode exceeds DecodeLimits::max_total_items");

    #[test]
    fn limit_violations_report_limit_exceeded() {
        for error in [MAX_LEN, MAX_BYTES, BUDGET] {
            assert_eq!(error.kind(), CodecErrorKind::LimitExceeded);
        }
        assert_eq!(
            CodecError::limit_exceeded("over").kind(),
            CodecErrorKind::LimitExceeded
        );
        assert_eq!(CodecError::limit_exceeded("over").message(), "over");
    }

    #[test]
    fn decode_limits_new_matches_default() {
        let limits = DecodeLimits::new();
        assert_eq!(limits, DecodeLimits::default());
        assert_eq!(limits.max_len(), 65_536);
        assert_eq!(limits.max_bytes(), 1_048_576);
        assert_eq!(limits.max_total_items(), 1_048_576);
    }

    #[test]
    fn decode_limits_getters_return_builder_values() {
        let built = limits(3, 5, 9);
        assert_eq!(built.max_len(), 3);
        assert_eq!(built.max_bytes(), 5);
        assert_eq!(built.max_total_items(), 9);

        // Each builder changes only its own limit.
        let base = DecodeLimits::new();
        assert_eq!(
            base.with_max_len(3),
            limits(3, base.max_bytes(), base.max_total_items())
        );
        assert_eq!(
            base.with_max_bytes(5),
            limits(base.max_len(), 5, base.max_total_items())
        );
        assert_eq!(
            base.with_max_total_items(9),
            limits(base.max_len(), base.max_bytes(), 9)
        );
    }

    #[test]
    fn decode_limits_profiles_are_ordered() {
        let tight = DecodeLimits::conservative();
        let default = DecodeLimits::new();
        let loose = DecodeLimits::permissive();

        assert_eq!(tight.max_len(), 4_096);
        assert_eq!(tight.max_bytes(), 16 << 10);
        assert_eq!(tight.max_total_items(), 16_384);
        assert_eq!(loose.max_len(), 5_000_000);
        assert_eq!(loose.max_bytes(), 16 << 20);
        assert_eq!(loose.max_total_items(), 10_000_000);

        assert!(tight.max_len() < default.max_len() && default.max_len() < loose.max_len());
        assert!(tight.max_bytes() < default.max_bytes() && default.max_bytes() < loose.max_bytes());
        assert!(tight.max_total_items() < default.max_total_items());
        assert!(default.max_total_items() < loose.max_total_items());
    }

    #[test]
    fn max_len_accepts_the_bound_and_rejects_one_more() {
        let vec3 = encode_to_vec(&vec![1u8, 2, 3]).unwrap();
        assert_eq!(limited::<Vec<u8>>(&vec3, 3, 100).unwrap(), [1, 2, 3]);
        assert_eq!(limited::<Vec<u8>>(&vec3, 2, 100).unwrap_err(), MAX_LEN);

        let map = encode_to_vec(&BTreeMap::from([(1u8, 1u8), (2, 2), (3, 3)])).unwrap();
        assert_eq!(limited::<BTreeMap<u8, u8>>(&map, 3, 100).unwrap().len(), 3);
        assert_eq!(
            limited::<BTreeMap<u8, u8>>(&map, 2, 100).unwrap_err(),
            MAX_LEN
        );

        let set = encode_to_vec(&BTreeSet::from([1u8, 2, 3])).unwrap();
        assert_eq!(limited::<BTreeSet<u8>>(&set, 3, 100).unwrap().len(), 3);
        assert_eq!(limited::<BTreeSet<u8>>(&set, 2, 100).unwrap_err(), MAX_LEN);
    }

    #[test]
    fn max_bytes_accepts_the_bound_and_rejects_one_more() {
        let text = encode_to_vec("abc").unwrap();
        assert_eq!(limited_bytes::<String>(&text, 3).unwrap(), "abc");
        assert_eq!(limited_bytes::<String>(&text, 2).unwrap_err(), MAX_BYTES);
        // The item limits do not apply to bytes at all.
        assert_eq!(limited::<String>(&text, 0, 0).unwrap(), "abc");
        // And the byte limit does not apply to items.
        let vec3 = encode_to_vec(&vec![1u8, 2, 3]).unwrap();
        assert_eq!(limited_bytes::<Vec<u8>>(&vec3, 0).unwrap(), [1, 2, 3]);
    }

    #[test]
    fn many_small_strings_do_not_spend_the_item_budget() {
        // 50 strings of 4 bytes: 200 bytes in total, but only 50 items.
        let strings: Vec<String> = (0..50).map(|n| alloc::format!("{n:04}")).collect();
        let bytes = encode_to_vec(&strings).unwrap();
        let mut reader = LimitedReader::new(&bytes, limits(50, 4, 50));
        assert_eq!(Vec::<String>::decode(&mut reader).unwrap(), strings);
        assert_eq!(reader.remaining_budget(), 0);
        assert!(reader.is_empty());

        // One item short fails on the count; one byte short fails on a string.
        let short_items = limits(50, 4, 49);
        assert_eq!(
            decode_from_slice_exact_with_limits::<Vec<String>>(&bytes, short_items).unwrap_err(),
            BUDGET
        );
        let short_bytes = limits(50, 3, 50);
        assert_eq!(
            decode_from_slice_exact_with_limits::<Vec<String>>(&bytes, short_bytes).unwrap_err(),
            MAX_BYTES
        );
    }

    #[test]
    fn total_budget_accepts_the_bound_and_rejects_one_more() {
        let vec3 = encode_to_vec(&vec![1u8, 2, 3]).unwrap();
        assert!(limited::<Vec<u8>>(&vec3, 10, 3).is_ok());
        assert_eq!(limited::<Vec<u8>>(&vec3, 10, 2).unwrap_err(), BUDGET);
    }

    #[test]
    fn total_budget_runs_out_inside_nested_collections() {
        // Two entries plus Vecs of 3 and 2 items: 2 + 3 + 2 = 7 claimed.
        let nested = BTreeMap::from([(1u8, vec![1u8, 2, 3]), (2, vec![4, 5])]);
        let bytes = encode_to_vec(&nested).unwrap();
        assert_eq!(
            limited::<BTreeMap<u8, Vec<u8>>>(&bytes, 3, 7).unwrap(),
            nested
        );
        // No single length is over max_len; the second Vec exhausts the budget.
        assert_eq!(
            limited::<BTreeMap<u8, Vec<u8>>>(&bytes, 3, 6).unwrap_err(),
            BUDGET
        );

        let mut reader = LimitedReader::new(&bytes, limits(3, 0, 10));
        assert!(!reader.is_empty());
        assert_eq!(reader.remaining(), bytes.len());
        assert_eq!(reader.remaining_len(), Some(bytes.len()));
        BTreeMap::<u8, Vec<u8>>::decode(&mut reader).unwrap();
        assert_eq!(reader.remaining_budget(), 3);
        assert!(reader.is_empty());
    }

    #[test]
    fn huge_count_prefix_fails_fast_under_limits() {
        // Four bytes claiming u32::MAX items. The zero-sized element case would
        // otherwise loop four billion times; all of these return at once.
        let hostile = u32::MAX.to_le_bytes();
        let defaults = DecodeLimits::default();
        macro_rules! rejects {
            ($ty:ty, $error:expr) => {
                assert_eq!(
                    decode_from_slice_with_limits::<$ty>(&hostile, defaults).unwrap_err(),
                    $error
                );
            };
        }
        rejects!(Vec<u8>, MAX_LEN);
        rejects!(Vec<[u8; 0]>, MAX_LEN);
        rejects!(Vec<Vec<u64>>, MAX_LEN);
        rejects!(BTreeMap<u64, u64>, MAX_LEN);
        rejects!(BTreeSet<u64>, MAX_LEN);
        rejects!(String, MAX_BYTES);
    }

    #[test]
    fn limited_helpers_match_unlimited_ones_within_limits() {
        let message = Message {
            id: 7,
            body: String::from("ready"),
            urgent: true,
        };
        let mut bytes = encode_to_vec(&message).unwrap();
        let defaults = DecodeLimits::default();
        assert_eq!(
            decode_from_slice_exact_with_limits::<Message>(&bytes, defaults).unwrap(),
            message
        );
        bytes.push(0xaa);
        assert_eq!(
            decode_from_slice_with_limits::<Message>(&bytes, defaults).unwrap(),
            (message, 1)
        );
        assert_eq!(
            decode_from_slice_exact_with_limits::<Message>(&bytes, defaults).unwrap_err(),
            CodecError::trailing_bytes()
        );
        assert_eq!(
            decode_from_slice_exact_with_limits::<u32>(&[1, 2], defaults).unwrap_err(),
            CodecError::unexpected_eof()
        );
    }

    #[test]
    fn unlimited_helpers_ignore_limits() {
        // Larger than DecodeLimits::default().max_len(); the old helpers and a
        // plain SliceReader still accept it.
        let big = vec![7u8; DecodeLimits::new().max_len() + 1];
        let bytes = encode_to_vec(&big).unwrap();
        assert_eq!(decode_from_slice_exact::<Vec<u8>>(&bytes).unwrap(), big);
        assert_eq!(decode_from_slice::<Vec<u8>>(&bytes).unwrap(), (big, 0));
        assert_eq!(
            decode_from_slice_exact_with_limits::<Vec<u8>>(&bytes, DecodeLimits::default())
                .unwrap_err(),
            MAX_LEN
        );
        // A truncated huge prefix still reports end of input, as before.
        assert_eq!(
            decode_from_slice_exact::<Vec<u8>>(&u32::MAX.to_le_bytes()).unwrap_err(),
            CodecError::unexpected_eof()
        );
        assert_eq!(SliceReader::new(&[]).claim_len(usize::MAX), Ok(()));
        assert_eq!(SliceReader::new(&[]).claim_bytes(usize::MAX), Ok(()));
    }

    #[test]
    fn custom_source_without_claim_len_still_decodes() {
        /// Implements only the required method: no `claim_len`, no `claim_bytes`.
        struct Bytes(Vec<u8>);

        impl DecodeSource for Bytes {
            fn read_exact(&mut self, out: &mut [u8]) -> Result<(), CodecError> {
                if out.len() > self.0.len() {
                    return Err(CodecError::unexpected_eof());
                }
                let rest = self.0.split_off(out.len());
                out.copy_from_slice(&self.0);
                self.0 = rest;
                Ok(())
            }
        }

        let value = (
            vec![String::from("a"), String::from("bc")],
            BTreeMap::from([(1u8, BTreeSet::from([2u16, 3]))]),
        );
        let mut source = Bytes(encode_to_vec(&value).unwrap());
        assert_eq!(source.remaining_len(), None);
        assert_eq!(
            <(Vec<String>, BTreeMap<u8, BTreeSet<u16>>)>::decode(&mut source).unwrap(),
            value
        );
        assert!(source.0.is_empty());

        // A truncated input surfaces the source's own error.
        let mut truncated = Bytes(vec![2, 0, 0, 0, 7]);
        assert_eq!(
            Vec::<u8>::decode(&mut truncated).unwrap_err(),
            CodecError::unexpected_eof()
        );
    }

    #[test]
    fn tuples_roundtrip_by_field_order() {
        assert_eq!(
            decode_from_slice_exact::<(u8,)>(&encode_to_vec(&(1u8,)).unwrap()).unwrap(),
            (1,)
        );
        assert_eq!(
            decode_from_slice_exact::<(u8, u16)>(&encode_to_vec(&(1u8, 0x0203u16)).unwrap())
                .unwrap(),
            (1, 0x0203)
        );
        assert_eq!(
            decode_from_slice_exact::<(u8, u16, bool)>(
                &encode_to_vec(&(1u8, 0x0203u16, true)).unwrap()
            )
            .unwrap(),
            (1, 0x0203, true)
        );
        assert_eq!(
            decode_from_slice_exact::<(u8, u16, bool, i8)>(
                &encode_to_vec(&(1u8, 0x0203u16, true, -4i8)).unwrap()
            )
            .unwrap(),
            (1, 0x0203, true, -4)
        );
    }

    #[test]
    fn codec_error_accessors_and_display_are_actionable() {
        let error = CodecError::new(CodecErrorKind::ReadFailed, "reader failed");
        assert_eq!(error.kind(), CodecErrorKind::ReadFailed);
        assert_eq!(error.message(), "reader failed");
        assert_eq!(error.to_string(), "reader failed");

        assert_eq!(CodecError::read_failed().kind(), CodecErrorKind::ReadFailed);
        assert_eq!(
            CodecError::write_failed().kind(),
            CodecErrorKind::WriteFailed
        );
        assert_eq!(
            CodecError::length_overflow("length too large").message(),
            "length too large"
        );

        let mut rendered = String::new();
        write!(&mut rendered, "{}", CodecError::trailing_bytes()).unwrap();
        assert_eq!(rendered, "decode completed but trailing bytes remain");
    }

    #[test]
    #[cfg(feature = "std")]
    fn std_buf_writer_maps_write_failures() {
        struct FailingWriter;

        impl std::io::Write for FailingWriter {
            fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("fail"))
            }

            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let mut writer = std::io::BufWriter::with_capacity(0, FailingWriter);
        let err = 1u8.encode(&mut writer).unwrap_err();
        assert_eq!(err.kind(), CodecErrorKind::WriteFailed);
    }
}
