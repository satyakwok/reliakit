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

    /// Admits a declared `Vec` item count before the items are decoded.
    ///
    /// Internal to this crate, like [`settle_items`](Self::settle_items): the
    /// token type cannot be named outside it, so neither method can be called
    /// or overridden elsewhere. Returns `Err(most)` when the source refuses
    /// `len`, where `most` is the largest count it would have admitted. The
    /// default admits every count. [`SliceReader`] bounds the items that
    /// consume no input; see its docs.
    #[doc(hidden)]
    fn admit_items(&mut self, token: internal::Internal, len: usize) -> Result<(), usize> {
        let _ = (token, len);
        Ok(())
    }

    /// Settles an admitted `Vec` of `len` items after they decoded, given
    /// [`remaining_len`](Self::remaining_len) as it was before the first item.
    ///
    /// Internal to this crate; see [`admit_items`](Self::admit_items). The
    /// default accepts every `Vec`.
    #[doc(hidden)]
    fn settle_items(
        &mut self,
        token: internal::Internal,
        start: Option<usize>,
        len: usize,
    ) -> Result<(), CodecError> {
        let _ = (token, start, len);
        Ok(())
    }
}

/// Holds the token that keeps [`DecodeSource::admit_items`] and
/// [`DecodeSource::settle_items`] internal.
/// The module is private, so code outside this crate cannot name the token,
/// and its field is crate-private, so it cannot be built elsewhere either.
pub(crate) mod internal {
    /// Unnameable token for crate-internal trait methods.
    #[derive(Debug, Clone, Copy)]
    pub struct Internal(pub(crate) ());
}

/// How many `Vec` items that consume no input one [`SliceReader`] accepts, such
/// as the items of a `Vec<[u8; 0]>`.
///
/// It equals [`DecodeLimits::new`]'s `max_total_items`, so input that decodes
/// under the default limits never reaches it.
pub(crate) const UNBACKED_ITEM_BUDGET: usize = DecodeLimits::new().max_total_items();

/// Error for more `Vec` items that consume no input than a [`SliceReader`]
/// accepts.
pub(crate) const fn unbacked_items_exceeded() -> CodecError {
    CodecError::limit_exceeded("too many collection items that consume no input")
}

/// Trait for strict canonical binary decoding.
pub trait CanonicalDecode: Sized {
    /// Decodes `Self` from `reader` using the crate's canonical binary format.
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError>;

    /// Decodes exactly `len` consecutive items, with no length prefix.
    ///
    /// The built-in `Vec<T>` decoder calls this after it has read its `u32`
    /// item count and announced it with [`DecodeSource::claim_len`]. The
    /// default decodes one item at a time, so existing implementations keep
    /// working unchanged. `u8` overrides it to fill the vector with bulk
    /// [`DecodeSource::read_exact`] calls.
    ///
    /// `len` may come from untrusted input. An implementation must not reserve
    /// memory for `len` items up front: the default starts from a small
    /// capacity bounded by a fixed byte budget and by the unread input, then
    /// grows only as items are actually decoded. An override must accept
    /// exactly the bytes that decoding each item in order would accept.
    #[cfg(feature = "alloc")]
    fn decode_vec<R: DecodeSource + ?Sized>(
        reader: &mut R,
        len: usize,
    ) -> Result<alloc::vec::Vec<Self>, CodecError> {
        let capacity = initial_capacity(len, core::mem::size_of::<Self>(), reader.remaining_len());
        let mut items = alloc::vec::Vec::with_capacity(capacity);
        for _ in 0..len {
            items.push(Self::decode(reader)?);
        }
        Ok(items)
    }

    /// Decodes exactly `N` consecutive items into an array.
    ///
    /// The built-in `[T; N]` decoder calls this. The default collects the
    /// items through [`decode_vec`](Self::decode_vec). `u8` overrides it to
    /// fill the array with a single [`DecodeSource::read_exact`] and no heap
    /// allocation.
    #[cfg(feature = "alloc")]
    fn decode_array<R: DecodeSource + ?Sized, const N: usize>(
        reader: &mut R,
    ) -> Result<[Self; N], CodecError> {
        match Self::decode_vec(reader, N)?.try_into() {
            Ok(array) => Ok(array),
            Err(_) => Err(CodecError::invalid_value("decoded array length mismatch")),
        }
    }
}

/// Memory, in bytes, that a `Vec<T>` decoder may reserve before it has decoded
/// a single item.
#[cfg(feature = "alloc")]
const INITIAL_CAPACITY_BYTES: usize = 64 * 1024;

/// Returns how many items a `Vec<T>` decoder may reserve up front for a
/// declared count of `len` items of `item_size` bytes each in memory.
///
/// The result never exceeds `len`, never exceeds the unread input length when
/// the source knows it, and never asks for more than
/// [`INITIAL_CAPACITY_BYTES`] of memory. A hostile count therefore costs at
/// most that fixed budget before the input runs out.
#[cfg(feature = "alloc")]
fn initial_capacity(len: usize, item_size: usize, remaining: Option<usize>) -> usize {
    let budget = INITIAL_CAPACITY_BYTES / item_size.max(1);
    len.min(budget).min(remaining.unwrap_or(budget))
}

/// Decode source backed by an immutable byte slice.
///
/// `SliceReader` enforces no [`DecodeLimits`], with one exception that keeps
/// decoding time bounded by the input. A `Vec` item that consumes no input
/// (for example an item of a `Vec<[u8; 0]>`, or of a handwritten type whose
/// encoding is empty) is cheap to declare: four bytes can declare `u32::MAX` of
/// them. Across everything decoded from one reader, at most `1_048_576` such
/// items are accepted, the default [`DecodeLimits::max_total_items`]. Past
/// that, decoding fails with
/// [`CodecErrorKind::LimitExceeded`](crate::CodecErrorKind::LimitExceeded).
/// A count that cannot fit in the unread input and what is left of that
/// budget stops after that many items, so it costs no more than they do and
/// fails as before if it runs past the end of the input. Items that consume
/// input are not counted, and input that decodes under the default limits
/// never reaches this bound.
#[derive(Debug, Clone)]
pub struct SliceReader<'a> {
    input: &'a [u8],
    offset: usize,
    /// `Vec` items that consume no input still accepted.
    unbacked_items: usize,
}

impl<'a> SliceReader<'a> {
    /// Creates a new reader over `input`.
    pub const fn new(input: &'a [u8]) -> Self {
        Self {
            input,
            offset: 0,
            unbacked_items: UNBACKED_ITEM_BUDGET,
        }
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
    #[inline]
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

    fn admit_items(&mut self, token: internal::Internal, len: usize) -> Result<(), usize> {
        let _ = token;
        // Each item that consumes input takes at least one unread byte, so a
        // count past this needs more input-free items than the budget allows.
        let most = self.remaining().saturating_add(self.unbacked_items);
        if len > most { Err(most) } else { Ok(()) }
    }

    fn settle_items(
        &mut self,
        token: internal::Internal,
        start: Option<usize>,
        len: usize,
    ) -> Result<(), CodecError> {
        let _ = token;
        // Items not backed by a consumed byte. Nested collections settled
        // their own items while this one decoded.
        let consumed = start.unwrap_or(0).saturating_sub(self.remaining());
        let unbacked = len.saturating_sub(consumed);
        self.unbacked_items = self
            .unbacked_items
            .checked_sub(unbacked)
            .ok_or_else(unbacked_items_exceeded)?;
        Ok(())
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
    #[inline]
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

#[cfg(all(test, feature = "alloc"))]
mod tests {
    use super::*;

    #[test]
    fn initial_capacity_is_bounded_by_count_budget_and_input() {
        // Small counts are reserved exactly.
        assert_eq!(initial_capacity(3, 8, None), 3);
        assert_eq!(initial_capacity(3, 8, Some(100)), 3);
        // A huge count is cut down to the fixed byte budget.
        assert_eq!(initial_capacity(usize::MAX, 8, None), 8 * 1024);
        assert_eq!(initial_capacity(usize::MAX, 1, None), 64 * 1024);
        assert_eq!(initial_capacity(usize::MAX, 64 * 1024, None), 1);
        assert_eq!(initial_capacity(usize::MAX, 64 * 1024 + 1, None), 0);
        // Zero-sized items count as one byte so the budget stays finite.
        assert_eq!(initial_capacity(usize::MAX, 0, None), 64 * 1024);
        // The unread input bounds the reservation too.
        assert_eq!(initial_capacity(usize::MAX, 8, Some(5)), 5);
        assert_eq!(initial_capacity(usize::MAX, 8, Some(0)), 0);
        assert_eq!(initial_capacity(usize::MAX, 8, Some(usize::MAX)), 8 * 1024);
    }
}
