//! A direct transcription of the paper, slow and independent of the crate.
//!
//! `f_chk` is Fig. 1 of ePrint 2025/558 with the maximum checked on the chunk
//! length, and `PhteModel` is Chk-PHTE from Fig. 4 with `w = 64`,
//! `btof(b) = b`, `ftob(u)` = `u` little-endian then 8 zero bytes, and the
//! decision `c mod 2^bits = 0` with `c` the output read big-endian. Field
//! arithmetic is plain `u128 % p`.

use reliakit_chunk::{ChunkPrf, KeyedConfig};

use super::support::{
    SplitMix, TestPrf, accepted_seed, one_shot, poly_bytes, random_bytes, read_adapter, streamed,
    test_key,
};

const P: u128 = 0xFFFF_FFFF_0000_0001;
const W: usize = 64;

struct PhteModel<'a> {
    k: u128,
    prf: &'a dyn ChunkPrf,
    bits: u32,
}

/// The state of Fig. 4: `u` and the window `W`.
struct State {
    u: u128,
    window: Vec<u8>,
}

impl PhteModel<'_> {
    fn init(&self) -> State {
        State {
            u: 0,
            window: Vec::new(),
        }
    }

    fn update(&self, state: &mut State, b: u8) {
        let b_old = if state.window.len() == W {
            state.window.remove(0)
        } else {
            0
        };
        let mut k_pow = 1u128;
        for _ in 0..W - 1 {
            k_pow = k_pow * self.k % P;
        }
        state.u = (state.u + P - u128::from(b_old) * k_pow % P) % P;
        state.u = (state.u * self.k + u128::from(b)) % P;
        state.window.push(b);
    }

    fn eval(&self, state: &State) -> bool {
        let mut block = [0u8; 16];
        block[..8].copy_from_slice(&(state.u as u64).to_le_bytes());
        let c = u128::from_be_bytes(self.prf.eval(&block));
        c % (1u128 << self.bits) == 0
    }
}

/// Fig. 1: the end of the chunk that starts at `i`.
fn f_chk(data: &[u8], i: usize, min: usize, max: usize, model: &PhteModel<'_>) -> usize {
    let mut j = i + min;
    if j >= data.len() {
        return data.len();
    }
    let mut state = model.init();
    while j < data.len() && j - i < max && !model.eval(&state) {
        model.update(&mut state, data[j]);
        j += 1;
    }
    j
}

fn model_ends(data: &[u8], config: &KeyedConfig, seed_used: u64) -> Vec<usize> {
    let prf = TestPrf::new(seed_used);
    let k = u128::from_be_bytes(poly_bytes(seed_used)) % P;
    let model = PhteModel {
        k,
        prf: &prf,
        bits: config.bits(),
    };
    let (min, max) = (config.min() as usize, config.max() as usize);
    let mut ends = Vec::new();
    let mut i = 0;
    while i < data.len() {
        i = f_chk(data, i, min, max, &model);
        ends.push(i);
    }
    ends
}

#[test]
fn every_front_end_matches_figure_1() {
    let mut rng = SplitMix(0xF161);
    let configs = [
        (64, 1024, 8),
        (64, 1024, 22),
        (100, 1100, 9),
        (1024, 1024, 8),
        (300, 2000, 10),
        (64, 4096, 12),
    ];
    for (index, &(min, max, bits)) in configs.iter().enumerate() {
        let config = KeyedConfig::new(min, max, bits).unwrap();
        for round in 0..3u64 {
            let seed = accepted_seed(&config, 1000 * index as u64 + 10 * round);
            let key = test_key(&config, seed);
            let len = rng.below(20_000);
            let data = match round {
                0 => random_bytes(rng.next(), len),
                1 => vec![0u8; len],
                _ => (0..len).map(|i| (i % 7) as u8).collect(),
            };
            let expected = model_ends(&data, &config, seed);
            assert_eq!(
                one_shot(&data, &key),
                expected,
                "one-shot {min} {max} {bits} {round}"
            );
            let splits: Vec<usize> = {
                let mut s: Vec<usize> = (0..rng.below(6)).map(|_| rng.below(len + 1)).collect();
                s.sort_unstable();
                s
            };
            assert_eq!(streamed(&data, &key, &splits), expected, "streamed");
            assert_eq!(
                read_adapter(&data, &key, 1 + rng.below(3000)),
                expected,
                "read"
            );
        }
    }
}

#[test]
fn the_model_cuts_on_small_inputs_too() {
    // Inputs at, just above and just below min and max.
    let config = KeyedConfig::new(64, 1024, 8).unwrap();
    let seed = accepted_seed(&config, 77);
    let key = test_key(&config, seed);
    for len in [0, 1, 63, 64, 65, 66, 127, 128, 1023, 1024, 1025, 2048, 2049] {
        let data = random_bytes(len as u64, len);
        assert_eq!(
            one_shot(&data, &key),
            model_ends(&data, &config, seed),
            "len {len}"
        );
    }
}
