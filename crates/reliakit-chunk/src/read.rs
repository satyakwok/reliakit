//! Chunking the bytes of a `std::io::Read`.

use core::borrow::Borrow;
use core::fmt;
use std::io::{self, Read};
use std::vec;
use std::vec::Vec;

use crate::chunks::{Params, cut_len};
use crate::config::ChunkConfig;
use crate::table::GearTable;

/// One chunk read by a [`ReadChunker`], borrowed from its buffer.
///
/// ```
/// use reliakit_chunk::{ChunkConfig, GearTable, ReadChunker};
///
/// let mut reader = ReadChunker::new(&b"hello"[..], &ChunkConfig::avg_4k(), &GearTable::DEFAULT);
/// let chunk = reader.next_chunk()?.unwrap();
/// assert_eq!(chunk.offset(), 0);
/// assert_eq!(chunk.data(), b"hello");
/// # Ok::<(), std::io::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkData<'a> {
    offset: u64,
    data: &'a [u8],
}

impl<'a> ChunkData<'a> {
    /// A chunk at stream `offset`, for the other readers in the crate.
    pub(crate) const fn from_parts(offset: u64, data: &'a [u8]) -> Self {
        Self { offset, data }
    }

    /// The offset of the chunk in the stream, counted from the first byte read.
    ///
    /// ```
    /// use reliakit_chunk::{ChunkConfig, GearTable, ReadChunker};
    ///
    /// let config = ChunkConfig::new(64, 256, 1024)?;
    /// let mut reader = ReadChunker::new(&[0u8; 1500][..], &config, &GearTable::DEFAULT);
    /// assert_eq!(reader.next_chunk()?.unwrap().offset(), 0);
    /// assert_eq!(reader.next_chunk()?.unwrap().offset(), 1024);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub const fn offset(&self) -> u64 {
        self.offset
    }

    /// The bytes of the chunk. Never empty.
    ///
    /// ```
    /// use reliakit_chunk::{ChunkConfig, GearTable, ReadChunker};
    ///
    /// let mut reader = ReadChunker::new(&[5u8; 10][..], &ChunkConfig::avg_4k(), &GearTable::DEFAULT);
    /// assert_eq!(reader.next_chunk()?.unwrap().data(), [5u8; 10]);
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub const fn data(&self) -> &'a [u8] {
        self.data
    }
}

/// Reads a `std::io::Read` and hands out its chunks one at a time.
///
/// One buffer of exactly `max` bytes is allocated at construction and never
/// grows. Each chunk is lent from that buffer, so nothing is allocated per
/// chunk; copy the bytes if they must outlive the next call. The cut points
/// are the same as those of [`chunks`](crate::chunks) over the whole stream.
///
/// `T` is how the table is held, as for [`Chunker`](crate::Chunker).
///
/// ```
/// use reliakit_chunk::{ChunkConfig, GearTable, ReadChunker};
///
/// let data: Vec<u8> = (0..100_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
/// let mut reader = ReadChunker::new(&data[..], &ChunkConfig::avg_4k(), GearTable::DEFAULT);
///
/// let mut rebuilt = Vec::new();
/// while let Some(chunk) = reader.next_chunk()? {
///     assert_eq!(chunk.offset(), rebuilt.len() as u64);
///     rebuilt.extend_from_slice(chunk.data());
/// }
/// assert_eq!(rebuilt, data);
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct ReadChunker<R, T> {
    reader: R,
    table: T,
    config: ChunkConfig,
    params: Params,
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

impl<R: Read, T: Borrow<GearTable>> ReadChunker<R, T> {
    /// Wraps `reader` and allocates the `max`-byte buffer.
    ///
    /// ```
    /// use reliakit_chunk::{ChunkConfig, GearTable, ReadChunker};
    ///
    /// let mut reader = ReadChunker::new(std::io::empty(), &ChunkConfig::avg_4k(), &GearTable::DEFAULT);
    /// assert!(reader.next_chunk()?.is_none());
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn new(reader: R, config: &ChunkConfig, table: T) -> Self {
        let params = Params::new(config);
        Self {
            reader,
            table,
            config: *config,
            params,
            buffer: vec![0; params.max],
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
    /// use reliakit_chunk::{ChunkConfig, GearTable, ReadChunker};
    ///
    /// let config = ChunkConfig::new(64, 256, 1024)?;
    /// let mut reader = ReadChunker::new(&[0u8; 2500][..], &config, &GearTable::DEFAULT);
    /// let mut lens = Vec::new();
    /// while let Some(chunk) = reader.next_chunk()? {
    ///     lens.push(chunk.data().len());
    /// }
    /// assert_eq!(lens, [1024, 1024, 452]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn next_chunk(&mut self) -> io::Result<Option<ChunkData<'_>>> {
        // Drop the chunk lent last time and move what follows it to the front.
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
                // A reader must not report more than the space it was given;
                // the clamp keeps a broken one from causing a panic later.
                Ok(count) => self.filled = self.buffer.len().min(self.filled + count),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }

        // A full buffer is `max` bytes, the longest a chunk can be, so the cut
        // does not depend on what comes later. A partly filled one means the
        // stream has ended, so its end is the end of the input.
        let data = &self.buffer[..self.filled];
        let len = cut_len(data, &self.params, self.table.borrow().entries());
        if len == 0 {
            return Ok(None);
        }
        self.lent = len;
        Ok(Some(ChunkData {
            offset: self.offset,
            data: &data[..len],
        }))
    }

    /// Returns the wrapped reader. Bytes already read into the buffer are lost.
    ///
    /// ```
    /// use reliakit_chunk::{ChunkConfig, GearTable, ReadChunker};
    ///
    /// let reader = ReadChunker::new(&b"abc"[..], &ChunkConfig::avg_4k(), &GearTable::DEFAULT);
    /// assert_eq!(reader.into_inner(), b"abc");
    /// ```
    pub fn into_inner(self) -> R {
        self.reader
    }
}

impl<R, T> fmt::Debug for ReadChunker<R, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReadChunker")
            .field("config", &self.config)
            .field("offset", &self.offset)
            .field("buffered", &self.filled)
            .finish_non_exhaustive()
    }
}
