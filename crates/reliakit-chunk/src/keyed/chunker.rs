//! One-shot and streaming front ends of the keyed mode.

use core::fmt;
use core::iter::FusedIterator;

use super::engine::Engine;
use super::key::{ChunkKey, ChunkPrf};
use crate::chunker::Push;
use crate::chunks::Chunk;

/// Splits `data` into chunks with a keyed chunker, without allocating.
///
/// The configuration is the one the key was checked for. Chunks cover `data`
/// in order, every chunk except the last is at least `min` bytes, and every
/// chunk is at most `max` bytes.
///
/// ```
/// use reliakit_chunk::{ChunkKey, ChunkPrf, KeyedConfig, keyed_chunks};
///
/// # struct Aes128Prf;
/// # impl ChunkPrf for Aes128Prf {
/// #     fn eval(&self, b: &[u8; 16]) -> [u8; 16] {
/// #         let mut x = u128::from_le_bytes(*b) ^ 0x0123_4567_89AB_CDEF;
/// #         for _ in 0..4 { x = x.wrapping_mul(0x2545_F491_4F6C_DD1D_9E37_79B9_7F4A_7C15) ^ (x >> 61); }
/// #         x.to_be_bytes()
/// #     }
/// # }
/// let config = KeyedConfig::new(256, 4096, 10)?;
/// let key = ChunkKey::new(&config, [0x5A; 16], Aes128Prf)?;
///
/// let data: Vec<u8> = (0..20_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
/// let mut total = 0;
/// for chunk in keyed_chunks(&data, &key) {
///     assert!(chunk.len() <= 4096);
///     total += chunk.len();
/// }
/// assert_eq!(total, data.len());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn keyed_chunks<'a, P: ChunkPrf>(data: &'a [u8], key: &'a ChunkKey<P>) -> KeyedChunks<'a, P> {
    KeyedChunks {
        rest: data,
        offset: 0,
        key,
    }
}

/// The iterator returned by [`keyed_chunks`].
pub struct KeyedChunks<'a, P> {
    rest: &'a [u8],
    offset: usize,
    key: &'a ChunkKey<P>,
}

impl<P: ChunkPrf> Iterator for KeyedChunks<'_, P> {
    type Item = Chunk;

    fn next(&mut self) -> Option<Chunk> {
        if self.rest.is_empty() {
            return None;
        }
        // `scan` takes at least one byte of a non-empty input, and all of it
        // when no cut is found, so the iterator always moves forward.
        let (len, _) = Engine::new().scan(self.rest, self.key);
        let chunk = Chunk::from_parts(self.offset, len);
        self.rest = self.rest.get(len..).unwrap_or_default();
        self.offset += len;
        Some(chunk)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let min = self.key.config().min() as usize;
        (
            usize::from(!self.rest.is_empty()),
            Some(self.rest.len().div_ceil(min)),
        )
    }
}

impl<P: ChunkPrf> FusedIterator for KeyedChunks<'_, P> {}

impl<P> fmt::Debug for KeyedChunks<'_, P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyedChunks")
            .field("offset", &self.offset)
            .field("remaining", &self.rest.len())
            .finish_non_exhaustive()
    }
}

/// A keyed chunker that takes the input one buffer at a time.
///
/// It allocates nothing and keeps no copy of the data, only the last 64
/// bytes the hash needs. [`push`](Self::push) reports cuts as offsets in the
/// whole stream, exactly like [`Chunker`](crate::Chunker), so the same loops
/// work. In the keyed mode a cut is always right after the last consumed
/// byte: `cut() == Some(e)` where `e` is the stream offset after the consumed
/// bytes.
///
/// ```
/// use reliakit_chunk::{ChunkKey, ChunkPrf, KeyedChunker, KeyedConfig, keyed_chunks};
///
/// # struct Aes128Prf;
/// # impl ChunkPrf for Aes128Prf {
/// #     fn eval(&self, b: &[u8; 16]) -> [u8; 16] {
/// #         let mut x = u128::from_le_bytes(*b) ^ 0x0123_4567_89AB_CDEF;
/// #         for _ in 0..4 { x = x.wrapping_mul(0x2545_F491_4F6C_DD1D_9E37_79B9_7F4A_7C15) ^ (x >> 61); }
/// #         x.to_be_bytes()
/// #     }
/// # }
/// let config = KeyedConfig::new(256, 4096, 10)?;
/// let key = ChunkKey::new(&config, [0x5A; 16], Aes128Prf)?;
/// let data: Vec<u8> = (0..20_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
///
/// let mut chunker = KeyedChunker::new(&key);
/// let mut ends = Vec::new();
/// for buffer in data.chunks(1000) {
///     let mut rest = buffer;
///     while !rest.is_empty() {
///         let step = chunker.push(rest);
///         rest = &rest[step.consumed()..];
///         ends.extend(step.cut());
///     }
/// }
/// ends.extend(chunker.finish());
///
/// let one_shot: Vec<u64> = keyed_chunks(&data, &key).map(|c| c.offset() + c.len() as u64).collect();
/// assert_eq!(ends, one_shot);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct KeyedChunker<'k, P> {
    key: &'k ChunkKey<P>,
    engine: Engine,
    /// The stream offset after the last consumed byte.
    position: u64,
}

impl<'k, P: ChunkPrf> KeyedChunker<'k, P> {
    /// Starts a chunker at stream offset 0.
    ///
    /// ```
    /// # use reliakit_chunk::{ChunkKey, ChunkPrf, KeyedChunker, KeyedConfig};
    /// # struct C;
    /// # impl ChunkPrf for C { fn eval(&self, b: &[u8; 16]) -> [u8; 16] { b.map(|x| x ^ 0x5C) } }
    /// let key = ChunkKey::new(&KeyedConfig::new(256, 4096, 10)?, [1; 16], C)?;
    /// let chunker = KeyedChunker::new(&key);
    /// assert_eq!(chunker.finish(), None);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(key: &'k ChunkKey<P>) -> Self {
        Self {
            key,
            engine: Engine::new(),
            position: 0,
        }
    }

    /// Reads `input` until a chunk ends or the input runs out.
    ///
    /// [`Push::consumed`] is at least 1 for a non-empty input; pass the rest to
    /// the next call. [`Push::cut`] is the stream offset where a chunk ended,
    /// which is always the offset just after the consumed bytes.
    ///
    /// ```
    /// # use reliakit_chunk::{ChunkKey, ChunkPrf, KeyedChunker, KeyedConfig};
    /// # struct C;
    /// # impl ChunkPrf for C { fn eval(&self, b: &[u8; 16]) -> [u8; 16] { b.map(|x| x ^ 0x5C) } }
    /// let key = ChunkKey::new(&KeyedConfig::new(256, 1024, 22)?, [1; 16], C)?;
    /// let mut chunker = KeyedChunker::new(&key);
    /// assert_eq!(chunker.push(&[]).consumed(), 0);
    /// // Without a cut the chunk ends at the maximum size.
    /// let step = chunker.push(&[0u8; 3000]);
    /// assert_eq!((step.consumed(), step.cut()), (1024, Some(1024)));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn push(&mut self, input: &[u8]) -> Push {
        let (consumed, cut) = self.engine.scan(input, self.key);
        self.position = self.position.wrapping_add(consumed as u64);
        Push::from_parts(consumed, cut.then_some(self.position))
    }

    /// Ends the stream. Returns the end of the last chunk if bytes remain after
    /// the last cut, or `None` if the stream was empty or ended on a cut.
    ///
    /// ```
    /// # use reliakit_chunk::{ChunkKey, ChunkPrf, KeyedChunker, KeyedConfig};
    /// # struct C;
    /// # impl ChunkPrf for C { fn eval(&self, b: &[u8; 16]) -> [u8; 16] { b.map(|x| x ^ 0x5C) } }
    /// let key = ChunkKey::new(&KeyedConfig::new(256, 4096, 10)?, [1; 16], C)?;
    /// let mut chunker = KeyedChunker::new(&key);
    /// assert_eq!(chunker.push(&[1, 2, 3]).consumed(), 3);
    /// assert_eq!(chunker.finish(), Some(3));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn finish(self) -> Option<u64> {
        (self.engine.len() > 0).then_some(self.position)
    }
}

impl<P> fmt::Debug for KeyedChunker<'_, P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyedChunker")
            .field("config", self.key.config())
            .field("position", &self.position)
            .finish_non_exhaustive()
    }
}
