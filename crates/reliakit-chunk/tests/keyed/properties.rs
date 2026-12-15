//! Properties of the keyed mode on every front end.

use reliakit_chunk::{ChunkKey, ChunkKeyError, ChunkPrf, KeyedChunker, KeyedConfig, keyed_chunks};

use super::support::{
    BatchPrf, SplitMix, TestPrf, accepted_seed, one_shot, poly_bytes, random_bytes, read_adapter,
    streamed, test_key,
};

fn config() -> KeyedConfig {
    KeyedConfig::new(256, 4096, 10).unwrap()
}

#[test]
fn streaming_equals_one_shot_for_every_split_point() {
    let key = test_key(&config(), 1);
    let data = random_bytes(2, 9000);
    let expected = one_shot(&data, &key);
    assert!(expected.len() > 3, "the input must have several chunks");
    for split in 0..=data.len() {
        assert_eq!(streamed(&data, &key, &[split]), expected, "split {split}");
    }
}

#[test]
fn streaming_equals_one_shot_byte_by_byte_and_in_random_pieces() {
    let key = test_key(&config(), 3);
    let data = random_bytes(4, 30_000);
    let expected = one_shot(&data, &key);
    let every: Vec<usize> = (1..data.len()).collect();
    assert_eq!(streamed(&data, &key, &every), expected);
    let mut rng = SplitMix(5);
    for _ in 0..50 {
        let mut splits: Vec<usize> = (0..rng.below(40))
            .map(|_| rng.below(data.len() + 1))
            .collect();
        splits.sort_unstable();
        assert_eq!(streamed(&data, &key, &splits), expected);
    }
    for step in [1, 7, 255, 4096, 100_000] {
        assert_eq!(
            read_adapter(&data, &key, step),
            expected,
            "read step {step}"
        );
    }
}

#[test]
fn batching_does_not_change_cuts() {
    // `max - min` modulo 16 decides how the last batch before `max` lines up;
    // cover every remainder, with a cipher that rarely cuts so `max` is reached.
    for extra in 0..16u32 {
        let config =
            KeyedConfig::new(64, 1024 + extra, if extra % 2 == 0 { 22 } else { 10 }).unwrap();
        let s = accepted_seed(&config, 6 + u64::from(extra));
        let single = test_key(&config, s);
        let batched = ChunkKey::new(&config, poly_bytes(s), BatchPrf(TestPrf::new(s))).unwrap();
        let data = random_bytes(7, 20_000);
        let expected = one_shot(&data, &single);
        assert_eq!(one_shot(&data, &batched), expected, "extra {extra}");
        assert_eq!(streamed(&data, &batched, &[1, 2, 3, 1000, 1001]), expected);
    }
}

#[test]
fn bounds_hold_on_hostile_input() {
    let mut rng = SplitMix(8);
    for &(min, max, bits) in &[
        (64, 1024, 8),
        (1024, 1024, 8),
        (4096, 65_536, 22),
        (1000, 1500, 8),
    ] {
        let config = KeyedConfig::new(min, max, bits).unwrap();
        let key = test_key(&config, rng.next());
        let inputs: [Vec<u8>; 4] = [
            vec![0; 200_000],
            vec![0xFF; 200_000],
            (0..200_000).map(|i| (i % 64) as u8).collect(),
            random_bytes(rng.next(), 200_000),
        ];
        for data in &inputs {
            let ends = one_shot(data, &key);
            let mut start = 0;
            for (index, &end) in ends.iter().enumerate() {
                let len = end - start;
                assert!(len <= max as usize);
                if index + 1 < ends.len() {
                    assert!(len >= min as usize);
                }
                start = end;
            }
        }
    }
}

/// A cipher that cuts everywhere except on the empty window: the worst case
/// for small chunks, and the only way to get them from an accepted key.
struct CutsAfterEmpty;

impl ChunkPrf for CutsAfterEmpty {
    fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
        if *block == [0; 16] {
            [0xFF; 16]
        } else {
            [0; 16]
        }
    }
}

/// A cipher that never cuts: every chunk is `max` bytes.
struct NeverCuts;

impl ChunkPrf for NeverCuts {
    fn eval(&self, _: &[u8; 16]) -> [u8; 16] {
        [0xFF; 16]
    }
}

#[test]
fn a_cipher_that_always_or_never_cuts_gives_min_plus_one_or_max() {
    let config = KeyedConfig::new(64, 1024, 8).unwrap();
    // u is never 0 after one nonzero byte; use nonzero data.
    let data = vec![1u8; 10_000];
    let always = ChunkKey::new(&config, [3; 16], CutsAfterEmpty).unwrap();
    for chunk in keyed_chunks(&data, &always).take(10_000 / 65) {
        assert_eq!(chunk.len(), 65);
    }
    let never = ChunkKey::new(&config, [3; 16], NeverCuts).unwrap();
    let lens: Vec<usize> = keyed_chunks(&data, &never).map(|c| c.len()).collect();
    assert_eq!(
        lens,
        [1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 784]
    );
}

#[test]
fn a_key_that_cuts_on_the_empty_window_is_rejected() {
    // A cipher whose output for the empty window ends in 12 zero bits, found
    // by searching the test cipher's seeds.
    let mut seed = 0;
    let config = KeyedConfig::new(1024, 16_384, 12).unwrap();
    let found = loop {
        let prf = TestPrf::new(seed);
        if u128::from_be_bytes(prf.eval(&[0; 16])) & 0xFFF == 0 {
            break seed;
        }
        seed += 1;
    };
    let err = ChunkKey::new(&config, poly_bytes(found), TestPrf::new(found)).unwrap_err();
    assert_eq!(err, ChunkKeyError::EmptyWindowCuts);
    // The rejection depends on `bits`: at 13 bits the same key is rejected
    // only if its empty-window output also has a 13th zero bit.
    let thirteen = KeyedConfig::new(1024, 16_384, 13).unwrap();
    let low13 = u128::from_be_bytes(TestPrf::new(found).eval(&[0; 16])) & 0x1FFF == 0;
    assert_eq!(
        ChunkKey::new(&thirteen, poly_bytes(found), TestPrf::new(found)).is_err(),
        low13
    );
    // Always-cutting ciphers are rejected outright.
    struct AllZero;
    impl ChunkPrf for AllZero {
        fn eval(&self, _: &[u8; 16]) -> [u8; 16] {
            [0; 16]
        }
    }
    assert_eq!(
        ChunkKey::new(&config, [1; 16], AllZero).unwrap_err(),
        ChunkKeyError::EmptyWindowCuts
    );
}

#[test]
fn rejection_rate_is_about_two_to_the_minus_bits() {
    // 8 bits: about 1 key in 256 is rejected.
    let config = KeyedConfig::new(64, 1024, 8).unwrap();
    let rejected = (0..64_000u64)
        .filter(|&s| ChunkKey::new(&config, poly_bytes(s), TestPrf::new(s)).is_err())
        .count();
    assert!((150..=350).contains(&rejected), "{rejected} of 64000");
}

#[test]
fn same_key_same_cuts_different_key_different_cuts() {
    let data = random_bytes(9, 200_000);
    let a = test_key(&config(), 100);
    let a_again = test_key(&config(), 100);
    let b = test_key(&config(), 5000);
    assert_eq!(one_shot(&data, &a), one_shot(&data, &a_again));
    assert_ne!(one_shot(&data, &a), one_shot(&data, &b));

    // Changing only the poly key, or only the cipher, changes the cuts.
    let s = accepted_seed(&config(), 100);
    let other_poly = ChunkKey::new(&config(), poly_bytes(s + 1_000_000), TestPrf::new(s)).unwrap();
    assert_ne!(one_shot(&data, &a), one_shot(&data, &other_poly));
    let mut t = s + 1;
    let other_prf = loop {
        if let Ok(key) = ChunkKey::new(&config(), poly_bytes(s), TestPrf::new(t)) {
            break key;
        }
        t += 1;
    };
    assert_ne!(one_shot(&data, &a), one_shot(&data, &other_prf));
}

#[test]
fn cuts_are_pinned_across_runs_and_platforms() {
    // The test cipher, the field and the block layout use only fixed-width
    // integer operations with explicit byte order, so these ends are the same
    // on every platform. They were recorded on x86_64.
    let key = test_key(&KeyedConfig::new(64, 1024, 8).unwrap(), 42);
    let data = random_bytes(43, 3000);
    let ends = one_shot(&data, &key);
    assert_eq!(ends, PINNED, "{ends:?}");
}

const PINNED: &[usize] = &[295, 1124, 1284, 1609, 1775, 2224, 2395, 2614, 3000];

#[test]
fn work_is_linear_in_the_input() {
    let config = config();
    let s = accepted_seed(&config, 11);
    let prf = TestPrf::new(s);
    let key = ChunkKey::new(&config, poly_bytes(s), &prf).unwrap();
    for len in [0usize, 1, 255, 256, 257, 10_000, 1_000_000] {
        let data = random_bytes(len as u64, len);
        prf.calls.store(0, std::sync::atomic::Ordering::Relaxed);
        let ends = one_shot(&data, &key);
        let calls = prf.calls.load(std::sync::atomic::Ordering::Relaxed) as usize;
        // At most one call per byte after min, plus up to 15 dropped after
        // each cut.
        assert!(
            calls <= len + 15 * ends.len(),
            "{calls} calls for {len} bytes"
        );
    }
}

#[cfg(feature = "std")]
#[test]
fn borrowed_owned_and_shared_ciphers_give_the_same_cuts() {
    use std::sync::Arc;

    let config = config();
    let s = accepted_seed(&config, 12);
    let data = random_bytes(13, 40_000);
    let prf = TestPrf::new(s);
    let owned = ChunkKey::new(&config, poly_bytes(s), TestPrf::new(s)).unwrap();
    let borrowed = ChunkKey::new(&config, poly_bytes(s), &prf).unwrap();
    let shared = ChunkKey::new(&config, poly_bytes(s), Arc::new(TestPrf::new(s))).unwrap();
    let boxed: ChunkKey<Box<dyn ChunkPrf>> = ChunkKey::new(
        &config,
        poly_bytes(s),
        Box::new(TestPrf::new(s)) as Box<dyn ChunkPrf>,
    )
    .unwrap();
    let cloned = owned.clone();
    let expected = one_shot(&data, &owned);
    assert_eq!(one_shot(&data, &borrowed), expected);
    assert_eq!(one_shot(&data, &shared), expected);
    assert_eq!(one_shot(&data, &boxed), expected);
    assert_eq!(one_shot(&data, &cloned), expected);
}

#[cfg(feature = "std")]
#[test]
fn debug_output_names_no_secret() {
    let key = test_key(&config(), 14);
    let data = [0u8; 10];
    let mut chunker = KeyedChunker::new(&key);
    let _ = chunker.push(&data);
    let iter = keyed_chunks(&data, &key);
    let reader = reliakit_chunk::KeyedReadChunker::new(&data[..], &key);
    for text in [
        format!("{key:?}"),
        format!("{chunker:?}"),
        format!("{iter:?}"),
        format!("{reader:?}"),
    ] {
        assert!(
            !text.contains("seed") && !text.contains("prf") && !text.contains("k_w"),
            "{text}"
        );
    }
    assert_eq!(
        format!("{chunker:?}"),
        "KeyedChunker { config: KeyedConfig { min: 256, max: 4096, bits: 10 }, position: 10, .. }"
    );
}

#[test]
fn finish_and_empty_pushes() {
    let key = test_key(&config(), 15);
    assert_eq!(KeyedChunker::new(&key).finish(), None);
    let mut chunker = KeyedChunker::new(&key);
    assert_eq!(chunker.push(&[]).consumed(), 0);
    assert_eq!(chunker.push(&[]).cut(), None);
    assert_eq!(chunker.finish(), None);
    assert_eq!(keyed_chunks(&[], &key).next(), None);
    let mut iter = keyed_chunks(&[1u8; 300], &key);
    assert_eq!(iter.size_hint(), (1, Some(2)));
    iter.next();
    assert_eq!(iter.next(), None);
    assert_eq!(iter.size_hint(), (0, Some(0)));
}

/// Counts calls and never cuts, except that it answers the empty window too.
struct CountingNeverCuts(std::sync::atomic::AtomicU64);

impl ChunkPrf for CountingNeverCuts {
    fn eval(&self, _: &[u8; 16]) -> [u8; 16] {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        [0xFF; 16]
    }
}

#[test]
fn every_position_from_min_plus_one_to_max_minus_one_is_evaluated_once() {
    // With no cut, a chunk of `max` bytes evaluates lengths min + 1 to
    // max - 1: `max - min - 1` cipher calls. Length `min` (the empty window)
    // is checked once in `ChunkKey::new`, and length `max` ends the chunk
    // without a decision.
    for (min, max) in [
        (64u32, 1024u32),
        (100, 1100),
        (1024, 1024),
        (64, 1041),
        (1000, 1041),
    ] {
        let config = KeyedConfig::new(min, max, 8).unwrap();
        let prf = CountingNeverCuts(std::sync::atomic::AtomicU64::new(0));
        let key = ChunkKey::new(&config, [3; 16], &prf).unwrap();
        assert_eq!(prf.0.swap(0, std::sync::atomic::Ordering::Relaxed), 1);
        let chunks = 5u64;
        let data = vec![9u8; (u64::from(max) * chunks) as usize];
        // Every chunk is non-empty, so a scan that takes nothing fails here
        // instead of looping.
        let lens: Vec<usize> = keyed_chunks(&data, &key)
            .map(|c| {
                assert!(!c.is_empty());
                c.len()
            })
            .collect();
        assert_eq!(lens, vec![max as usize; chunks as usize]);
        let calls = prf.0.load(std::sync::atomic::Ordering::Relaxed);
        assert_eq!(
            calls,
            chunks * u64::from(max - min).saturating_sub(1),
            "{min} {max}"
        );
        // Pushing one byte at a time evaluates the same positions.
        prf.0.store(0, std::sync::atomic::Ordering::Relaxed);
        let every: Vec<usize> = (1..data.len()).collect();
        assert_eq!(streamed(&data, &key, &every).len(), chunks as usize);
        assert_eq!(prf.0.load(std::sync::atomic::Ordering::Relaxed), calls);
    }
}

#[test]
fn chunks_shorter_than_min_are_only_the_last() {
    let config = KeyedConfig::new(300, 2000, 8).unwrap();
    let key = test_key(&config, 21);
    for len in [1usize, 299, 300, 301] {
        let data = random_bytes(len as u64, len);
        assert_eq!(one_shot(&data, &key), vec![len], "len {len}");
        assert_eq!(streamed(&data, &key, &[len / 2]), vec![len]);
    }
}

#[cfg(feature = "std")]
#[test]
fn iterator_and_reader_debug_show_position_only() {
    let key = test_key(&config(), 22);
    let data = random_bytes(23, 5000);
    let mut iter = keyed_chunks(&data, &key);
    assert_eq!(
        format!("{iter:?}"),
        "KeyedChunks { offset: 0, remaining: 5000, .. }"
    );
    let first = iter.next().unwrap();
    assert_eq!(
        format!("{iter:?}"),
        format!(
            "KeyedChunks {{ offset: {}, remaining: {}, .. }}",
            first.len(),
            5000 - first.len()
        )
    );
    let mut reader = reliakit_chunk::KeyedReadChunker::new(&data[..], &key);
    let text =
        "KeyedReadChunker { config: KeyedConfig { min: 256, max: 4096, bits: 10 }, offset: 0, .. }";
    assert_eq!(format!("{reader:?}"), text);
    let len = reader.next_chunk().unwrap().unwrap().data().len();
    reader.next_chunk().unwrap();
    assert!(format!("{reader:?}").contains(&format!("offset: {len},")));
}

#[cfg(feature = "std")]
mod reader {
    use std::io::{self, Read};

    use reliakit_chunk::KeyedReadChunker;

    use super::super::support::{one_shot, random_bytes, test_key};
    use super::config;

    /// Returns `Interrupted` or another error before some reads, and may
    /// claim more bytes than it wrote.
    struct Flaky<'a> {
        data: &'a [u8],
        calls: usize,
        fail_every: usize,
        kind: io::ErrorKind,
        over_report: bool,
    }

    impl Read for Flaky<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.calls += 1;
            if self.calls % self.fail_every == 0 {
                return Err(io::Error::from(self.kind));
            }
            let n = self.data.len().min(buf.len()).min(700);
            buf[..n].copy_from_slice(&self.data[..n]);
            self.data = &self.data[n..];
            Ok(if self.over_report && n > 0 {
                buf.len() + 10
            } else {
                n
            })
        }
    }

    fn ends(
        reader: &mut KeyedReadChunker<'_, Flaky<'_>, impl reliakit_chunk::ChunkPrf>,
    ) -> (Vec<usize>, usize) {
        let mut ends = Vec::new();
        let mut errors = 0;
        loop {
            match reader.next_chunk() {
                Ok(Some(chunk)) => {
                    assert!(!chunk.data().is_empty());
                    ends.push(chunk.offset() as usize + chunk.data().len());
                }
                Ok(None) => return (ends, errors),
                Err(error) => {
                    assert_eq!(error.kind(), io::ErrorKind::Other);
                    errors += 1;
                }
            }
        }
    }

    #[test]
    fn interrupted_reads_are_retried_and_lose_nothing() {
        let key = test_key(&config(), 24);
        let data = random_bytes(25, 30_000);
        let flaky = Flaky {
            data: &data,
            calls: 0,
            fail_every: 3,
            kind: io::ErrorKind::Interrupted,
            over_report: false,
        };
        let mut reader = KeyedReadChunker::new(flaky, &key);
        let (got, errors) = ends(&mut reader);
        assert_eq!(errors, 0, "Interrupted must never reach the caller");
        assert_eq!(got, one_shot(&data, &key));
    }

    #[test]
    fn other_errors_are_returned_and_the_stream_continues() {
        let key = test_key(&config(), 26);
        let data = random_bytes(27, 30_000);
        let flaky = Flaky {
            data: &data,
            calls: 0,
            fail_every: 4,
            kind: io::ErrorKind::Other,
            over_report: false,
        };
        let mut reader = KeyedReadChunker::new(flaky, &key);
        let (got, errors) = ends(&mut reader);
        assert!(errors > 0);
        assert_eq!(got, one_shot(&data, &key));
        assert!(reader.into_inner().data.is_empty());
    }

    #[test]
    fn a_reader_that_over_reports_does_not_panic() {
        let key = test_key(&config(), 28);
        let data = random_bytes(29, 30_000);
        let flaky = Flaky {
            data: &data,
            calls: 0,
            fail_every: usize::MAX,
            kind: io::ErrorKind::Other,
            over_report: true,
        };
        let mut reader = KeyedReadChunker::new(flaky, &key);
        let mut total = 0;
        while let Some(chunk) = reader.next_chunk().unwrap() {
            assert!(!chunk.data().is_empty() && chunk.data().len() <= 4096);
            total += chunk.data().len();
        }
        assert!(total >= data.len());
    }
}
