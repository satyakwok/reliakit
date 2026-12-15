//! Helpers: a PRNG, test ciphers, and drivers for each front end.

use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(feature = "std")]
use reliakit_chunk::KeyedReadChunker;
use reliakit_chunk::{ChunkKey, ChunkKeyError, ChunkPrf, KeyedChunker, KeyedConfig, keyed_chunks};

/// SplitMix64.
pub struct SplitMix(pub u64);

impl SplitMix {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix(self.0)
    }

    pub fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }
}

pub fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

pub fn random_bytes(seed: u64, len: usize) -> Vec<u8> {
    let mut rng = SplitMix(seed);
    (0..len).map(|_| rng.next() as u8).collect()
}

/// A keyed mixing function standing in for AES in tests. Not a cipher.
pub struct TestPrf {
    pub seed: u64,
    pub calls: AtomicU64,
}

impl TestPrf {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            calls: AtomicU64::new(0),
        }
    }
}

impl Clone for TestPrf {
    fn clone(&self) -> Self {
        Self::new(self.seed)
    }
}

impl ChunkPrf for TestPrf {
    fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
        self.calls.fetch_add(1, Ordering::Relaxed);
        let x = u128::from_le_bytes(*block);
        let a = mix((x as u64) ^ self.seed);
        let b = mix(((x >> 64) as u64) ^ a ^ self.seed.rotate_left(17));
        let mut out = [0u8; 16];
        out[..8].copy_from_slice(&mix(a ^ b).to_be_bytes());
        out[8..].copy_from_slice(&mix(b.wrapping_add(a)).to_be_bytes());
        out
    }
}

/// The same function, with a batch path that does not call `eval`.
pub struct BatchPrf(pub TestPrf);

impl ChunkPrf for BatchPrf {
    fn eval(&self, _: &[u8; 16]) -> [u8; 16] {
        // Only `ChunkKey::new` may use the single-block path.
        self.0.eval(&[0; 16])
    }

    fn eval_blocks(&self, blocks: &mut [[u8; 16]]) {
        assert!(
            !blocks.is_empty() && blocks.len() <= 16,
            "batch of {}",
            blocks.len()
        );
        for block in blocks.iter_mut() {
            *block = self.0.eval(block);
        }
    }
}

/// The poly key bytes for `seed`.
pub fn poly_bytes(seed: u64) -> [u8; 16] {
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&mix(seed ^ 0xA5A5).to_be_bytes());
    bytes[8..].copy_from_slice(&mix(seed ^ 0x5A5A).to_be_bytes());
    bytes
}

/// The first seed from `seed` whose test key `config` accepts.
pub fn accepted_seed(config: &KeyedConfig, seed: u64) -> u64 {
    let mut s = seed;
    loop {
        match ChunkKey::new(config, poly_bytes(s), TestPrf::new(s)) {
            Ok(_) => return s,
            Err(ChunkKeyError::EmptyWindowCuts) => s += 1,
            Err(other) => panic!("{other:?}"),
        }
    }
}

/// The key for `accepted_seed(config, seed)`.
pub fn test_key(config: &KeyedConfig, seed: u64) -> ChunkKey<TestPrf> {
    let s = accepted_seed(config, seed);
    ChunkKey::new(config, poly_bytes(s), TestPrf::new(s)).unwrap()
}

/// One-shot cut ends.
pub fn one_shot<P: ChunkPrf>(data: &[u8], key: &ChunkKey<P>) -> Vec<usize> {
    let mut ends = Vec::new();
    let mut expected_offset = 0usize;
    for chunk in keyed_chunks(data, key) {
        assert_eq!(chunk.offset(), expected_offset as u64);
        assert!(!chunk.is_empty());
        expected_offset += chunk.len();
        ends.push(expected_offset);
    }
    assert_eq!(expected_offset, data.len());
    ends
}

/// Streaming cut ends, pushing the data in pieces ending at `splits`.
pub fn streamed<P: ChunkPrf>(data: &[u8], key: &ChunkKey<P>, splits: &[usize]) -> Vec<usize> {
    let mut chunker = KeyedChunker::new(key);
    let mut ends = Vec::new();
    let mut start = 0;
    for &end in splits.iter().chain(std::iter::once(&data.len())) {
        let mut rest = &data[start..end];
        while !rest.is_empty() {
            let step = chunker.push(rest);
            assert!(step.consumed() >= 1 && step.consumed() <= rest.len());
            rest = &rest[step.consumed()..];
            if let Some(cut) = step.cut() {
                // A keyed cut is always right after the consumed bytes.
                assert_eq!(cut as usize, end - rest.len());
                ends.push(cut as usize);
            }
        }
        start = end;
    }
    ends.extend(chunker.finish().map(|e| e as usize));
    ends
}

#[cfg(feature = "std")]
/// Cut ends from the `Read` adapter, with a reader that returns at most
/// `step` bytes per call.
pub fn read_adapter<P: ChunkPrf>(data: &[u8], key: &ChunkKey<P>, step: usize) -> Vec<usize> {
    struct Trickle<'a>(&'a [u8], usize);
    impl std::io::Read for Trickle<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.len().min(buf.len()).min(self.1);
            buf[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }
    let mut reader = KeyedReadChunker::new(Trickle(data, step), key);
    let mut ends = Vec::new();
    while let Some(chunk) = reader.next_chunk().unwrap() {
        let end = chunk.offset() as usize + chunk.data().len();
        assert_eq!(chunk.data(), &data[chunk.offset() as usize..end]);
        ends.push(end);
    }
    ends
}

/// Without `std` there is no `Read` adapter; the one-shot ends stand in.
#[cfg(not(feature = "std"))]
pub fn read_adapter<P: ChunkPrf>(data: &[u8], key: &ChunkKey<P>, _step: usize) -> Vec<usize> {
    one_shot(data, key)
}
