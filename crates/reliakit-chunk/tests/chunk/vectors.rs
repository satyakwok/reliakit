//! Exact cut points from the `fastcdc` crate, v2020 module.
//!
//! The expected chunk lengths in `fastcdc_v2020.in` were produced by a
//! generator kept outside this workspace (`fastcdc` is not a dependency of
//! anything here), from:
//!
//! - fastcdc 5.0.0, commit eeb3cbe8ed4eeef020aa346707bbdb29abd814ad
//!   (`FastCDC::with_level_and_seed` for seeded tables, the public `cut_gear`
//!   with `gear_ls[i] = gear[i] << 1` for custom tables),
//! - cross-checked byte for byte against commit
//!   b025a70229a13d9482c943d27e494c40e84e0892.
//!
//! Inputs are rebuilt here with the same SplitMix64 generator the generator
//! program used.

use reliakit_chunk::{ChunkConfig, GearTable};

use crate::support::{
    LEVELS, Seen, SplitMix, check_bounds, ends, one_shot, random_bytes, random_table, streamed,
};

#[derive(Clone, Copy)]
enum Table {
    /// `GearTable::with_seed`.
    Seed(u64),
    /// `GearTable::from_array` over 256 SplitMix64 outputs from this seed.
    Custom(u64),
}

#[derive(Clone, Copy)]
enum Input {
    /// SplitMix64 bytes from this seed.
    Random(u64),
    Zeros,
    /// All bytes `0xFF`.
    Ones,
    /// SplitMix64 bytes from this seed, each masked to its low two bits.
    Low(u64),
}

struct Vector {
    min: u32,
    avg: u32,
    max: u32,
    level: usize,
    table: Table,
    input: Input,
    len: usize,
    chunks: &'static [usize],
}

const VECTORS: &[Vector] = &include!("fastcdc_v2020.in");

impl Vector {
    fn config(&self) -> ChunkConfig {
        ChunkConfig::new(self.min, self.avg, self.max)
            .expect("vector sizes are valid")
            .with_level(LEVELS[self.level])
    }

    fn table(&self) -> GearTable {
        match self.table {
            Table::Seed(seed) => GearTable::with_seed(seed),
            Table::Custom(seed) => random_table(seed),
        }
    }

    fn data(&self) -> Vec<u8> {
        match self.input {
            Input::Random(seed) => random_bytes(seed, self.len),
            Input::Zeros => vec![0; self.len],
            Input::Ones => vec![0xFF; self.len],
            Input::Low(seed) => {
                let mut data = random_bytes(seed, self.len);
                data.iter_mut().for_each(|byte| *byte &= 3);
                data
            }
        }
    }

    fn name(&self, index: usize) -> String {
        format!(
            "vector {index}: {}/{}/{} level {} len {}",
            self.min, self.avg, self.max, self.level, self.len
        )
    }
}

/// Small inputs get every kind of buffer split; the multi-megabyte ones only
/// the cheap kinds.
const SMALL: usize = 500_000;

#[test]
fn one_shot_matches_fastcdc() {
    for (index, vector) in VECTORS.iter().enumerate() {
        let (config, table, data) = (vector.config(), vector.table(), vector.data());
        let lens = one_shot(&data, &config, &table);
        assert_eq!(lens, vector.chunks, "{}", vector.name(index));
        check_bounds(&lens, &config, data.len());
    }
}

#[test]
fn streaming_matches_fastcdc() {
    let mut rng = SplitMix(0x57AE_A111);
    let mut seen = Seen::default();
    for (index, vector) in VECTORS.iter().enumerate() {
        let (config, table, data) = (vector.config(), vector.table(), vector.data());
        let want = ends(vector.chunks);
        let name = vector.name(index);

        let whole = streamed(&data, &config, &table, || usize::MAX, &mut seen);
        assert_eq!(whole, want, "{name}, one buffer");

        let max = vector.max as usize;
        let large = streamed(&data, &config, &table, || rng.below(3 * max), &mut seen);
        assert_eq!(large, want, "{name}, large random buffers");

        if vector.len <= SMALL {
            let single = streamed(&data, &config, &table, || 1, &mut seen);
            assert_eq!(single, want, "{name}, one byte per push");
            let tiny = streamed(&data, &config, &table, || rng.below(8), &mut seen);
            assert_eq!(tiny, want, "{name}, tiny random buffers");
        }
    }
    // Every way a cut can be reported was exercised.
    assert!(seen.trailing.iter().all(|count| *count > 0), "{seen:?}");
    assert!(seen.before_buffer > 0, "{seen:?}");
}

#[cfg(feature = "std")]
#[test]
fn read_chunker_matches_fastcdc() {
    use reliakit_chunk::ReadChunker;
    use std::io::Read;

    /// Hands out the data in reads of varying, mostly short, lengths.
    struct Erratic<'a> {
        data: &'a [u8],
        rng: SplitMix,
        limit: usize,
    }
    impl Read for Erratic<'_> {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            let count = (1 + self.rng.below(self.limit))
                .min(out.len())
                .min(self.data.len());
            out[..count].copy_from_slice(&self.data[..count]);
            self.data = &self.data[count..];
            Ok(count)
        }
    }

    for (index, vector) in VECTORS.iter().enumerate() {
        let (config, table, data) = (vector.config(), vector.table(), vector.data());
        let limit = if vector.len <= SMALL { 700 } else { 3_000_000 };
        let source = Erratic {
            data: &data,
            rng: SplitMix(index as u64),
            limit,
        };
        let mut reader = ReadChunker::new(source, &config, &table);
        let mut lens = Vec::new();
        let mut offset = 0u64;
        while let Some(chunk) = reader.next_chunk().expect("the reader never fails") {
            assert_eq!(chunk.offset(), offset);
            let range = offset as usize..offset as usize + chunk.data().len();
            assert_eq!(chunk.data(), &data[range], "{}", vector.name(index));
            offset += chunk.data().len() as u64;
            lens.push(chunk.data().len());
        }
        assert_eq!(lens, vector.chunks, "{}", vector.name(index));
        assert!(reader.next_chunk().expect("still no failure").is_none());
    }
}

#[test]
fn vectors_cover_what_the_test_plan_asks_for() {
    assert_eq!(VECTORS.len(), 295);
    let has = |test: &dyn Fn(&Vector) -> bool| VECTORS.iter().any(test);
    for level in 0..4 {
        assert!(has(
            &|v| v.level == level && matches!(v.table, Table::Seed(0))
        ));
        assert!(has(
            &|v| v.level == level && matches!(v.table, Table::Seed(seed) if seed != 0)
        ));
        assert!(has(
            &|v| v.level == level && matches!(v.table, Table::Custom(_))
        ));
    }
    // A seed with bits above 47, which no mask can see.
    assert!(has(
        &|v| matches!(v.table, Table::Seed(seed) if seed >> 48 != 0)
    ));
    // Lower and upper bounds of every size.
    assert!(has(&|v| (v.min, v.avg, v.max) == (64, 256, 1024)));
    assert!(has(&|v| (v.min, v.avg, v.max)
        == (1_048_576, 4_194_304, 16_777_216)
        && v.chunks.len() > 2));
    // Degenerate orderings.
    assert!(has(&|v| v.min == v.avg && v.avg == v.max));
    assert!(has(&|v| v.min == v.avg && v.avg < v.max));
    assert!(has(&|v| v.min < v.avg && v.avg == v.max));
    // Input kinds and lengths.
    assert!(has(
        &|v| matches!(v.input, Input::Zeros) && v.len > v.max as usize
    ));
    assert!(has(
        &|v| matches!(v.input, Input::Ones) && v.len > v.max as usize
    ));
    assert!(has(&|v| matches!(v.input, Input::Low(_))));
    assert!(has(&|v| v.len == 0 && v.chunks.is_empty()));
    assert!(has(&|v| v.len > 0
        && v.len < v.min as usize
        && v.chunks.len() == 1));
    assert!(has(&|v| v.len == v.min as usize && v.chunks.len() == 1));
    assert!(has(&|v| v.len == v.max as usize));
    assert!(has(&|v| matches!(v.input, Input::Random(_))
        && v.len % 2 == 1
        && v.chunks.len() > 10));
    assert!(has(&|v| matches!(v.input, Input::Random(_))
        && v.len % 2 == 0
        && v.chunks.len() > 10));
    // A final chunk shorter than min.
    assert!(has(
        &|v| v.chunks.len() > 1 && *v.chunks.last().unwrap() < v.min as usize
    ));
}
