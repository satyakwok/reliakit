//! Canonical implementations for Rust primitive and standard library types.

use crate::format::{BOOL_FALSE, BOOL_TRUE, OPTION_NONE, OPTION_SOME, RESULT_ERR, RESULT_OK};
use crate::{CanonicalDecode, CanonicalEncode, CodecError, DecodeSource, EncodeSink};

#[cfg(feature = "alloc")]
use crate::decode::internal::Internal;

macro_rules! impl_int {
    ($ty:ty) => {
        impl CanonicalEncode for $ty {
            fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
                writer.write_all(&self.to_le_bytes())
            }
        }

        impl CanonicalDecode for $ty {
            fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
                let mut bytes = [0u8; core::mem::size_of::<$ty>()];
                reader.read_exact(&mut bytes)?;
                Ok(<$ty>::from_le_bytes(bytes))
            }
        }
    };
}

impl_int!(u16);
impl_int!(i16);
impl_int!(u32);
impl_int!(i32);
impl_int!(u64);
impl_int!(i64);
impl_int!(u128);
impl_int!(i128);

impl CanonicalEncode for u8 {
    fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
        writer.write_all(&[*self])
    }

    fn encode_slice<W: EncodeSink + ?Sized>(
        items: &[Self],
        writer: &mut W,
    ) -> Result<(), CodecError> {
        writer.write_all(items)
    }
}

impl CanonicalDecode for u8 {
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        let mut byte = [0u8; 1];
        reader.read_exact(&mut byte)?;
        Ok(byte[0])
    }

    #[cfg(feature = "alloc")]
    fn decode_vec<R: DecodeSource + ?Sized>(
        reader: &mut R,
        len: usize,
    ) -> Result<alloc::vec::Vec<Self>, CodecError> {
        read_bytes(reader, len, "byte length exceeds available memory")
    }

    #[cfg(feature = "alloc")]
    fn decode_array<R: DecodeSource + ?Sized, const N: usize>(
        reader: &mut R,
    ) -> Result<[Self; N], CodecError> {
        let mut bytes = [0u8; N];
        reader.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

impl CanonicalEncode for i8 {
    fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
        writer.write_all(&self.to_le_bytes())
    }
}

impl CanonicalDecode for i8 {
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        let byte = u8::decode(reader)?;
        Ok(Self::from_le_bytes([byte]))
    }
}

impl CanonicalEncode for bool {
    fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
        writer.write_all(&[if *self { BOOL_TRUE } else { BOOL_FALSE }])
    }
}

impl CanonicalDecode for bool {
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        match u8::decode(reader)? {
            BOOL_FALSE => Ok(false),
            BOOL_TRUE => Ok(true),
            _ => Err(CodecError::invalid_value(
                "invalid bool byte: expected 0x00 or 0x01",
            )),
        }
    }
}

impl CanonicalEncode for str {
    fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
        let bytes = self.as_bytes();
        let len = u32::try_from(bytes.len())
            .map_err(|_| CodecError::length_overflow("string length exceeds u32::MAX bytes"))?;
        len.encode(writer)?;
        writer.write_all(bytes)
    }
}

#[cfg(feature = "alloc")]
impl CanonicalEncode for alloc::string::String {
    fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
        self.as_str().encode(writer)
    }
}

#[cfg(feature = "alloc")]
impl CanonicalDecode for alloc::string::String {
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        let len = u32::decode(reader)?;
        let len = usize::try_from(len)
            .map_err(|_| CodecError::length_overflow("byte length does not fit usize"))?;
        reader.claim_bytes(len)?;
        let bytes = read_bytes(reader, len, "string length exceeds available memory")?;
        Self::from_utf8(bytes)
            .map_err(|_| CodecError::invalid_value("invalid UTF-8 string payload"))
    }
}

impl<T: CanonicalEncode> CanonicalEncode for [T] {
    fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
        write_len(writer, self.len(), "slice length exceeds u32::MAX items")?;
        T::encode_slice(self, writer)
    }
}

#[cfg(feature = "alloc")]
impl<T: CanonicalEncode> CanonicalEncode for alloc::vec::Vec<T> {
    fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
        write_len(writer, self.len(), "vector length exceeds u32::MAX items")?;
        T::encode_slice(self, writer)
    }
}

#[cfg(feature = "alloc")]
impl<T: CanonicalDecode> CanonicalDecode for alloc::vec::Vec<T> {
    // Inlined into the caller so that, as before the budget check was added,
    // a slice-backed source stays in registers in the item loop. Without it
    // decoding a `Vec<[u8; 32]>` was about 2.5 times slower.
    #[inline]
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        let len = read_len(reader, "vector length does not fit usize")?;
        // A source may bound the items that consume no input (see
        // `SliceReader`): it refuses a count that cannot fit before any item
        // is decoded, and settles the rest after.
        let start = reader.remaining_len();
        if let Err(most) = reader.admit_items(Internal(()), len) {
            return Err(refuse_items::<T, R>(reader, most));
        }
        let items = T::decode_vec(reader, len)?;
        reader.settle_items(Internal(()), start, len)?;
        Ok(items)
    }
}

/// Returns the error for a `Vec` count the source refused, having admitted at
/// most `most` items.
///
/// Decodes only the first `most + 1` items. That fails exactly where decoding
/// every declared item would (end of input, an invalid value), so the error is
/// the one decoding reported before the source had a budget. Items that all
/// consume input always fail here, since `most + 1` of them need more than
/// the unread input. If those items all decode, too many of them consume no
/// input. Either way the work is bounded by `most`, not by the declared count.
///
/// Kept out of line and run through [`Prefix`], so it is a separate
/// instantiation of `decode_vec`: a second call to the same instantiation keeps
/// the optimizer from inlining the one on the common path, which made decoding
/// a `Vec<[u8; 32]>` about 2.5 times slower.
#[cfg(feature = "alloc")]
#[cold]
#[inline(never)]
fn refuse_items<T: CanonicalDecode, R: DecodeSource + ?Sized>(
    reader: &mut R,
    most: usize,
) -> CodecError {
    match T::decode_vec(&mut Prefix(reader), most.saturating_add(1)) {
        Ok(_) => crate::decode::unbacked_items_exceeded(),
        Err(error) => error,
    }
}

/// Source that reads through to another one, for [`refuse_items`].
///
/// Forwards reads, `remaining_len`, and the budget methods, so nested
/// collections keep spending the same budget. Only a
/// [`SliceReader`](crate::SliceReader) refuses counts, and it accepts every
/// `claim_len` and `claim_bytes`, so the defaults for those are the same.
#[cfg(feature = "alloc")]
struct Prefix<'a, R: ?Sized>(&'a mut R);

#[cfg(feature = "alloc")]
impl<R: DecodeSource + ?Sized> DecodeSource for Prefix<'_, R> {
    fn read_exact(&mut self, out: &mut [u8]) -> Result<(), CodecError> {
        self.0.read_exact(out)
    }

    fn remaining_len(&self) -> Option<usize> {
        self.0.remaining_len()
    }

    fn admit_items(&mut self, token: Internal, len: usize) -> Result<(), usize> {
        self.0.admit_items(token, len)
    }

    fn settle_items(
        &mut self,
        token: Internal,
        start: Option<usize>,
        len: usize,
    ) -> Result<(), CodecError> {
        self.0.settle_items(token, start, len)
    }
}

#[cfg(feature = "alloc")]
impl<K: CanonicalEncode, V: CanonicalEncode> CanonicalEncode
    for alloc::collections::BTreeMap<K, V>
{
    fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
        write_len(writer, self.len(), "map length exceeds u32::MAX entries")?;
        for (key, value) in self {
            key.encode(writer)?;
            value.encode(writer)?;
        }
        Ok(())
    }
}

#[cfg(feature = "alloc")]
impl<K: CanonicalDecode + Ord, V: CanonicalDecode> CanonicalDecode
    for alloc::collections::BTreeMap<K, V>
{
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        let len = read_len(reader, "map length does not fit usize")?;
        let mut entries = Self::new();
        for _ in 0..len {
            let key = K::decode(reader)?;
            if let Some((last, _)) = entries.last_key_value() {
                if key.cmp(last).is_le() {
                    return Err(CodecError::invalid_value(
                        "map keys must be strictly increasing",
                    ));
                }
            }
            let value = V::decode(reader)?;
            entries.insert(key, value);
        }
        Ok(entries)
    }
}

#[cfg(feature = "alloc")]
impl<T: CanonicalEncode> CanonicalEncode for alloc::collections::BTreeSet<T> {
    fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
        write_len(writer, self.len(), "set length exceeds u32::MAX items")?;
        for item in self {
            item.encode(writer)?;
        }
        Ok(())
    }
}

#[cfg(feature = "alloc")]
impl<T: CanonicalDecode + Ord> CanonicalDecode for alloc::collections::BTreeSet<T> {
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        let len = read_len(reader, "set length does not fit usize")?;
        let mut items = Self::new();
        for _ in 0..len {
            let item = T::decode(reader)?;
            if let Some(last) = items.last() {
                if item.cmp(last).is_le() {
                    return Err(CodecError::invalid_value(
                        "set items must be strictly increasing",
                    ));
                }
            }
            items.insert(item);
        }
        Ok(items)
    }
}

/// Writes the `u32` little-endian item count shared by slices, `Vec`,
/// `BTreeMap`, and `BTreeSet`. `overflow` is the message for a count over
/// `u32::MAX`.
fn write_len<W: EncodeSink + ?Sized>(
    writer: &mut W,
    len: usize,
    overflow: &'static str,
) -> Result<(), CodecError> {
    let len = u32::try_from(len).map_err(|_| CodecError::length_overflow(overflow))?;
    len.encode(writer)
}

/// Reads the `u32` little-endian item count shared by `Vec`, `BTreeMap`, and
/// `BTreeSet`, and claims it from the source before the caller allocates or
/// loops. `overflow` is the message for a count that does not fit `usize`.
#[cfg(feature = "alloc")]
fn read_len<R: DecodeSource + ?Sized>(
    reader: &mut R,
    overflow: &'static str,
) -> Result<usize, CodecError> {
    let len = u32::decode(reader)?;
    let len = usize::try_from(len).map_err(|_| CodecError::length_overflow(overflow))?;
    reader.claim_len(len)?;
    Ok(len)
}

/// Reads exactly `len` raw bytes into a new vector. The caller has already
/// claimed `len` from the source. `out_of_memory` is the message for a failed
/// reservation.
///
/// Memory follows the input, never the declared length alone. A source that
/// knows its unread length is checked first, so a length past the end fails
/// before anything is reserved, and the bytes are read in one call. A streaming
/// source is read in chunks of at most [`READ_CHUNK`] bytes, so the vector
/// grows only as bytes actually arrive.
#[cfg(feature = "alloc")]
fn read_bytes<R: DecodeSource + ?Sized>(
    reader: &mut R,
    len: usize,
    out_of_memory: &'static str,
) -> Result<alloc::vec::Vec<u8>, CodecError> {
    let step = match reader.remaining_len() {
        Some(remaining) if len > remaining => return Err(CodecError::unexpected_eof()),
        // Never more than the source holds, so one read cannot reserve past
        // the input even if the check above were wrong.
        Some(remaining) => remaining.max(1),
        None => READ_CHUNK,
    };

    // `len / step` full reads and one shorter tail: a single read of `len`
    // bytes for a sized source. The iterator is finite, so the loop ends on
    // its own whatever a single read does.
    let reads = core::iter::repeat_n(step, len / step)
        .chain(core::iter::once(len % step))
        .filter(|size| *size != 0);

    let mut bytes = alloc::vec::Vec::new();
    for size in reads {
        let start = bytes.len();
        bytes
            .try_reserve(size)
            .map_err(|_| CodecError::length_overflow(out_of_memory))?;
        bytes.resize(start + size, 0);
        reader.read_exact(&mut bytes[start..])?;
    }
    Ok(bytes)
}

/// Largest single read, in bytes, from a source that does not know its unread
/// length.
#[cfg(feature = "alloc")]
const READ_CHUNK: usize = 8 * 1024;

impl<T: CanonicalEncode> CanonicalEncode for Option<T> {
    fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
        match self {
            None => OPTION_NONE.encode(writer),
            Some(value) => {
                OPTION_SOME.encode(writer)?;
                value.encode(writer)
            }
        }
    }
}

impl<T: CanonicalDecode> CanonicalDecode for Option<T> {
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        match u8::decode(reader)? {
            OPTION_NONE => Ok(None),
            OPTION_SOME => T::decode(reader).map(Some),
            _ => Err(CodecError::invalid_value(
                "invalid Option tag: expected 0x00 for None or 0x01 for Some",
            )),
        }
    }
}

impl<T: CanonicalEncode, E: CanonicalEncode> CanonicalEncode for Result<T, E> {
    fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
        match self {
            Ok(value) => {
                RESULT_OK.encode(writer)?;
                value.encode(writer)
            }
            Err(error) => {
                RESULT_ERR.encode(writer)?;
                error.encode(writer)
            }
        }
    }
}

impl<T: CanonicalDecode, E: CanonicalDecode> CanonicalDecode for Result<T, E> {
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        match u8::decode(reader)? {
            RESULT_OK => T::decode(reader).map(Ok),
            RESULT_ERR => E::decode(reader).map(Err),
            _ => Err(CodecError::invalid_value(
                "invalid Result tag: expected 0x00 for Ok or 0x01 for Err",
            )),
        }
    }
}

impl<T: CanonicalEncode, const N: usize> CanonicalEncode for [T; N] {
    fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
        T::encode_slice(self, writer)
    }

    fn encode_slice<W: EncodeSink + ?Sized>(
        items: &[Self],
        writer: &mut W,
    ) -> Result<(), CodecError> {
        T::encode_slice(items.as_flattened(), writer)
    }
}

#[cfg(feature = "alloc")]
impl<T: CanonicalDecode, const N: usize> CanonicalDecode for [T; N] {
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        T::decode_array(reader)
    }
}

#[cfg(not(feature = "alloc"))]
impl<const N: usize> CanonicalDecode for [u8; N] {
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        let mut bytes = [0u8; N];
        reader.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

macro_rules! impl_tuple {
    ($($name:ident),+) => {
        impl<$($name: CanonicalEncode),+> CanonicalEncode for ($($name,)+) {
            #[allow(non_snake_case)]
            fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
                let ($($name,)+) = self;
                $($name.encode(writer)?;)+
                Ok(())
            }
        }

        impl<$($name: CanonicalDecode),+> CanonicalDecode for ($($name,)+) {
            fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
                Ok(($($name::decode(reader)?,)+))
            }
        }
    };
}

impl_tuple!(A);
impl_tuple!(A, B);
impl_tuple!(A, B, C);
impl_tuple!(A, B, C, D);

#[cfg(all(test, feature = "alloc"))]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    #[test]
    fn write_len_writes_a_u32_le_count() {
        let mut out = Vec::new();
        write_len(&mut out, 0x0102_0304, "too long").unwrap();
        assert_eq!(out, [4, 3, 2, 1]);

        let mut out = Vec::new();
        write_len(&mut out, u32::MAX as usize, "too long").unwrap();
        assert_eq!(out, [0xff; 4]);
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn write_len_rejects_a_count_over_u32_max_without_writing() {
        let mut out = Vec::new();
        let err = write_len(&mut out, u32::MAX as usize + 1, "too long").unwrap_err();
        assert_eq!(err, CodecError::length_overflow("too long"));
        assert!(out.is_empty());
    }

    #[test]
    fn read_len_reads_the_count_and_claims_it() {
        let mut reader = crate::LimitedReader::new(
            &[3, 0, 0, 0, 9],
            crate::DecodeLimits::new().with_max_total_items(5),
        );
        assert_eq!(read_len(&mut reader, "too long").unwrap(), 3);
        assert_eq!(reader.remaining(), 1);
        assert_eq!(reader.remaining_budget(), 2);
        assert_eq!(
            read_len(&mut crate::SliceReader::new(&[1, 0]), "too long").unwrap_err(),
            CodecError::unexpected_eof()
        );
    }

    /// Source that records the size of every read. `known` controls whether it
    /// reports its unread length.
    struct Recorder<'a> {
        input: &'a [u8],
        known: bool,
        reads: Vec<usize>,
    }

    impl<'a> Recorder<'a> {
        fn new(input: &'a [u8], known: bool) -> Self {
            Self {
                input,
                known,
                reads: Vec::new(),
            }
        }
    }

    impl DecodeSource for Recorder<'_> {
        fn read_exact(&mut self, out: &mut [u8]) -> Result<(), CodecError> {
            self.reads.push(out.len());
            let (head, rest) = self
                .input
                .split_at_checked(out.len())
                .ok_or_else(CodecError::unexpected_eof)?;
            out.copy_from_slice(head);
            self.input = rest;
            Ok(())
        }

        fn remaining_len(&self) -> Option<usize> {
            self.known.then_some(self.input.len())
        }
    }

    fn pattern(len: usize) -> Vec<u8> {
        (0..len).map(|i| i.to_le_bytes()[0]).collect()
    }

    #[test]
    fn read_bytes_reads_a_sized_source_in_one_call() {
        let input = pattern(3 * READ_CHUNK + 5);
        for len in [1, READ_CHUNK - 1, READ_CHUNK, READ_CHUNK + 1, input.len()] {
            let mut reader = Recorder::new(&input, true);
            assert_eq!(read_bytes(&mut reader, len, "oom").unwrap(), input[..len]);
            assert_eq!(reader.reads, [len]);
            assert_eq!(reader.input.len(), input.len() - len);
        }
    }

    #[test]
    fn read_bytes_reads_a_streaming_source_in_chunks() {
        let input = pattern(3 * READ_CHUNK + 5);
        let cases: [(usize, &[usize]); 6] = [
            (1, &[1]),
            (READ_CHUNK - 1, &[READ_CHUNK - 1]),
            (READ_CHUNK, &[READ_CHUNK]),
            (READ_CHUNK + 1, &[READ_CHUNK, 1]),
            (2 * READ_CHUNK, &[READ_CHUNK, READ_CHUNK]),
            (3 * READ_CHUNK + 5, &[READ_CHUNK, READ_CHUNK, READ_CHUNK, 5]),
        ];
        for (len, reads) in cases {
            let mut reader = Recorder::new(&input, false);
            assert_eq!(read_bytes(&mut reader, len, "oom").unwrap(), input[..len]);
            assert_eq!(reader.reads, reads);
        }
    }

    #[test]
    fn read_bytes_of_zero_length_reads_nothing() {
        for known in [true, false] {
            let mut reader = Recorder::new(&[1, 2, 3], known);
            assert_eq!(read_bytes(&mut reader, 0, "oom").unwrap(), []);
            assert!(reader.reads.is_empty());
        }
    }

    #[test]
    fn read_bytes_rejects_a_length_past_a_sized_source_without_reading() {
        let input = pattern(10);
        let mut reader = Recorder::new(&input, true);
        assert_eq!(
            read_bytes(&mut reader, 11, "oom").unwrap_err(),
            CodecError::unexpected_eof()
        );
        assert!(reader.reads.is_empty());
        // The bound itself is accepted.
        assert_eq!(read_bytes(&mut reader, 10, "oom").unwrap(), input);
    }

    #[test]
    fn read_bytes_follows_a_streaming_source_not_the_declared_length() {
        // The source holds one chunk and a half but the caller asks for a
        // megabyte. Only the reads that the input can back are attempted: one
        // full chunk, then the chunk that hits the end.
        let input = pattern(READ_CHUNK + 100);
        let mut reader = Recorder::new(&input, false);
        assert_eq!(
            read_bytes(&mut reader, 1 << 20, "oom").unwrap_err(),
            CodecError::unexpected_eof()
        );
        assert_eq!(reader.reads, [READ_CHUNK, READ_CHUNK]);
    }
}
