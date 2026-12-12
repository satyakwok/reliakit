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

/// Resource limits enforced while decoding untrusted input.
///
/// Enforced by [`LimitedReader`] and the `*_with_limits` helpers. A length
/// prefix is checked before anything is allocated or iterated, so a hostile
/// prefix fails fast. Limits bound *logical* decoded data (item counts and
/// byte lengths), not exact allocator memory.
///
/// Pick a profile with [`new`](Self::new), [`conservative`](Self::conservative),
/// or [`permissive`](Self::permissive), adjust individual limits with the
/// `with_*` builder methods, and read current values with the matching
/// accessors.
///
/// ```
/// use reliakit_codec::DecodeLimits;
///
/// let limits = DecodeLimits::conservative().with_max_bytes(256);
/// assert_eq!(limits.max_bytes(), 256);
/// assert_eq!(limits.max_len(), 4_096);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeLimits {
    max_len: usize,
    max_bytes: usize,
    max_total_items: usize,
}

impl DecodeLimits {
    /// The default limits: moderate values suitable for untrusted input.
    ///
    /// `65_536` items per collection, `1 MiB` per string, `1_048_576` total
    /// items.
    pub const fn new() -> Self {
        Self {
            max_len: 1 << 16,
            max_bytes: 1 << 20,
            max_total_items: 1 << 20,
        }
    }

    /// A tighter profile for small, low-trust payloads (e.g. tokens, webhooks).
    ///
    /// `4_096` items per collection, `16 KiB` per string, `16_384` total items.
    pub const fn conservative() -> Self {
        Self {
            max_len: 4_096,
            max_bytes: 16 << 10,
            max_total_items: 16_384,
        }
    }

    /// A looser profile for larger trusted payloads. Still explicit and finite.
    ///
    /// `5_000_000` items per collection, `16 MiB` per string, `10_000_000`
    /// total items.
    pub const fn permissive() -> Self {
        Self {
            max_len: 5_000_000,
            max_bytes: 16 << 20,
            max_total_items: 10_000_000,
        }
    }

    /// Maximum number of items in a single `Vec`, `BTreeMap`, or `BTreeSet`.
    pub const fn max_len(&self) -> usize {
        self.max_len
    }

    /// Maximum size of a single `String` or other length-prefixed byte
    /// payload, in bytes. Bytes do not count against
    /// [`max_total_items`](Self::max_total_items).
    pub const fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Maximum total number of collection items across one decode, nested
    /// collections included.
    pub const fn max_total_items(&self) -> usize {
        self.max_total_items
    }

    /// Sets [`max_len`](Self::max_len).
    pub const fn with_max_len(mut self, value: usize) -> Self {
        self.max_len = value;
        self
    }

    /// Sets [`max_bytes`](Self::max_bytes).
    pub const fn with_max_bytes(mut self, value: usize) -> Self {
        self.max_bytes = value;
        self
    }

    /// Sets [`max_total_items`](Self::max_total_items).
    pub const fn with_max_total_items(mut self, value: usize) -> Self {
        self.max_total_items = value;
        self
    }
}

impl Default for DecodeLimits {
    fn default() -> Self {
        Self::new()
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
            max_len: limits.max_len(),
            max_bytes: limits.max_bytes(),
            budget: limits.max_total_items(),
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
