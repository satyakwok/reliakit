//! `std::io::Read` adapter for the keyed mode.

use core::fmt;
use std::io::{self, Read};
use std::vec;
use std::vec::Vec;

use super::engine::Engine;
use super::key::{ChunkKey, ChunkPrf};
use crate::read::ChunkData;

/// Reads a stream and returns it as keyed chunks.
///
/// One buffer of `max` bytes is allocated at construction and never grown.
/// [`next_chunk`](Self::next_chunk) lends a slice of it, so there is no
/// allocation per chunk. A keyed cut never needs a byte after the chunk, so
/// `max` bytes are always enough.
///
/// ```
/// use reliakit_chunk::{ChunkKey, ChunkPrf, KeyedConfig, KeyedReadChunker};
///
/// # struct Aes128Prf;
/// # impl ChunkPrf for Aes128Prf { fn eval(&self, b: &[u8; 16]) -> [u8; 16] { b.map(|x| x ^ 0x5C) } }
/// let key = ChunkKey::new(&KeyedConfig::new(256, 1024, 22)?, [1; 16], Aes128Prf)?;
/// let mut reader = KeyedReadChunker::new(&[7u8; 2500][..], &key);
/// let mut lens = Vec::new();
/// while let Some(chunk) = reader.next_chunk()? {
///     lens.push(chunk.data().len());
/// }
/// assert_eq!(lens.iter().sum::<usize>(), 2500);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct KeyedReadChunker<'k, R, P> {
    reader: R,
    key: &'k ChunkKey<P>,
    /// Always exactly `max` bytes long.
    buffer: Vec<u8>,
    /// How many bytes at the front of `buffer` hold stream data.
    filled: usize,
    /// The length of the chunk lent by the last call, still at the front.
    lent: usize,
    /// The stream offset of `buffer[0]`.
    offset: u64,
    /// The reader has reported the end of the stream.
    done: bool,
}

impl<'k, R: Read, P: ChunkPrf> KeyedReadChunker<'k, R, P> {
    /// Wraps `reader` and allocates the `max`-byte buffer.
    ///
    /// ```
    /// # use reliakit_chunk::{ChunkKey, ChunkPrf, KeyedConfig, KeyedReadChunker};
    /// # struct C;
    /// # impl ChunkPrf for C { fn eval(&self, b: &[u8; 16]) -> [u8; 16] { b.map(|x| x ^ 0x5C) } }
    /// let key = ChunkKey::new(&KeyedConfig::new(256, 4096, 10)?, [1; 16], C)?;
    /// let mut reader = KeyedReadChunker::new(std::io::empty(), &key);
    /// assert!(reader.next_chunk()?.is_none());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(reader: R, key: &'k ChunkKey<P>) -> Self {
        Self {
            reader,
            key,
            buffer: vec![0; key.config().max() as usize],
            filled: 0,
            lent: 0,
            offset: 0,
            done: false,
        }
    }

    /// Reads as much as needed and returns the next chunk, or `None` at the end.
    ///
    /// # Errors
    ///
    /// Returns the reader's error as is. Reads that fail with
    /// `ErrorKind::Interrupted` are retried. After an error no data is lost:
    /// calling again continues from where the stream stopped.
    ///
    /// ```
    /// # use reliakit_chunk::{ChunkKey, ChunkPrf, KeyedConfig, KeyedReadChunker};
    /// # struct C;
    /// # impl ChunkPrf for C { fn eval(&self, b: &[u8; 16]) -> [u8; 16] { b.map(|x| x ^ 0x5C) } }
    /// let key = ChunkKey::new(&KeyedConfig::new(256, 4096, 10)?, [1; 16], C)?;
    /// let mut reader = KeyedReadChunker::new(&b"abc"[..], &key);
    /// let chunk = reader.next_chunk()?.unwrap();
    /// assert_eq!((chunk.offset(), chunk.data()), (0, &b"abc"[..]));
    /// assert!(reader.next_chunk()?.is_none());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn next_chunk(&mut self) -> io::Result<Option<ChunkData<'_>>> {
        self.buffer.copy_within(self.lent..self.filled, 0);
        self.filled -= self.lent;
        self.offset = self.offset.wrapping_add(self.lent as u64);
        self.lent = 0;

        while self.filled < self.buffer.len() {
            if self.done {
                break;
            }
            match self.reader.read(&mut self.buffer[self.filled..]) {
                Ok(0) => self.done = true,
                // The clamp keeps a reader that over-reports from causing a
                // panic later.
                Ok(count) => self.filled = self.buffer.len().min(self.filled + count),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }

        // A full buffer holds `max` bytes, so the chunk ends inside it. A partly
        // filled one means the stream ended, so its end is the end of input.
        let data = &self.buffer[..self.filled];
        if data.is_empty() {
            return Ok(None);
        }
        let (len, _) = Engine::new().scan(data, self.key);
        self.lent = len;
        Ok(Some(ChunkData::from_parts(self.offset, &data[..len])))
    }

    /// Returns the wrapped reader. Bytes already read into the buffer are lost.
    ///
    /// ```
    /// # use reliakit_chunk::{ChunkKey, ChunkPrf, KeyedConfig, KeyedReadChunker};
    /// # struct C;
    /// # impl ChunkPrf for C { fn eval(&self, b: &[u8; 16]) -> [u8; 16] { b.map(|x| x ^ 0x5C) } }
    /// let key = ChunkKey::new(&KeyedConfig::new(256, 4096, 10)?, [1; 16], C)?;
    /// let reader = KeyedReadChunker::new(&b"abc"[..], &key);
    /// assert_eq!(reader.into_inner(), b"abc");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn into_inner(self) -> R {
        self.reader
    }
}

impl<R, P> fmt::Debug for KeyedReadChunker<'_, R, P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyedReadChunker")
            .field("config", self.key.config())
            .field("offset", &self.offset)
            .finish_non_exhaustive()
    }
}
