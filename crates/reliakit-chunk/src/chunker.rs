//! Streaming chunking, one buffer at a time, without allocation.

use core::borrow::Borrow;
use core::fmt;

use crate::config::ChunkConfig;
use crate::table::GearTable;

/// What one call to [`Chunker::push`] did.
///
/// ```
/// use reliakit_chunk::{ChunkConfig, Chunker, GearTable};
///
/// let config = ChunkConfig::new(64, 256, 1024)?;
/// let mut chunker = Chunker::new(&config, &GearTable::DEFAULT);
///
/// // 1024 zero bytes never hit a mask, so the chunk ends at the maximum size.
/// let step = chunker.push(&[0u8; 2000]);
/// assert_eq!(step.consumed(), 1024);
/// assert_eq!(step.cut(), Some(1024));
/// # Ok::<(), reliakit_chunk::ChunkConfigError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Push {
    consumed: usize,
    cut: Option<u64>,
}

impl Push {
    /// A result, for the other chunkers in the crate.
    pub(crate) const fn from_parts(consumed: usize, cut: Option<u64>) -> Self {
        Self { consumed, cut }
    }

    /// How many bytes of the input were read.
    ///
    /// At least 1 when the input was not empty. The bytes after that were not
    /// looked at: pass them to the next [`Chunker::push`].
    ///
    /// ```
    /// use reliakit_chunk::{ChunkConfig, Chunker, GearTable};
    ///
    /// let mut chunker = Chunker::new(&ChunkConfig::avg_4k(), &GearTable::DEFAULT);
    /// assert_eq!(chunker.push(&[1, 2, 3]).consumed(), 3);
    /// assert_eq!(chunker.push(&[]).consumed(), 0);
    /// ```
    pub const fn consumed(&self) -> usize {
        self.consumed
    }

    /// The end of the chunk that was completed, if one was.
    ///
    /// The value is an absolute offset in the whole stream, counted from the
    /// first byte ever pushed. It is also where the next chunk starts.
    ///
    /// With `s` the stream offset of the first byte of the pushed buffer and
    /// `e` the stream offset just past the last consumed byte, a reported cut
    /// `c` always satisfies `s - 1 <= c <= e` and `e - c <= 2`. So a cut can
    /// lie one byte before the buffer that was pushed, and up to two consumed
    /// bytes can belong to the next chunk.
    ///
    /// ```
    /// use reliakit_chunk::{ChunkConfig, Chunker, GearTable};
    ///
    /// let mut chunker = Chunker::new(&ChunkConfig::avg_4k(), &GearTable::DEFAULT);
    /// assert_eq!(chunker.push(&[0u8; 100]).cut(), None);
    /// ```
    pub const fn cut(&self) -> Option<u64> {
        self.cut
    }
}

/// A streaming chunker: push buffers of any size, get cut points back.
///
/// The chunker keeps no copy of the data. Its state is a hash, the length of
/// the current chunk, the stream offset where that chunk starts, and one flag.
/// For the same configuration and table it finds the same cut points as
/// [`chunks`](crate::chunks) does over the whole input, however the input is
/// split into buffers.
///
/// # Borrowed or owned table
///
/// `T` is how the chunker holds its [`GearTable`]: anything that implements
/// `Borrow<GearTable>`. Pass `&GearTable` to share a table (the chunker then
/// holds one pointer), pass a `GearTable` to let the chunker own it (2 KiB
/// inline, no lifetime), or pass a `Box`, `Rc` or `Arc` of one.
///
/// ```
/// use reliakit_chunk::{ChunkConfig, Chunker, GearTable};
///
/// struct Session {
///     chunker: Chunker<GearTable>,
/// }
///
/// let session = Session {
///     chunker: Chunker::new(&ChunkConfig::avg_16k(), GearTable::with_seed(42)),
/// };
/// assert_eq!(session.chunker.finish(), None);
/// ```
///
/// # Finding boundaries
///
/// ```
/// use reliakit_chunk::{ChunkConfig, Chunker, GearTable};
///
/// let data: Vec<u8> = (0..100_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
/// let mut chunker = Chunker::new(&ChunkConfig::avg_4k(), &GearTable::DEFAULT);
///
/// let mut ranges = Vec::new();
/// let mut start = 0u64;
/// for buffer in data.chunks(1500) {
///     let mut rest = buffer;
///     while !rest.is_empty() {
///         let step = chunker.push(rest);
///         rest = &rest[step.consumed()..];
///         if let Some(end) = step.cut() {
///             ranges.push(start..end);
///             start = end;
///         }
///     }
/// }
/// if let Some(end) = chunker.finish() {
///     ranges.push(start..end);
/// }
///
/// assert_eq!(ranges.first().unwrap().start, 0);
/// assert_eq!(ranges.last().unwrap().end, data.len() as u64);
/// ```
///
/// # Collecting the bytes of each chunk
///
/// Keep the unfinished chunk in a carry buffer. On a cut, split the carry at
/// the chunk length: the front is the finished chunk, and the 0, 1 or 2 bytes
/// after it are the head of the next one. That one rule also covers a cut that
/// lies one byte before the buffer being pushed.
///
/// ```
/// use reliakit_chunk::{ChunkConfig, Chunker, GearTable};
///
/// let data: Vec<u8> = (0..100_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
/// let mut chunker = Chunker::new(&ChunkConfig::avg_4k(), &GearTable::DEFAULT);
///
/// let mut stored: Vec<Vec<u8>> = Vec::new();
/// let mut carry: Vec<u8> = Vec::new();
/// let mut start = 0u64;
/// for buffer in data.chunks(700) {
///     let mut rest = buffer;
///     while !rest.is_empty() {
///         let step = chunker.push(rest);
///         carry.extend_from_slice(&rest[..step.consumed()]);
///         rest = &rest[step.consumed()..];
///         if let Some(end) = step.cut() {
///             let len = (end - start) as usize;
///             stored.push(carry[..len].to_vec());
///             carry.drain(..len);
///             start = end;
///         }
///     }
/// }
/// if chunker.finish().is_some() {
///     stored.push(carry);
/// }
///
/// assert_eq!(stored.concat(), data);
/// ```
pub struct Chunker<T> {
    config: ChunkConfig,
    strict: u64,
    loose: u64,
    table: T,
    /// The gear hash over the current chunk, starting at index `min`.
    hash: u64,
    /// How many bytes of the current chunk have been read.
    len: u32,
    /// The stream offset of the first byte of the current chunk.
    start: u64,
    /// The previous byte, at an even index, hit its mask. It becomes a cut
    /// only when another byte follows.
    pending: bool,
}

impl<T: Borrow<GearTable>> Chunker<T> {
    /// Starts a chunker at stream offset 0.
    ///
    /// ```
    /// use reliakit_chunk::{ChunkConfig, Chunker, GearTable};
    ///
    /// let config = ChunkConfig::avg_16k();
    /// let borrowed = Chunker::new(&config, &GearTable::DEFAULT);
    /// let owned = Chunker::new(&config, GearTable::with_seed(7));
    /// assert_eq!(borrowed.finish(), None);
    /// assert_eq!(owned.finish(), None);
    /// ```
    pub fn new(config: &ChunkConfig, table: T) -> Self {
        let (strict, loose) = config.masks();
        Self {
            config: *config,
            strict,
            loose,
            table,
            hash: 0,
            len: 0,
            start: 0,
            pending: false,
        }
    }

    /// Reads `input` until one chunk ends or the input runs out.
    ///
    /// Returns right after the byte that completed a chunk, so at most one cut
    /// is reported per call. Call again with the unread rest of the input, see
    /// [`Push::consumed`]. An empty `input` reads nothing and changes nothing.
    ///
    /// ```
    /// use reliakit_chunk::{ChunkConfig, Chunker, GearTable};
    ///
    /// let config = ChunkConfig::new(64, 256, 1024)?;
    /// let mut chunker = Chunker::new(&config, &GearTable::DEFAULT);
    ///
    /// let input = [0u8; 2500];
    /// let mut rest = &input[..];
    /// let mut cuts = Vec::new();
    /// while !rest.is_empty() {
    ///     let step = chunker.push(rest);
    ///     rest = &rest[step.consumed()..];
    ///     cuts.extend(step.cut());
    /// }
    /// assert_eq!(cuts, [1024, 2048]);
    /// assert_eq!(chunker.finish(), Some(2500));
    /// # Ok::<(), reliakit_chunk::ChunkConfigError>(())
    /// ```
    #[must_use]
    pub fn push(&mut self, input: &[u8]) -> Push {
        let mut consumed = 0;
        for &byte in input {
            consumed += 1;
            let cut = self.step(byte);
            if cut.is_some() {
                return Push { consumed, cut };
            }
        }
        Push {
            consumed,
            cut: None,
        }
    }

    /// Ends the stream and returns the end of the final chunk, if there is one.
    ///
    /// `Some(total)` means bytes were left after the last cut: they form the
    /// final chunk, which may be shorter than `min`, and `total` is the length
    /// of the whole stream. `None` means the stream was empty or ended exactly
    /// on a cut.
    ///
    /// ```
    /// use reliakit_chunk::{ChunkConfig, Chunker, GearTable};
    ///
    /// let mut chunker = Chunker::new(&ChunkConfig::avg_4k(), &GearTable::DEFAULT);
    /// assert_eq!(chunker.push(&[9u8; 10]).cut(), None);
    /// assert_eq!(chunker.finish(), Some(10));
    /// ```
    #[must_use]
    pub fn finish(self) -> Option<u64> {
        if self.len == 0 {
            None
        } else {
            Some(self.start.wrapping_add(u64::from(self.len)))
        }
    }

    /// Reads one byte. Returns the cut it produced, if any.
    fn step(&mut self, byte: u8) -> Option<u64> {
        let index = self.len;
        if self.pending {
            // The candidate is the byte before this one. This byte proves the
            // pair is complete, so the chunk ends at the candidate, which
            // becomes byte 0 of the next chunk; this byte is byte 1.
            let cut = self.start.wrapping_add(u64::from(index)).wrapping_sub(1);
            self.begin(cut, 2);
            return Some(cut);
        }
        if index >= self.config.min() {
            let mask = if index < self.config.avg() {
                self.strict
            } else {
                self.loose
            };
            let value = self.table.borrow().entries()[usize::from(byte)];
            if index % 2 == 0 {
                self.hash = (self.hash << 2).wrapping_add(value << 1);
                self.pending = self.hash & (mask << 1) == 0;
            } else {
                self.hash = self.hash.wrapping_add(value);
                if self.hash & mask == 0 {
                    // This byte is byte 0 of the next chunk.
                    let cut = self.start.wrapping_add(u64::from(index));
                    self.begin(cut, 1);
                    return Some(cut);
                }
            }
        }
        self.len = index + 1;
        if self.len == self.config.max() {
            let cut = self.start.wrapping_add(u64::from(self.len));
            self.begin(cut, 0);
            return Some(cut);
        }
        None
    }

    /// Starts a new chunk at `start` that already holds `len` bytes.
    fn begin(&mut self, start: u64, len: u32) {
        self.start = start;
        self.len = len;
        self.hash = 0;
        self.pending = false;
    }
}

impl<T> fmt::Debug for Chunker<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Chunker")
            .field("config", &self.config)
            .field("chunk_start", &self.start)
            .field("chunk_len", &self.len)
            .finish_non_exhaustive()
    }
}
