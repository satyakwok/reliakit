//! One-shot chunking of a byte slice.

use core::borrow::Borrow;
use core::fmt;
use core::iter::FusedIterator;
use core::ops::Range;

use crate::config::ChunkConfig;
use crate::table::GearTable;

/// The sizes and masks of one configuration, ready for scanning.
#[derive(Clone, Copy)]
pub(crate) struct Params {
    pub(crate) min: usize,
    pub(crate) avg: usize,
    pub(crate) max: usize,
    pub(crate) strict: u64,
    pub(crate) loose: u64,
}

impl Params {
    pub(crate) const fn new(config: &ChunkConfig) -> Self {
        let (strict, loose) = config.masks();
        Self {
            min: config.min() as usize,
            avg: config.avg() as usize,
            max: config.max() as usize,
            strict,
            loose,
        }
    }
}

/// Scans `region` two bytes at a time and returns the index of the first cut.
///
/// `base` is the index of `region[0]` inside the chunk. The first byte of a
/// pair is hashed with the table entry shifted left by one and tested against
/// the mask shifted left by one; the second is hashed and tested unshifted. A
/// trailing single byte is left alone, so a pair is only ever tested whole.
fn scan(region: &[u8], base: usize, hash: &mut u64, mask: u64, gear: &[u64; 256]) -> Option<usize> {
    let shifted_mask = mask << 1;
    let mut at = base;
    for pair in region.chunks_exact(2) {
        *hash = (*hash << 2).wrapping_add(gear[usize::from(pair[0])] << 1);
        if *hash & shifted_mask == 0 {
            return Some(at);
        }
        *hash = hash.wrapping_add(gear[usize::from(pair[1])]);
        if *hash & mask == 0 {
            return Some(at + 1);
        }
        at += 2;
    }
    None
}

/// The length of the chunk at the head of `source`.
///
/// Returns 0 only for an empty `source`. `source` is taken to be everything
/// that is left of the input: if it is shorter than `max`, its end is the end
/// of the input.
pub(crate) fn cut_len(source: &[u8], params: &Params, gear: &[u64; 256]) -> usize {
    let window = source.len().min(params.max);
    let center = params.avg.min(window) & !1;
    let end = window & !1;
    let mut hash = 0u64;
    // Bytes before `min` are not hashed. When the window is not longer than
    // `min`, both ranges below are empty or out of order and nothing is scanned.
    let strict = source.get(params.min..center).unwrap_or_default();
    if let Some(cut) = scan(strict, params.min, &mut hash, params.strict, gear) {
        return cut;
    }
    let loose = source.get(center..end).unwrap_or_default();
    if let Some(cut) = scan(loose, center, &mut hash, params.loose, gear) {
        return cut;
    }
    window
}

/// One chunk of a slice: where it starts and how long it is.
///
/// ```
/// use reliakit_chunk::{chunks, ChunkConfig, GearTable};
///
/// let data = [0u8; 3000];
/// let config = ChunkConfig::new(64, 256, 1024)?;
/// let first = chunks(&data, &config, &GearTable::DEFAULT).next().unwrap();
/// assert_eq!(first.offset(), 0);
/// assert_eq!(first.len(), 1024);
/// assert_eq!(&data[first.range()], &data[..1024]);
/// # Ok::<(), reliakit_chunk::ChunkConfigError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chunk {
    offset: usize,
    len: usize,
}

impl Chunk {
    /// A chunk of `len` bytes at `offset`, for the other chunkers in the crate.
    pub(crate) const fn from_parts(offset: usize, len: usize) -> Self {
        Self { offset, len }
    }

    /// The offset of the first byte of the chunk in the slice.
    ///
    /// ```
    /// use reliakit_chunk::{chunks, ChunkConfig, GearTable};
    ///
    /// let data = [0u8; 40_000];
    /// let offsets: Vec<u64> = chunks(&data, &ChunkConfig::avg_4k(), &GearTable::DEFAULT)
    ///     .map(|chunk| chunk.offset())
    ///     .collect();
    /// assert_eq!(offsets, [0, 16384, 32768]);
    /// ```
    pub const fn offset(&self) -> u64 {
        self.offset as u64
    }

    /// The length of the chunk in bytes. Never 0.
    ///
    /// ```
    /// use reliakit_chunk::{chunks, ChunkConfig, GearTable};
    ///
    /// let data = [0u8; 40_000];
    /// let lens: Vec<usize> = chunks(&data, &ChunkConfig::avg_4k(), &GearTable::DEFAULT)
    ///     .map(|chunk| chunk.len())
    ///     .collect();
    /// assert_eq!(lens, [16384, 16384, 7232]);
    /// ```
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Whether the chunk holds no bytes. Always `false` for a chunk returned by
    /// [`chunks`]: an empty input gives no chunk at all.
    ///
    /// ```
    /// use reliakit_chunk::{chunks, ChunkConfig, GearTable};
    ///
    /// let data = [0u8; 10];
    /// let chunk = chunks(&data, &ChunkConfig::avg_4k(), &GearTable::DEFAULT).next().unwrap();
    /// assert!(!chunk.is_empty());
    /// ```
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The chunk as a range of the slice: `offset..offset + len`.
    ///
    /// ```
    /// use reliakit_chunk::{chunks, ChunkConfig, GearTable};
    ///
    /// let data = [0u8; 40_000];
    /// let last = chunks(&data, &ChunkConfig::avg_4k(), &GearTable::DEFAULT).last().unwrap();
    /// assert_eq!(last.range(), 32768..40_000);
    /// ```
    pub const fn range(&self) -> Range<usize> {
        self.offset..self.offset + self.len
    }
}

/// Splits `data` into chunks.
///
/// `data` is treated as the whole input. Nothing is allocated and nothing is
/// copied: the iterator yields the position of each chunk.
///
/// An empty slice gives no chunks, and a slice no longer than `min` gives one.
/// The last chunk may be shorter than `min`; every other chunk is at least
/// `min` bytes, and every chunk is at most `max` bytes.
///
/// `table` can be a reference or an owned table, see [`Chunker`](crate::Chunker).
///
/// ```
/// use reliakit_chunk::{chunks, ChunkConfig, GearTable};
///
/// let data: Vec<u8> = (0..200_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
/// let config = ChunkConfig::avg_4k();
///
/// let mut rebuilt = Vec::new();
/// for chunk in chunks(&data, &config, &GearTable::DEFAULT) {
///     assert!(chunk.len() <= config.max() as usize);
///     rebuilt.extend_from_slice(&data[chunk.range()]);
/// }
/// assert_eq!(rebuilt, data);
/// ```
pub fn chunks<'a, T>(data: &'a [u8], config: &ChunkConfig, table: T) -> Chunks<'a, T>
where
    T: Borrow<GearTable>,
{
    Chunks {
        rest: data,
        offset: 0,
        config: *config,
        params: Params::new(config),
        table,
    }
}

/// The iterator returned by [`chunks`].
///
/// ```
/// use reliakit_chunk::{chunks, ChunkConfig, GearTable};
///
/// let data = [0u8; 100];
/// let mut iter = chunks(&data, &ChunkConfig::avg_4k(), &GearTable::DEFAULT);
/// assert_eq!(iter.size_hint(), (1, Some(1)));
/// assert_eq!(iter.next().map(|chunk| chunk.len()), Some(100));
/// assert!(iter.next().is_none());
/// ```
pub struct Chunks<'a, T> {
    rest: &'a [u8],
    offset: usize,
    config: ChunkConfig,
    params: Params,
    table: T,
}

impl<T: Borrow<GearTable>> Iterator for Chunks<'_, T> {
    type Item = Chunk;

    fn next(&mut self) -> Option<Chunk> {
        if self.rest.is_empty() {
            return None;
        }
        // `cut_len` never returns 0 for a non-empty slice. Taking at least one
        // byte anyway means the iterator ends by construction.
        let len = cut_len(self.rest, &self.params, self.table.borrow().entries()).max(1);
        let chunk = Chunk {
            offset: self.offset,
            len,
        };
        self.rest = self.rest.get(len..).unwrap_or_default();
        self.offset += len;
        Some(chunk)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let most = self.rest.len().div_ceil(self.params.min);
        (usize::from(!self.rest.is_empty()), Some(most))
    }
}

impl<T: Borrow<GearTable>> FusedIterator for Chunks<'_, T> {}

impl<T> fmt::Debug for Chunks<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Chunks")
            .field("config", &self.config)
            .field("offset", &self.offset)
            .field("remaining", &self.rest.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::format;
    use std::vec::Vec;

    fn params(min: u32, avg: u32, max: u32) -> Params {
        Params::new(&ChunkConfig::new(min, avg, max).expect("valid sizes"))
    }

    fn zero_table() -> [u64; 256] {
        [0; 256]
    }

    /// Byte 1 adds nothing, so it hits when it is the first byte hashed.
    /// Byte 0 adds all ones, which keeps every mask bit set for the first few
    /// pairs: the hash after `n` pairs of zeros is `1 - 4^n`.
    fn first_one_hits() -> [u64; 256] {
        let mut gear = [u64::MAX; 256];
        gear[1] = 0;
        gear
    }

    #[test]
    fn params_copy_sizes_and_masks() {
        let config = ChunkConfig::new(64, 256, 1024).expect("valid sizes");
        let params = Params::new(&config);
        assert_eq!((params.min, params.avg, params.max), (64, 256, 1024));
        assert_eq!((params.strict, params.loose), config.masks());
        assert_ne!(params.strict, params.loose);
    }

    #[test]
    fn scan_tests_the_first_byte_of_a_pair_shifted() {
        // gear[1] = 0 keeps the hash at 0, so the very first byte hits.
        let gear = first_one_hits();
        let mut hash = 0;
        assert_eq!(scan(&[1, 9, 9, 9], 10, &mut hash, 0b110, &gear), Some(10));
        assert_eq!(hash, 0);
    }

    #[test]
    fn scan_tests_the_second_byte_of_a_pair_unshifted() {
        // The first byte adds 1 << 1 = 2, which the shifted mask (2) sees: no
        // hit. The second adds 2, giving 4, which the plain mask (1) does not
        // see: a hit on the second byte.
        let mut gear = [0u64; 256];
        gear[7] = 1;
        gear[8] = 2;
        let mut hash = 0;
        assert_eq!(scan(&[7, 8], 100, &mut hash, 1, &gear), Some(101));
        assert_eq!(hash, 4);
    }

    #[test]
    fn scan_carries_the_hash_across_pairs_with_a_two_bit_shift() {
        let mut gear = [0u64; 256];
        gear[1] = 1;
        let mut hash = 0;
        // Pair one: 0 << 2 + 2 = 2, then + 1 = 3. Pair two: 3 << 2 + 2 = 14,
        // then + 1 = 15. No bit of the mask is ever clear, so nothing hits.
        assert_eq!(scan(&[1, 1, 1, 1], 0, &mut hash, 1, &gear), None);
        assert_eq!(hash, 15);
    }

    /// With mask 1: byte 0 never hits (the low bits are 10 after a first
    /// byte and 11 after a second), and byte 1 adds nothing, so it hits
    /// wherever it stands.
    fn probe_table() -> [u64; 256] {
        let mut gear = [0u64; 256];
        gear[0] = 1;
        gear
    }

    #[test]
    fn scan_returns_the_index_of_a_later_pair() {
        let gear = probe_table();
        let mut hash = 0;
        assert_eq!(scan(&[0, 0, 0, 0, 1, 0], 20, &mut hash, 1, &gear), Some(24));
        let mut hash = 0;
        assert_eq!(scan(&[0, 0, 0, 0, 0, 1], 20, &mut hash, 1, &gear), Some(25));
        let mut hash = 0;
        assert_eq!(scan(&[0, 0, 0, 0, 0, 0], 20, &mut hash, 1, &gear), None);
    }

    #[test]
    fn scan_never_tests_a_trailing_single_byte() {
        let gear = probe_table();
        let mut hash = 0;
        // Byte 1 would hit if it were tested, but it has no partner.
        assert_eq!(scan(&[1], 0, &mut hash, 1, &gear), None);
        assert_eq!(scan(&[0, 0, 1], 0, &mut hash, 1, &gear), None);
        assert_eq!(scan(&[], 0, &mut hash, 1, &gear), None);
        // With a partner it does.
        let mut hash = 0;
        assert_eq!(scan(&[0, 0, 1, 0], 0, &mut hash, 1, &gear), Some(2));
    }

    #[test]
    fn cut_len_of_short_input_is_the_whole_input() {
        let gear = zero_table();
        let params = params(64, 256, 1024);
        assert_eq!(cut_len(&[], &params, &gear), 0);
        assert_eq!(cut_len(&[0; 1], &params, &gear), 1);
        assert_eq!(cut_len(&[0; 63], &params, &gear), 63);
        assert_eq!(cut_len(&[0; 64], &params, &gear), 64);
        // One byte past min is an incomplete pair: still one chunk.
        assert_eq!(cut_len(&[0; 65], &params, &gear), 65);
    }

    #[test]
    fn cut_len_with_a_table_that_always_hits_cuts_at_min() {
        let gear = zero_table();
        let params = params(64, 256, 1024);
        assert_eq!(cut_len(&[0; 66], &params, &gear), 64);
        assert_eq!(cut_len(&[0; 5000], &params, &gear), 64);
    }

    #[test]
    fn cut_len_of_data_that_never_hits_is_max() {
        // All-zero input never hits a mask with the default table.
        let gear = GearTable::DEFAULT.entries();
        let params = params(64, 256, 1024);
        assert_eq!(cut_len(&[0; 1023], &params, gear), 1023);
        assert_eq!(cut_len(&[0; 1024], &params, gear), 1024);
        assert_eq!(cut_len(&[0; 1025], &params, gear), 1024);
        assert_eq!(cut_len(&[0; 9000], &params, gear), 1024);
    }

    #[test]
    fn cut_len_does_not_hash_bytes_before_min() {
        // Ones before min would cut at index 0 if they were hashed.
        let gear = first_one_hits();
        let params = params(64, 256, 1024);
        let mut data = [0u8; 70];
        data[..64].fill(1);
        assert_eq!(cut_len(&data, &params, &gear), 70);
        data[64] = 1;
        assert_eq!(cut_len(&data, &params, &gear), 64);
    }

    #[test]
    fn cut_len_does_not_test_the_last_byte_of_an_odd_length() {
        let gear = first_one_hits();
        let params = params(64, 256, 1024);
        // The 1 at index 64 is the last byte of a 65-byte input: no pair.
        let mut data = [0u8; 66];
        data[64] = 1;
        assert_eq!(cut_len(&data[..65], &params, &gear), 65);
        // One more byte completes the pair and the cut appears.
        assert_eq!(cut_len(&data, &params, &gear), 64);
    }

    /// A two-byte probe whose hash after the second byte is exactly `target`,
    /// and whose first byte hits neither mask. Byte values 1 and 2.
    fn probe_for(target: u64, params: &Params) -> [u64; 256] {
        let mut gear = [0u64; 256];
        let first = params.strict | params.loose;
        gear[1] = first;
        gear[2] = target.wrapping_sub(first << 1);
        gear
    }

    #[test]
    fn cut_len_uses_the_strict_mask_below_avg_and_the_loose_mask_from_avg() {
        let below = params(64, 256, 1024);
        let at_avg = params(256, 256, 1024);
        assert_eq!((below.strict, below.loose), (at_avg.strict, at_avg.loose));

        let mut early = [0u8; 66];
        early[64] = 1;
        early[65] = 2;
        let mut late = [0u8; 258];
        late[256] = 1;
        late[257] = 2;

        // Clears every loose bit, keeps a strict bit: a hit only from avg on.
        let loose_only = probe_for(below.strict & !below.loose, &below);
        assert_eq!(cut_len(&early, &below, &loose_only), 66);
        assert_eq!(cut_len(&late, &at_avg, &loose_only), 257);

        // Clears every strict bit, keeps a loose bit: a hit only below avg.
        let strict_only = probe_for(below.loose & !below.strict, &below);
        assert_eq!(cut_len(&early, &below, &strict_only), 65);
        assert_eq!(cut_len(&late, &at_avg, &strict_only), 258);
    }

    #[test]
    fn cut_len_clamps_the_strict_region_to_a_short_window() {
        // 300 bytes with avg 1024: the whole window is below avg, so the
        // strict mask applies up to the end of the input.
        let params = params(64, 1024, 4096);
        let mut data = [0u8; 300];
        data[298] = 1;
        data[299] = 2;
        let loose_only = probe_for(params.strict & !params.loose, &params);
        let strict_only = probe_for(params.loose & !params.strict, &params);
        // Zero bytes hit at once with these tables, so cut the prefix off by
        // making the probe the first hashed pair.
        let tail = &data[298 - 64..];
        assert_eq!(tail.len(), 66);
        assert_eq!(cut_len(tail, &params, &loose_only), 66);
        assert_eq!(cut_len(tail, &params, &strict_only), 65);
    }

    #[test]
    fn chunk_reports_offset_length_and_range() {
        let chunk = Chunk {
            offset: 30,
            len: 12,
        };
        assert_eq!(chunk.offset(), 30);
        assert_eq!(chunk.len(), 12);
        assert_eq!(chunk.range(), 30..42);
        assert!(!chunk.is_empty());
        assert!(Chunk { offset: 30, len: 0 }.is_empty());
    }

    #[test]
    fn empty_input_gives_no_chunks() {
        let config = ChunkConfig::avg_4k();
        let mut iter = chunks(&[], &config, &GearTable::DEFAULT);
        assert_eq!(iter.size_hint(), (0, Some(0)));
        assert_eq!(iter.next(), None);
        assert_eq!(iter.next(), None);
    }

    #[test]
    fn iterator_walks_the_slice_and_stays_finished() {
        let config = ChunkConfig::new(64, 256, 1024).expect("valid sizes");
        let data = [0u8; 2500];
        let mut iter = chunks(&data, &config, GearTable::DEFAULT);
        assert_eq!(iter.size_hint(), (1, Some(40)));
        let all: Vec<Chunk> = iter.by_ref().collect();
        let want = [(0, 1024), (1024, 1024), (2048, 452)];
        assert_eq!(all.len(), want.len());
        for (chunk, (offset, len)) in all.iter().zip(want) {
            assert_eq!((chunk.offset(), chunk.len()), (offset, len));
        }
        assert_eq!(iter.size_hint(), (0, Some(0)));
        assert_eq!(iter.next(), None);
        assert_eq!(iter.next(), None);
    }

    #[test]
    fn size_hint_upper_bound_rounds_up() {
        let config = ChunkConfig::new(64, 256, 1024).expect("valid sizes");
        let data = [0u8; 129];
        assert_eq!(
            chunks(&data[..128], &config, &GearTable::DEFAULT).size_hint(),
            (1, Some(2))
        );
        assert_eq!(
            chunks(&data, &config, &GearTable::DEFAULT).size_hint(),
            (1, Some(3))
        );
        assert_eq!(
            chunks(&data[..1], &config, &GearTable::DEFAULT).size_hint(),
            (1, Some(1))
        );
    }

    #[test]
    fn debug_shows_position_and_not_the_table() {
        let config = ChunkConfig::new(64, 256, 1024).expect("valid sizes");
        let data = [0u8; 2500];
        let mut iter = chunks(&data, &config, GearTable::with_seed(0xDEAD_BEEF));
        iter.next();
        let text = format!("{iter:?}");
        assert!(text.starts_with("Chunks {"), "{text}");
        assert!(text.contains("offset: 1024"), "{text}");
        assert!(text.contains("remaining: 1476"), "{text}");
        assert!(text.contains("min: 64"), "{text}");
        assert!(!text.contains("GearTable"), "{text}");
        assert!(!text.to_lowercase().contains("deadbeef"), "{text}");
    }
}
