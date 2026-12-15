//! The chunking loop of the keyed mode, shared by every front end.
//!
//! It is Fig. 1 of paper A ("canonical chunking implementation"), with the
//! maximum checked on the chunk length (`j - i < maxL`). For a chunk:
//!
//! 1. the first `min` bytes are taken without hashing;
//! 2. at length `min` the state is `Init` (u = 0, empty window);
//! 3. while the length is below `max`, `Eval` decides: a cut ends the chunk at
//!    the current length; otherwise the next byte goes through `Update`;
//! 4. at length `max` the chunk ends.
//!
//! The decision at length `min` is made on the empty window. `ChunkKey::new`
//! rejects keys for which it is a cut, so here it is always "no cut" and is not
//! evaluated again. Each later decision is computed right after the byte that
//! makes the chunk that long; when that byte is the last of the input, a cut
//! there and the end of the input are the same boundary.
//!
//! Up to 16 positions are hashed ahead and encrypted in one `eval_blocks`
//! call. Positions past a cut are dropped (at most 15 per chunk); the bytes
//! they cover are then taken again, unhashed, as the start of the next chunk.

use super::key::{ChunkKey, ChunkPrf};
use super::window::{self, Window};

/// How many positions are encrypted per `eval_blocks` call.
pub(crate) const BATCH: usize = 16;

/// The state of the chunk in progress.
#[derive(Clone)]
pub(crate) struct Engine {
    window: Window,
    /// Bytes in the current chunk so far.
    len: u32,
}

impl Engine {
    pub(crate) const fn new() -> Self {
        Self {
            window: Window::new(),
            len: 0,
        }
    }

    /// Bytes in the current chunk so far.
    pub(crate) const fn len(&self) -> u32 {
        self.len
    }

    /// Takes bytes from `input` until the chunk ends or the input runs out.
    ///
    /// Returns how many bytes were taken and whether the chunk ended right
    /// after the last of them. After a cut the engine is ready for the next
    /// chunk.
    pub(crate) fn scan<P: ChunkPrf>(&mut self, input: &[u8], key: &ChunkKey<P>) -> (usize, bool) {
        let config = key.config();
        let (min, max, mask) = (config.min(), config.max(), config.mask());
        let (k, k_w) = key.poly();
        let mut blocks = [[0u8; 16]; BATCH];
        // The first `min` bytes of a chunk are taken without hashing.
        let skip = input.len().min(min.saturating_sub(self.len) as usize);
        self.len += skip as u32;
        if self.len == max {
            return (skip, self.cut());
        }
        // From here on `min <= len < max`, or the input is used up.
        let mut taken = skip;
        loop {
            let rest = input.get(taken..).unwrap_or_default();
            if rest.is_empty() {
                return (taken, false);
            }
            // Hash up to BATCH bytes and evaluate the positions whose new
            // length stays below `max`: all but the byte that reaches `max`.
            let room = (max - self.len) as usize;
            let ahead = rest.len().min(room).min(BATCH);
            let evaluated = ahead.min(room - 1);
            for (&byte, block) in rest.iter().zip(blocks.iter_mut()).take(evaluated) {
                self.window.update(byte, k, k_w);
                *block = window::block(self.window.state());
            }
            let outputs = blocks.get_mut(..evaluated).unwrap_or_default();
            if !outputs.is_empty() {
                key.prf().eval_blocks(outputs);
            }
            if let Some(index) = outputs.iter().position(|out| window::is_cut(out, mask)) {
                return (taken + index + 1, self.cut());
            }
            // A byte left over reaches `max`; the chunk ends there unhashed.
            taken += ahead;
            self.len += ahead as u32;
            if self.len == max {
                return (taken, self.cut());
            }
        }
    }

    /// Ends the chunk: back to an empty chunk. Always returns `true`.
    fn cut(&mut self) -> bool {
        *self = Self::new();
        true
    }
}
