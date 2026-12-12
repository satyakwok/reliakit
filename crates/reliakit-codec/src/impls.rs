//! Canonical implementations for Rust primitive and standard library types.

use crate::format::{BOOL_FALSE, BOOL_TRUE, OPTION_NONE, OPTION_SOME, RESULT_ERR, RESULT_OK};
use crate::{CanonicalDecode, CanonicalEncode, CodecError, DecodeSource, EncodeSink};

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
}

impl CanonicalDecode for u8 {
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        let mut byte = [0u8; 1];
        reader.read_exact(&mut byte)?;
        Ok(byte[0])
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
        let bytes = read_len_prefixed_bytes(reader, "string")?;
        Self::from_utf8(bytes)
            .map_err(|_| CodecError::invalid_value("invalid UTF-8 string payload"))
    }
}

#[cfg(feature = "alloc")]
impl<T: CanonicalEncode> CanonicalEncode for alloc::vec::Vec<T> {
    fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
        write_len(writer, self.len(), "vector length exceeds u32::MAX items")?;
        for item in self {
            item.encode(writer)?;
        }
        Ok(())
    }
}

#[cfg(feature = "alloc")]
impl<T: CanonicalDecode> CanonicalDecode for alloc::vec::Vec<T> {
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        let len = read_len(reader, "vector length does not fit usize")?;
        let mut items = alloc::vec::Vec::new();
        for _ in 0..len {
            items.push(T::decode(reader)?);
        }
        Ok(items)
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

/// Writes the `u32` little-endian item count shared by `Vec`, `BTreeMap`, and
/// `BTreeSet`. `overflow` is the message for a count over `u32::MAX`.
#[cfg(feature = "alloc")]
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

#[cfg(feature = "alloc")]
fn read_len_prefixed_bytes<R: DecodeSource + ?Sized>(
    reader: &mut R,
    context: &'static str,
) -> Result<alloc::vec::Vec<u8>, CodecError> {
    const CHUNK_SIZE: usize = 8 * 1024;

    let len = u32::decode(reader)?;
    let len = usize::try_from(len)
        .map_err(|_| CodecError::length_overflow("byte length does not fit usize"))?;
    reader.claim_bytes(len)?;

    if let Some(remaining) = reader.remaining_len() {
        if len > remaining {
            return Err(CodecError::unexpected_eof());
        }
    }

    let mut bytes = alloc::vec::Vec::new();
    let mut remaining = len;
    while remaining != 0 {
        let chunk_len = remaining.min(CHUNK_SIZE);
        bytes.try_reserve_exact(chunk_len).map_err(|_| {
            CodecError::length_overflow(match context {
                "string" => "string length exceeds available memory",
                _ => "byte length exceeds available memory",
            })
        })?;

        let start = bytes.len();
        bytes.resize(start + chunk_len, 0);
        reader.read_exact(&mut bytes[start..])?;
        remaining -= chunk_len;
    }

    Ok(bytes)
}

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
        for item in self {
            item.encode(writer)?;
        }
        Ok(())
    }
}

#[cfg(feature = "alloc")]
impl<T: CanonicalDecode, const N: usize> CanonicalDecode for [T; N] {
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        let mut items = alloc::vec::Vec::with_capacity(N);
        for _ in 0..N {
            items.push(T::decode(reader)?);
        }
        match items.try_into() {
            Ok(array) => Ok(array),
            Err(_) => Err(CodecError::invalid_value("decoded array length mismatch")),
        }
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
}
