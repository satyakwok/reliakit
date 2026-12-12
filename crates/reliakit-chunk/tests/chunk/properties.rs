//! Properties that must hold for every configuration, table and input, and a
//! deterministic in-test fuzzer. No third-party crates: inputs come from the
//! SplitMix64 generator in `support`.

use std::rc::Rc;
use std::sync::Arc;

use reliakit_chunk::{ChunkConfig, Chunker, GearTable, chunks};

use crate::support::{
    LEVELS, Seen, SplitMix, check_bounds, ends, one_shot, random_bytes, random_table, small_config,
    streamed,
};

/// Inputs of several kinds, so both hits and forced cuts show up.
fn varied_bytes(rng: &mut SplitMix, len: usize) -> Vec<u8> {
    let mut data = random_bytes(rng.next(), len);
    match rng.below(6) {
        0 => data.fill(0),
        1 => data.fill(0xFF),
        2 => data.iter_mut().for_each(|byte| *byte &= 1),
        3 => {
            // Long constant runs between random stretches.
            let mut at = 0;
            while at < data.len() {
                let run = (1 + rng.below(3000)).min(data.len() - at);
                if rng.below(2) == 0 {
                    data[at..at + run].fill(rng.below(256) as u8);
                }
                at += run;
            }
        }
        _ => {}
    }
    data
}

fn any_table(rng: &mut SplitMix) -> GearTable {
    match rng.below(5) {
        0 => GearTable::DEFAULT,
        1 => GearTable::with_seed(rng.next()),
        _ => random_table(rng.next()),
    }
}

#[test]
fn chunks_cover_the_input_within_min_and_max() {
    let mut rng = SplitMix(0xC0FE);
    for _ in 0..400 {
        let config = small_config(&mut rng);
        let table = any_table(&mut rng);
        let len = rng.below(40_000);
        let data = varied_bytes(&mut rng, len);
        // `one_shot` checks contiguity and coverage; rebuild the bytes too.
        let lens = one_shot(&data, &config, &table);
        check_bounds(&lens, &config, data.len());
        let rebuilt: Vec<u8> = chunks(&data, &config, &table)
            .flat_map(|chunk| data[chunk.range()].iter().copied())
            .collect();
        assert_eq!(rebuilt, data);
    }
}

#[test]
fn streaming_equals_one_shot_for_any_buffer_split() {
    let mut rng = SplitMix(0x5EED_0001);
    let mut seen = Seen::default();
    for case in 0..400 {
        let config = small_config(&mut rng);
        let table = any_table(&mut rng);
        let len = rng.below(30_000);
        let data = varied_bytes(&mut rng, len);
        let want = ends(&one_shot(&data, &config, &table));

        let got = match case % 4 {
            0 => streamed(&data, &config, &table, || 1, &mut seen),
            // Sizes 0 to 3, so empty pushes are mixed in.
            1 => streamed(&data, &config, &table, || rng.below(4), &mut seen),
            2 => streamed(&data, &config, &table, || rng.below(5000), &mut seen),
            _ => streamed(&data, &config, &table, || usize::MAX, &mut seen),
        };
        assert_eq!(got, want, "case {case}, {config:?}, len {len}");
    }
    assert!(seen.trailing.iter().all(|count| *count > 100), "{seen:?}");
    assert!(seen.before_buffer > 100, "{seen:?}");
}

#[test]
fn every_table_holder_gives_the_same_cut_points() {
    let mut rng = SplitMix(0x401D);
    let mut seen = Seen::default();
    for _ in 0..40 {
        let config = small_config(&mut rng);
        let table = random_table(rng.next());
        let data = random_bytes(rng.next(), 20_000);
        let want = ends(&one_shot(&data, &config, &table));

        let owned: Vec<u64> = chunks(&data, &config, table.clone())
            .map(|chunk| chunk.offset() + chunk.len() as u64)
            .collect();
        assert_eq!(owned, want);

        assert_eq!(streamed(&data, &config, &table, || 777, &mut seen), want);
        assert_eq!(
            streamed(&data, &config, table.clone(), || 777, &mut seen),
            want
        );
        assert_eq!(
            streamed(&data, &config, Box::new(table.clone()), || 777, &mut seen),
            want
        );
        assert_eq!(
            streamed(&data, &config, Rc::new(table.clone()), || 777, &mut seen),
            want
        );
        let shared = Arc::new(table);
        assert_eq!(
            streamed(&data, &config, Arc::clone(&shared), || 777, &mut seen),
            want
        );
        assert_eq!(streamed(&data, &config, shared, || 777, &mut seen), want);
    }
}

#[test]
fn a_chunker_can_live_in_a_struct_next_to_nothing_else() {
    // The case a borrowed-only design could not express: one value that owns
    // both the table and the chunker, moved around freely.
    struct Session {
        chunker: Chunker<GearTable>,
    }
    let config = ChunkConfig::new(64, 256, 1024).expect("valid sizes");
    let session = Session {
        chunker: Chunker::new(&config, GearTable::with_seed(5)),
    };
    let mut moved = Box::new(session);
    let step = moved.chunker.push(&[0u8; 100]);
    assert_eq!((step.consumed(), step.cut()), (100, None));
    assert_eq!(moved.chunker.finish(), Some(100));
}

#[test]
fn degenerate_tables_still_obey_every_rule() {
    let mut rng = SplitMix(0xDE6E);
    let mut seen = Seen::default();
    let tables = [
        GearTable::from_array([0; 256]),
        GearTable::from_array([u64::MAX; 256]),
        GearTable::from_array([0x5555_5555_5555_5555; 256]),
        GearTable::from_array([1; 256]),
        GearTable::from_array([1 << 63; 256]),
    ];
    for table in &tables {
        for _ in 0..30 {
            let config = small_config(&mut rng);
            let len = rng.below(20_000);
            let data = varied_bytes(&mut rng, len);
            let lens = one_shot(&data, &config, table);
            check_bounds(&lens, &config, data.len());
            let got = streamed(&data, &config, table, || rng.below(9), &mut seen);
            assert_eq!(got, ends(&lens));
        }
    }
    // The all-zero table hits at the first complete pair after `min`.
    let config = ChunkConfig::new(64, 256, 1024).expect("valid sizes");
    let lens = one_shot(&[9u8; 1000], &config, &tables[0]);
    assert_eq!(lens[..15], [64; 15]);
    assert_eq!(lens[15], 40);
}

#[test]
fn hostile_input_is_held_between_min_and_max() {
    // Whatever the bytes are, no chunk but the last leaves [min, max].
    let config = ChunkConfig::new(128, 512, 2048).expect("valid sizes");
    let mut rng = SplitMix(0xBAD);
    for round in 0..200 {
        let len = 10_000 + rng.below(5000);
        let mut data = random_bytes(rng.next(), len);
        // Repeat one short pattern: the most a hostile sender can lean on.
        let period = 1 + rng.below(40);
        for index in period..data.len() {
            data[index] = data[index - period];
        }
        let lens = one_shot(&data, &config, &GearTable::DEFAULT);
        check_bounds(&lens, &config, data.len());
        assert!(lens.len() >= len / 2048, "round {round}");
        assert!(lens.len() <= len / 128 + 1, "round {round}");
    }
}

/// Returns how many chunk ends of `before` after `edit_at` do not reappear,
/// shifted by `delta`, in `after`.
fn disturbed(before: &[u64], after: &[u64], edit_at: u64, removed: u64, delta: i64) -> usize {
    before
        .iter()
        .filter(|end| **end >= edit_at + removed)
        .filter(|end| !after.contains(&((**end as i64 + delta) as u64)))
        .count()
}

/// Applies one edit in the middle of `data` and returns the chunk ends
/// before and after it, with where the edit was and how lengths shifted.
fn edit(
    rng: &mut SplitMix,
    data: &[u8],
    config: &ChunkConfig,
    table: &GearTable,
) -> (Vec<u64>, Vec<u64>, u64, u64, i64) {
    let before = ends(&one_shot(data, config, table));
    let edit_at = 20_000 + rng.below(10_000);
    let removed = rng.below(300);
    let inserted = random_bytes(rng.next(), rng.below(300));
    let mut edited = data[..edit_at].to_vec();
    edited.extend_from_slice(&inserted);
    edited.extend_from_slice(&data[edit_at + removed..]);
    let after = ends(&one_shot(&edited, config, table));
    let delta = inserted.len() as i64 - removed as i64;
    (before, after, edit_at as u64, removed as u64, delta)
}

#[test]
fn chunks_that_end_before_an_edit_never_change() {
    // Holds for every configuration and table: a cut depends only on the
    // bytes of its own chunk and on one more byte existing after it.
    let mut rng = SplitMix(0xED17);
    for _ in 0..200 {
        let config = small_config(&mut rng);
        let table = any_table(&mut rng);
        let data = random_bytes(rng.next(), 60_000);
        let (before, after, edit_at, _, _) = edit(&mut rng, &data, &config, &table);
        let untouched = |list: &[u64]| -> Vec<u64> {
            list.iter().copied().filter(|end| *end < edit_at).collect()
        };
        assert_eq!(untouched(&before), untouched(&after));
        assert!(untouched(&before).len() > 3);
    }
}

#[test]
fn an_edit_in_the_middle_changes_only_nearby_chunks() {
    // With sizes shaped like the presets (min = avg / 4, max = avg * 4), the
    // chunk lists fall back in step soon after the edit. Stronger
    // normalization takes longer to do so. Measured with this seed over 180
    // edits per level, as (worst, total) chunks disturbed after the edit:
    // level 0 (2, 38), level 1 (8, 150), level 2 (8, 283), level 3 (37, 839).
    // The limits below leave some room above those.
    let limits = [(4, 60), (12, 220), (12, 400), (50, 1100)];
    let mut rng = SplitMix(0xED18);
    for (level, (worst_limit, total_limit)) in LEVELS.into_iter().zip(limits) {
        let (mut worst, mut total, mut trials) = (0, 0, 0);
        for avg in [256u32, 512, 1024] {
            let config = ChunkConfig::new(avg / 4, avg, avg * 4)
                .expect("valid sizes")
                .with_level(level);
            for _ in 0..60 {
                let table = any_table(&mut rng);
                let data = random_bytes(rng.next(), 60_000);
                let (before, after, edit_at, removed, delta) =
                    edit(&mut rng, &data, &config, &table);
                let lost = disturbed(&before, &after, edit_at, removed, delta);
                let following = before
                    .iter()
                    .filter(|end| **end >= edit_at + removed)
                    .count();
                assert!(following > 10);
                // The last chunks are the same again.
                let last = *before.last().expect("chunks exist");
                assert_eq!(after.last().copied(), Some((last as i64 + delta) as u64));
                worst = worst.max(lost);
                total += lost;
                trials += 1;
            }
        }
        assert_eq!(trials, 180);
        assert!(worst <= worst_limit, "{level:?}: worst {worst}");
        assert!(total <= total_limit, "{level:?}: total {total}");
    }
}

#[test]
fn edge_cases_from_the_design() {
    let config = ChunkConfig::new(64, 256, 1024).expect("valid sizes");
    let table = GearTable::DEFAULT;

    // Empty input: no chunks, and finish reports no tail.
    assert_eq!(chunks(&[], &config, &table).count(), 0);
    assert_eq!(Chunker::new(&config, &table).finish(), None);

    // Up to and including min: one chunk.
    for len in [1usize, 2, 63, 64] {
        let data = random_bytes(len as u64, len);
        assert_eq!(one_shot(&data, &config, &table), [len]);
    }

    // An empty push changes nothing, before or in the middle of a stream.
    let mut chunker = Chunker::new(&config, &table);
    let step = chunker.push(&[]);
    assert_eq!((step.consumed(), step.cut()), (0, None));
    let step = chunker.push(&[1, 2, 3]);
    assert_eq!((step.consumed(), step.cut()), (3, None));
    let step = chunker.push(&[]);
    assert_eq!((step.consumed(), step.cut()), (0, None));
    assert_eq!(chunker.finish(), Some(3));

    // One byte at a time is valid.
    let mut chunker = Chunker::new(&config, &table);
    for _ in 0..10 {
        let step = chunker.push(&[0]);
        assert_eq!((step.consumed(), step.cut()), (1, None));
    }
    assert_eq!(chunker.finish(), Some(10));

    // Exactly max bytes with no hit: one chunk, cut at max, and no tail.
    let mut chunker = Chunker::new(&config, &table);
    let step = chunker.push(&[0u8; 1024]);
    assert_eq!((step.consumed(), step.cut()), (1024, Some(1024)));
    assert_eq!(chunker.finish(), None);

    // One byte more leaves a one-byte final chunk, shorter than min.
    let mut chunker = Chunker::new(&config, &table);
    let step = chunker.push(&[0u8; 1025]);
    assert_eq!((step.consumed(), step.cut()), (1024, Some(1024)));
    let step = chunker.push(&[0]);
    assert_eq!((step.consumed(), step.cut()), (1, None));
    assert_eq!(chunker.finish(), Some(1025));
}

#[test]
fn a_candidate_at_the_last_byte_needs_one_more_byte() {
    // Find inputs whose last byte is a first-of-pair candidate: one-shot over
    // the input gives one chunk, and one more byte reveals a cut there.
    let config = ChunkConfig::new(64, 256, 1024).expect("valid sizes");
    let table = GearTable::DEFAULT;
    let mut rng = SplitMix(0x7A11);
    let mut found = 0;
    for _ in 0..40_000 {
        let len = 65 + 2 * rng.below(60);
        let mut data = random_bytes(rng.next(), len + 1);
        let short = one_shot(&data[..len], &config, &table);
        let long = one_shot(&data, &config, &table);
        if short == [len] && long == [len - 1, 2] {
            found += 1;
            // Streaming agrees: nothing is reported until the byte arrives,
            // and then the cut lies one byte before that push.
            let mut chunker = Chunker::new(&config, &table);
            let step = chunker.push(&data[..len]);
            assert_eq!((step.consumed(), step.cut()), (len, None));
            let step = chunker.push(&data[len..]);
            assert_eq!((step.consumed(), step.cut()), (1, Some(len as u64 - 1)));
            assert_eq!(chunker.finish(), Some(len as u64 + 1));
            // Ending the stream instead drops the candidate.
            let mut chunker = Chunker::new(&config, &table);
            let _ = chunker.push(&data[..len]);
            assert_eq!(chunker.finish(), Some(len as u64));
            // The value of the extra byte does not matter, only that it exists.
            data[len] ^= 0xA5;
            assert_eq!(one_shot(&data, &config, &table), [len - 1, 2]);
        }
    }
    assert!(found >= 20, "only {found} candidates found");
}

#[test]
fn debug_output_shows_position_and_never_the_table() {
    let config = ChunkConfig::new(64, 256, 1024).expect("valid sizes");
    let mut chunker = Chunker::new(&config, GearTable::with_seed(0xDEAD_BEEF_CAFE));
    let _ = chunker.push(&[0u8; 1100]);
    let _ = chunker.push(&[0u8; 76]);
    let text = format!("{chunker:?}");
    assert!(text.starts_with("Chunker {"), "{text}");
    assert!(text.contains("chunk_start: 1024"), "{text}");
    assert!(text.contains("chunk_len: 76"), "{text}");
    assert!(text.contains("avg: 256"), "{text}");
    assert!(!text.contains("GearTable"), "{text}");
    assert!(!text.contains("hash"), "{text}");
    assert!(!text.to_lowercase().contains("beef"), "{text}");
}

#[test]
fn fuzz_chunkers_never_panic_and_always_agree() {
    // Deterministic in-test fuzzing: arbitrary bytes, configurations, tables
    // and buffer splits. Nothing panics, sizes stay in bounds, and the
    // streaming chunker agrees with the one-shot iterator.
    let mut rng = SplitMix(0xF022);
    let mut seen = Seen::default();
    for _ in 0..3000 {
        let config = small_config(&mut rng);
        let table = match rng.below(4) {
            0 => GearTable::from_array([rng.next(); 256]),
            _ => any_table(&mut rng),
        };
        let len = match rng.below(8) {
            0 => rng.below(4),
            1 => config.min() as usize + rng.below(3),
            2 => config.max() as usize - 1 + rng.below(3),
            _ => rng.below(9000),
        };
        let data = varied_bytes(&mut rng, len);
        let lens = one_shot(&data, &config, &table);
        check_bounds(&lens, &config, data.len());
        // At least 2, so a buffer size of 0 cannot repeat forever.
        let widest = 2 + rng.below(4000);
        let bound = 2 + rng.below(widest);
        let got = streamed(&data, &config, &table, || rng.below(bound), &mut seen);
        assert_eq!(got, ends(&lens));
    }
    assert!(seen.pushes > 100_000, "{seen:?}");
}

#[test]
fn fuzz_config_validation_is_total_and_consistent() {
    // Arbitrary triples: `new` never panics, and it accepts exactly the
    // triples the documented rules allow.
    let mut rng = SplitMix(0xC0F1);
    let mut accepted = 0;
    for round in 0..200_000 {
        let pick = |rng: &mut SplitMix| match rng.below(4) {
            0 => rng.next() as u32,
            1 => rng.below(40_000_000) as u32,
            2 => (rng.below(20_000) as u32) & !1,
            _ => 1 << rng.below(26),
        };
        let (min, avg, max) = (pick(&mut rng), pick(&mut rng), pick(&mut rng));
        let valid = (64..=1_048_576).contains(&min)
            && (256..=4_194_304).contains(&avg)
            && (1024..=16_777_216).contains(&max)
            && min % 2 == 0
            && avg % 2 == 0
            && max % 2 == 0
            && min <= avg
            && avg <= max;
        let result = ChunkConfig::new(min, avg, max);
        assert_eq!(result.is_ok(), valid, "round {round}: {min}/{avg}/{max}");
        if let Ok(config) = result {
            accepted += 1;
            assert_eq!((config.min(), config.avg(), config.max()), (min, avg, max));
            // Every accepted configuration can chunk.
            if accepted % 50 == 0 {
                let data = random_bytes(u64::from(min), 3000);
                let lens = one_shot(&data, &config, &GearTable::DEFAULT);
                check_bounds(&lens, &config, data.len());
            }
        }
    }
    assert!(accepted > 1000, "only {accepted} valid triples");
}

#[cfg(feature = "std")]
mod read {
    use std::io::{self, Read};

    use reliakit_chunk::{ChunkConfig, GearTable, ReadChunker};

    use crate::support::{
        SplitMix, check_bounds, one_shot, random_bytes, random_table, small_config,
    };

    /// A reader that misbehaves in every way a reader may: short reads,
    /// `Interrupted`, and real errors that go away on the next call.
    struct Flaky<'a> {
        data: &'a [u8],
        rng: SplitMix,
        failures: u32,
        interruptions: u32,
    }

    impl Read for Flaky<'_> {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            match self.rng.below(10) {
                0 => {
                    self.interruptions += 1;
                    Err(io::Error::from(io::ErrorKind::Interrupted))
                }
                1 => {
                    self.failures += 1;
                    Err(io::Error::other("flaky"))
                }
                _ => {
                    let count = (1 + self.rng.below(900))
                        .min(out.len())
                        .min(self.data.len());
                    out[..count].copy_from_slice(&self.data[..count]);
                    self.data = &self.data[count..];
                    Ok(count)
                }
            }
        }
    }

    #[test]
    fn read_chunker_equals_one_shot_through_a_flaky_reader() {
        let mut rng = SplitMix(0x2EAD);
        let (mut failures, mut interruptions) = (0, 0);
        for _ in 0..150 {
            let config = small_config(&mut rng);
            let table = random_table(rng.next());
            let data = random_bytes(rng.next(), rng.below(40_000));
            let want = one_shot(&data, &config, &table);

            let source = Flaky {
                data: &data,
                rng: SplitMix(rng.next()),
                failures: 0,
                interruptions: 0,
            };
            let mut reader = ReadChunker::new(source, &config, table.clone());
            let mut lens = Vec::new();
            let mut rebuilt = Vec::new();
            let mut seen_errors = 0;
            loop {
                match reader.next_chunk() {
                    Ok(Some(chunk)) => {
                        assert_eq!(chunk.offset(), rebuilt.len() as u64);
                        assert!(!chunk.data().is_empty());
                        lens.push(chunk.data().len());
                        rebuilt.extend_from_slice(chunk.data());
                    }
                    Ok(None) => break,
                    Err(error) => {
                        // Only real errors surface, and the stream goes on.
                        assert_eq!(error.kind(), io::ErrorKind::Other);
                        seen_errors += 1;
                    }
                }
            }
            assert_eq!(rebuilt, data);
            assert_eq!(lens, want);
            check_bounds(&lens, &config, data.len());
            let source = reader.into_inner();
            assert!(source.data.is_empty());
            assert_eq!(seen_errors, source.failures);
            failures += source.failures;
            interruptions += source.interruptions;
        }
        assert!(
            failures > 100 && interruptions > 100,
            "{failures} {interruptions}"
        );
    }

    #[test]
    fn read_chunker_handles_the_end_of_the_stream() {
        let config = ChunkConfig::new(64, 256, 1024).expect("valid sizes");

        let mut empty = ReadChunker::new(io::empty(), &config, &GearTable::DEFAULT);
        assert!(empty.next_chunk().expect("empty reader").is_none());
        assert!(empty.next_chunk().expect("empty reader").is_none());

        // Exactly max bytes with no hit: one full chunk and then the end.
        let mut exact = ReadChunker::new(&[0u8; 1024][..], &config, &GearTable::DEFAULT);
        let chunk = exact
            .next_chunk()
            .expect("slice reader")
            .expect("one chunk");
        assert_eq!((chunk.offset(), chunk.data().len()), (0, 1024));
        assert!(exact.next_chunk().expect("slice reader").is_none());

        // A short tail after full chunks.
        let mut tail = ReadChunker::new(&[0u8; 2049][..], &config, GearTable::DEFAULT);
        let mut got = Vec::new();
        while let Some(chunk) = tail.next_chunk().expect("slice reader") {
            got.push((chunk.offset(), chunk.data().len()));
        }
        assert_eq!(got, [(0, 1024), (1024, 1024), (2048, 1)]);
    }

    #[test]
    fn read_chunker_survives_a_reader_that_overstates_its_count() {
        /// Claims to have written far more than the space it was given.
        struct Liar(u32);
        impl Read for Liar {
            fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
                if self.0 == 0 {
                    return Ok(0);
                }
                self.0 -= 1;
                out.fill(0);
                Ok(out.len() + 1_000_000)
            }
        }
        let config = ChunkConfig::new(64, 256, 1024).expect("valid sizes");
        let mut reader = ReadChunker::new(Liar(3), &config, &GearTable::DEFAULT);
        let mut total = 0;
        while let Some(chunk) = reader.next_chunk().expect("the liar never errors") {
            assert!(chunk.data().len() <= 1024);
            total += chunk.data().len();
        }
        // The count is clamped to the buffer: three reads of at most 1024.
        assert_eq!(total, 3 * 1024);
    }

    #[test]
    fn read_chunker_returns_the_reader_and_hides_the_table_in_debug() {
        let config = ChunkConfig::new(64, 256, 1024).expect("valid sizes");
        let data = [0u8; 1500];
        let mut reader = ReadChunker::new(&data[..], &config, GearTable::with_seed(0xFACE_FEED));
        let _ = reader.next_chunk().expect("slice reader");
        let _ = reader.next_chunk().expect("slice reader");
        let text = format!("{reader:?}");
        assert!(text.starts_with("ReadChunker {"), "{text}");
        assert!(text.contains("offset: 1024"), "{text}");
        assert!(text.contains("buffered: 476"), "{text}");
        assert!(text.contains("max: 1024"), "{text}");
        assert!(!text.contains("GearTable"), "{text}");
        assert!(!text.to_lowercase().contains("feed"), "{text}");
        // Everything was already read into the buffer.
        assert!(reader.into_inner().is_empty());

        let untouched = ReadChunker::new(&data[..], &config, &GearTable::DEFAULT);
        assert_eq!(untouched.into_inner().len(), 1500);
    }
}
