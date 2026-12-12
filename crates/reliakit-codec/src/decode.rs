//! Decoding traits and sources.

use crate::CodecError;

/// Source for canonical encoded bytes.
pub trait DecodeSource {
    /// Reads exactly enough bytes to fill `out` or returns an error.
    fn read_exact(&mut self, out: &mut [u8]) -> Result<(), CodecError>;

    /// Returns the unread byte count when the source can know it cheaply.
    ///
    /// Streaming sources may return `None`. Slice-backed sources return
    /// `Some(_)`, allowing decoders to reject impossible length prefixes before
    /// allocating.
    fn remaining_len(&self) -> Option<usize> {
        None
    }

    /// Announces a decoded item count before the decoder acts on it.
    ///
    /// The built-in `Vec`, `BTreeMap`, and `BTreeSet` decoders call this right
    /// after reading their `u32` count and before allocating or looping.
    /// Returning an error aborts the decode.
    ///
    /// The default accepts every count, so sources that do not override it
    /// behave as before. [`LimitedReader`] overrides it to enforce
    /// [`DecodeLimits`]. Handwritten decoders that read their own item count
    /// should call it too.
    fn claim_len(&mut self, len: usize) -> Result<(), CodecError> {
        let _ = len;
        Ok(())
    }

    /// Announces a decoded byte length before the decoder acts on it.
    ///
    /// The built-in `String` decoder calls this right after reading its `u32`
    /// byte length and before reserving memory. Returning an error aborts the
    /// decode.
    ///
    /// The default accepts every length. [`LimitedReader`] overrides it to
    /// enforce [`DecodeLimits::max_bytes`]. Handwritten decoders that read a
    /// length-prefixed byte payload should call it too.
    fn claim_bytes(&mut self, len: usize) -> Result<(), CodecError> {
        let _ = len;
        Ok(())
    }
}

/// Trait for strict canonical binary decoding.
pub trait CanonicalDecode: Sized {
    /// Decodes `Self` from `reader` using the crate's canonical binary format.
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError>;
}

/// Decode source backed by an immutable byte slice.
#[derive(Debug, Clone)]
pub struct SliceReader<'a> {
    input: &'a [u8],
    offset: usize,
}

impl<'a> SliceReader<'a> {
    /// Creates a new reader over `input`.
    pub const fn new(input: &'a [u8]) -> Self {
        Self { input, offset: 0 }
    }

    /// Returns the number of unread bytes.
    pub const fn remaining(&self) -> usize {
        self.input.len() - self.offset
    }

    /// Returns `true` if all bytes have been consumed.
    pub const fn is_empty(&self) -> bool {
        self.remaining() == 0
    }
}

impl DecodeSource for SliceReader<'_> {
    fn read_exact(&mut self, out: &mut [u8]) -> Result<(), CodecError> {
        let end = self
            .offset
            .checked_add(out.len())
            .ok_or_else(|| CodecError::length_overflow("read offset overflow"))?;
        let bytes = self
            .input
            .get(self.offset..end)
            .ok_or_else(CodecError::unexpected_eof)?;
        out.copy_from_slice(bytes);
        self.offset = end;
        Ok(())
    }

    fn remaining_len(&self) -> Option<usize> {
        Some(self.remaining())
    }
}

/// Bounds on what one decode of untrusted input may claim.
///
/// Enforced by [`LimitedReader`] and the `*_with_limits` helpers. A length
/// prefix is checked before anything is allocated or iterated, so a hostile
/// prefix fails fast.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DecodeLimits {
    /// Largest accepted item count for one `Vec`, `BTreeMap`, or `BTreeSet`.
    pub max_len: usize,
    /// Largest accepted byte length for one `String` or other length-prefixed
    /// byte payload. Bytes do not count against
    /// [`max_total_items`](Self::max_total_items).
    pub max_bytes: usize,
    /// Budget for the sum of all item counts in one decode, nested
    /// collections included.
    pub max_total_items: usize,
}

impl DecodeLimits {
    /// Default [`max_len`](Self::max_len): 65 536.
    pub const DEFAULT_MAX_LEN: usize = 1 << 16;
    /// Default [`max_bytes`](Self::max_bytes): 1 MiB.
    pub const DEFAULT_MAX_BYTES: usize = 1 << 20;
    /// Default [`max_total_items`](Self::max_total_items): 1 048 576.
    pub const DEFAULT_MAX_TOTAL_ITEMS: usize = 1 << 20;

    /// Creates limits with the given per-collection item cap, per-payload
    /// byte cap, and total item budget.
    pub const fn new(max_len: usize, max_bytes: usize, max_total_items: usize) -> Self {
        Self {
            max_len,
            max_bytes,
            max_total_items,
        }
    }
}

impl Default for DecodeLimits {
    /// [`DEFAULT_MAX_LEN`](Self::DEFAULT_MAX_LEN) items per collection,
    /// [`DEFAULT_MAX_BYTES`](Self::DEFAULT_MAX_BYTES) per byte payload, and
    /// [`DEFAULT_MAX_TOTAL_ITEMS`](Self::DEFAULT_MAX_TOTAL_ITEMS) items in
    /// total.
    fn default() -> Self {
        Self::new(
            Self::DEFAULT_MAX_LEN,
            Self::DEFAULT_MAX_BYTES,
            Self::DEFAULT_MAX_TOTAL_ITEMS,
        )
    }
}

/// Slice-backed decode source that enforces [`DecodeLimits`].
///
/// Reads behave exactly like [`SliceReader`]; only
/// [`claim_len`](DecodeSource::claim_len) and
/// [`claim_bytes`](DecodeSource::claim_bytes) differ. A rejected length reports
/// [`CodecErrorKind::LimitExceeded`](crate::CodecErrorKind::LimitExceeded).
#[derive(Debug, Clone)]
pub struct LimitedReader<'a> {
    inner: SliceReader<'a>,
    max_len: usize,
    max_bytes: usize,
    budget: usize,
}

impl<'a> LimitedReader<'a> {
    /// Creates a new reader over `input` bounded by `limits`.
    pub const fn new(input: &'a [u8], limits: DecodeLimits) -> Self {
        Self {
            inner: SliceReader::new(input),
            max_len: limits.max_len,
            max_bytes: limits.max_bytes,
            budget: limits.max_total_items,
        }
    }

    /// Returns the number of unread bytes.
    pub const fn remaining(&self) -> usize {
        self.inner.remaining()
    }

    /// Returns `true` if all bytes have been consumed.
    pub const fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// Returns what is left of the `max_total_items` budget.
    pub const fn remaining_budget(&self) -> usize {
        self.budget
    }
}

impl DecodeSource for LimitedReader<'_> {
    fn read_exact(&mut self, out: &mut [u8]) -> Result<(), CodecError> {
        self.inner.read_exact(out)
    }

    fn remaining_len(&self) -> Option<usize> {
        self.inner.remaining_len()
    }

    fn claim_len(&mut self, len: usize) -> Result<(), CodecError> {
        if len > self.max_len {
            return Err(CodecError::limit_exceeded(
                "item count exceeds DecodeLimits::max_len",
            ));
        }
        self.budget = self.budget.checked_sub(len).ok_or_else(|| {
            CodecError::limit_exceeded("decode exceeds DecodeLimits::max_total_items")
        })?;
        Ok(())
    }

    fn claim_bytes(&mut self, len: usize) -> Result<(), CodecError> {
        if len > self.max_bytes {
            return Err(CodecError::limit_exceeded(
                "byte length exceeds DecodeLimits::max_bytes",
            ));
        }
        Ok(())
    }
}
