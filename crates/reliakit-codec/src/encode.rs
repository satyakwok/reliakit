//! Encoding traits and sinks.

use crate::CodecError;

/// Destination for canonical encoded bytes.
pub trait EncodeSink {
    /// Writes all bytes to the sink or returns an error.
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), CodecError>;
}

/// Trait for deterministic canonical binary encoding.
pub trait CanonicalEncode {
    /// Encodes `self` into `writer` using the crate's canonical binary format.
    fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError>;

    /// Encodes every item of `items` in order, with no length prefix.
    ///
    /// The built-in `Vec<T>`, `[T]`, and `[T; N]` encoders call this for their
    /// items. The default encodes one item at a time, so existing
    /// implementations keep working unchanged. `u8` overrides it to write the
    /// whole slice with a single [`EncodeSink::write_all`], and `[T; N]`
    /// forwards to its item type, so `Vec<u8>`, `[u8; N]`, and `Vec<[u8; N]>`
    /// are written in one call.
    ///
    /// An override must write exactly the bytes that encoding each item in
    /// order would write. The wire format does not depend on which path ran.
    fn encode_slice<W: EncodeSink + ?Sized>(
        items: &[Self],
        writer: &mut W,
    ) -> Result<(), CodecError>
    where
        Self: Sized,
    {
        for item in items {
            item.encode(writer)?;
        }
        Ok(())
    }
}

#[cfg(feature = "alloc")]
impl EncodeSink for alloc::vec::Vec<u8> {
    #[inline]
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), CodecError> {
        self.extend_from_slice(bytes);
        Ok(())
    }
}

#[cfg(feature = "std")]
impl<T: std::io::Write> EncodeSink for std::io::BufWriter<T> {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), CodecError> {
        std::io::Write::write_all(self, bytes).map_err(|_| CodecError::write_failed())
    }
}
