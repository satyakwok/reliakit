//! Helpers shared by the integration tests: a hand-written PRNG, input
//! builders, and drivers that run each chunker and check its contract.

use reliakit_chunk::{ChunkConfig, Chunker, GearTable, Normalization, chunks};

/// SplitMix64. The reference vectors were generated with the same generator,
/// so the inputs here are byte for byte the ones `fastcdc` chunked.
pub struct SplitMix(pub u64);

impl SplitMix {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A value in `0..bound`. `bound` must not be 0.
    pub fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }

    /// An even value in `low..=high`.
    pub fn even(&mut self, low: u32, high: u32) -> u32 {
        (low + self.below((high - low) as usize + 1) as u32) & !1
    }
}

/// `len` pseudo-random bytes: the little-endian bytes of successive outputs.
pub fn random_bytes(seed: u64, len: usize) -> Vec<u8> {
    let mut rng = SplitMix(seed);
    let mut out = Vec::with_capacity(len + 8);
    while out.len() < len {
        out.extend_from_slice(&rng.next().to_le_bytes());
    }
    out.truncate(len);
    out
}

/// A complete gear table filled from the generator.
pub fn random_table(seed: u64) -> GearTable {
    let mut rng = SplitMix(seed);
    let mut values = [0u64; 256];
    for value in values.iter_mut() {
        *value = rng.next();
    }
    GearTable::from_array(values)
}

pub const LEVELS: [Normalization; 4] = [
    Normalization::Level0,
    Normalization::Level1,
    Normalization::Level2,
    Normalization::Level3,
];

/// A valid configuration with small sizes, so tests see many chunks.
pub fn small_config(rng: &mut SplitMix) -> ChunkConfig {
    let min = rng.even(64, 600);
    let avg = rng.even(min.max(256), 2000);
    let max = rng.even(avg.max(1024), 6000);
    let level = LEVELS[rng.below(4)];
    ChunkConfig::new(min, avg, max)
        .expect("generated sizes are valid")
        .with_level(level)
}

/// Chunk lengths from the one-shot iterator, after checking that the chunks
/// are contiguous, start at 0 and cover the input.
pub fn one_shot(data: &[u8], config: &ChunkConfig, table: &GearTable) -> Vec<usize> {
    let mut lens = Vec::new();
    let mut expected_offset = 0u64;
    for chunk in chunks(data, config, table) {
        assert_eq!(chunk.offset(), expected_offset, "chunks must be contiguous");
        assert_eq!(chunk.range().start as u64, chunk.offset());
        assert_eq!(chunk.range().len(), chunk.len());
        assert!(!chunk.is_empty());
        expected_offset += chunk.len() as u64;
        lens.push(chunk.len());
    }
    assert_eq!(
        expected_offset,
        data.len() as u64,
        "chunks must cover the input"
    );
    lens
}

/// Turns chunk lengths into the stream offsets where chunks end.
pub fn ends(lens: &[usize]) -> Vec<u64> {
    let mut at = 0u64;
    lens.iter()
        .map(|len| {
            at += *len as u64;
            at
        })
        .collect()
}

/// Which of the three ways a cut can be reported were seen, and how far
/// before a pushed buffer a cut fell.
#[derive(Default, Debug)]
pub struct Seen {
    /// Cuts with 0, 1 and 2 consumed bytes after them.
    pub trailing: [u64; 3],
    /// Cuts that lay one byte before the pushed buffer.
    pub before_buffer: u64,
    pub pushes: u64,
}

/// Feeds `data` to a streaming chunker in buffers whose sizes come from
/// `next_len` (0 is allowed and pushes an empty buffer). Checks the contract
/// of `Push` on every call and returns the chunk ends, `finish` included.
pub fn streamed<T: core::borrow::Borrow<GearTable>>(
    data: &[u8],
    config: &ChunkConfig,
    table: T,
    mut next_len: impl FnMut() -> usize,
    seen: &mut Seen,
) -> Vec<u64> {
    let mut chunker = Chunker::new(config, table);
    let mut cuts = Vec::new();
    let mut at = 0usize;
    let mut last_cut = 0u64;
    while at < data.len() {
        let len = next_len().min(data.len() - at);
        let mut rest = &data[at..at + len];
        if rest.is_empty() {
            let step = chunker.push(rest);
            assert_eq!(
                (step.consumed(), step.cut()),
                (0, None),
                "empty push must do nothing"
            );
            seen.pushes += 1;
        }
        while !rest.is_empty() {
            let start = at as u64;
            let step = chunker.push(rest);
            seen.pushes += 1;
            assert!(step.consumed() >= 1, "a non-empty push must read a byte");
            assert!(step.consumed() <= rest.len());
            at += step.consumed();
            rest = &rest[step.consumed()..];
            let end = at as u64;
            match step.cut() {
                Some(cut) => {
                    assert!(
                        cut + 1 >= start,
                        "cut {cut} more than 1 byte before buffer at {start}"
                    );
                    assert!(cut <= end, "cut {cut} past the consumed position {end}");
                    assert!(end - cut <= 2, "cut {cut} more than 2 bytes behind {end}");
                    assert!(cut > last_cut, "cuts must increase");
                    assert!(cut - last_cut <= u64::from(config.max()));
                    seen.trailing[(end - cut) as usize] += 1;
                    if cut + 1 == start {
                        seen.before_buffer += 1;
                    }
                    last_cut = cut;
                    cuts.push(cut);
                }
                None => assert!(rest.is_empty(), "push must read everything unless it cuts"),
            }
        }
    }
    match chunker.finish() {
        Some(total) => {
            assert_eq!(total, data.len() as u64);
            assert!(total > last_cut);
            cuts.push(total);
        }
        None => assert_eq!(
            last_cut,
            data.len() as u64,
            "no tail only on empty or exact end"
        ),
    }
    cuts
}

/// The size rules every list of chunk lengths must obey.
pub fn check_bounds(lens: &[usize], config: &ChunkConfig, total: usize) {
    assert_eq!(lens.iter().sum::<usize>(), total);
    for (index, len) in lens.iter().enumerate() {
        assert!(*len >= 1);
        assert!(
            *len <= config.max() as usize,
            "chunk {index} longer than max"
        );
        if index + 1 < lens.len() {
            assert!(
                *len >= config.min() as usize,
                "chunk {index} shorter than min"
            );
        }
    }
    assert_eq!(lens.is_empty(), total == 0);
}
