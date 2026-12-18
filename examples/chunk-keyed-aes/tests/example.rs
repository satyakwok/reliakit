//! Checks the example against the README, the reference vectors and itself.

#[path = "../src/main.rs"]
mod example;

use std::cell::RefCell;

use aes::Aes128;
use aes::cipher::KeyInit;
use example::{Aes128Prf, chunk_key};
use hkdf::Hkdf;
use reliakit_chunk::{ChunkKey, ChunkKeyError, ChunkPrf, KeyedConfig, keyed_chunks};
use sha2::Sha256;

const README: &str = include_str!("../../../crates/reliakit-chunk/README.md");
const MAIN: &str = include_str!("../src/main.rs");
const VECTORS: &str =
    include_str!("../../../crates/reliakit-chunk/tests/keyed/reference_vectors.txt");

#[test]
fn the_readme_shows_this_file_exactly() {
    let marker = "<!-- examples/chunk-keyed-aes/src/main.rs -->\n```rs\n";
    let start = README.find(marker).expect("README marker") + marker.len();
    let end = start
        + README[start..]
            .find("\n```\n")
            .expect("end of the README block")
        + 1;
    assert_eq!(
        &README[start..end],
        MAIN,
        "README snippet differs from src/main.rs"
    );
}

#[test]
fn the_example_runs() {
    example::main();
}

fn hex<const N: usize>(text: &str) -> [u8; N] {
    let mut out = [0u8; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap();
    }
    out
}

/// SplitMix64 from 0x5EED0002, low byte of each output.
fn random_input(len: usize) -> Vec<u8> {
    let mut state = 0x5EED_0002u64;
    (0..len)
        .map(|_| {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            (z ^ (z >> 31)) as u8
        })
        .collect()
}

fn block(state: u64) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&state.to_le_bytes());
    b
}

/// AES through the example's implementation, recording every block asked.
struct Recording<'a>(&'a Aes128Prf, RefCell<Vec<[u8; 16]>>);

impl ChunkPrf for Recording<'_> {
    fn eval(&self, b: &[u8; 16]) -> [u8; 16] {
        self.1.borrow_mut().push(*b);
        self.0.eval(b)
    }

    fn eval_blocks(&self, blocks: &mut [[u8; 16]]) {
        self.1.borrow_mut().extend_from_slice(blocks);
        self.0.eval_blocks(blocks);
    }
}

/// Real HKDF-SHA256 and AES-128 against the reference code's recorded keys,
/// outputs, and per-byte states, through the chunker.
#[test]
fn real_aes_matches_the_reference_vectors() {
    let mut keys: Vec<(Aes128Prf, [u8; 16])> = Vec::new();
    let mut current: Option<(usize, Vec<u8>)> = None;
    let mut positions: Vec<(u64, [u8; 16])> = Vec::new();
    let mut checked = 0;
    let mut finish = |key: &(Aes128Prf, [u8; 16]), data: &[u8], positions: &[(u64, [u8; 16])]| {
        // Recorded outputs are the AES of the recorded state, both paths.
        for &(state, output) in positions {
            assert_eq!(key.0.eval(&block(state)), output);
            let mut batch = [block(state); 3];
            key.0.eval_blocks(&mut batch);
            assert_eq!(batch, [output; 3]);
        }
        // Through the chunker: min bytes unhashed, then the vector input.
        for bits in [20, 8] {
            let config = KeyedConfig::new(64, 16_777_216, bits).unwrap();
            let recording = Recording(&key.0, RefCell::new(Vec::new()));
            let chunk_key = ChunkKey::new(&config, key.1, &recording).unwrap();
            recording.1.borrow_mut().clear();
            let mut input = vec![0xEE; 64];
            input.extend_from_slice(data);
            let mask = (1u128 << bits) - 1;
            let expected = positions
                .iter()
                .position(|&(_, out)| u128::from_be_bytes(out) & mask == 0)
                .map_or(input.len(), |at| 64 + at + 1);
            assert_eq!(
                keyed_chunks(&input, &chunk_key).next().unwrap().len(),
                expected
            );
            let asked = recording.1.borrow();
            for (at, &(state, _)) in positions.iter().take(expected - 64).enumerate() {
                assert_eq!(asked[at], block(state));
            }
        }
        checked += positions.len();
    };
    for line in VECTORS
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let fields: Vec<&str> = line.split(' ').collect();
        match fields[0] {
            "key" => {
                let master: [u8; 32] = hex(fields[2].strip_prefix("master=").unwrap());
                let aes_key: [u8; 16] = hex(fields[3].strip_prefix("aes=").unwrap());
                let poly: [u8; 8] = hex(fields[4].strip_prefix("poly=").unwrap());
                // The reference's derivation: HKDF-SHA256, no salt.
                let hkdf = Hkdf::<Sha256>::new(None, &master);
                let mut derived_aes = [0u8; 16];
                let mut derived_poly = [0u8; 8];
                hkdf.expand(b"chunker-aes-key", &mut derived_aes).unwrap();
                hkdf.expand(b"chunker-poly-key", &mut derived_poly).unwrap();
                assert_eq!((derived_aes, derived_poly), (aes_key, poly));
                let mut poly16 = [0u8; 16];
                poly16[8..].copy_from_slice(&poly);
                keys.push((Aes128Prf(Aes128::new(&aes_key.into())), poly16));
            }
            "input" => {
                if let Some((key, data)) = current.take() {
                    finish(&keys[key], &data, &positions);
                }
                positions.clear();
                let len: usize = fields[3].parse().unwrap();
                let data = match fields[2] {
                    "random" => random_input(len),
                    "zeros" => vec![0; len],
                    "ones" => vec![0xFF; len],
                    _ => (0..len).map(|i| i as u8).collect(),
                };
                current = Some((fields[1].parse().unwrap(), data));
            }
            _ => positions.push((u64::from_str_radix(fields[1], 16).unwrap(), hex(fields[2]))),
        }
    }
    let (key, data) = current.take().unwrap();
    finish(&keys[key], &data, &positions);
    assert_eq!(checked, 1488);
}

/// The first AES key `n` (4 bytes big-endian, then 12 zero bytes) whose
/// output on the empty window ends in 8 zero bits.
#[test]
fn a_real_aes_key_that_cuts_on_the_empty_window_is_rejected() {
    let config = KeyedConfig::new(64, 1024, 8).unwrap();
    let found = (0u32..)
        .find(|n| {
            let mut key = [0u8; 16];
            key[..4].copy_from_slice(&n.to_be_bytes());
            let prf = Aes128Prf(Aes128::new(&key.into()));
            u128::from_be_bytes(prf.eval(&[0; 16])) & 0xFF == 0
        })
        .unwrap();
    let mut key = [0u8; 16];
    key[..4].copy_from_slice(&found.to_be_bytes());
    // Found once and pinned: AES-128 key 00000112 followed by 12 zero bytes.
    assert_eq!(found, 0x112);
    let result = ChunkKey::new(&config, [1; 16], Aes128Prf(Aes128::new(&key.into())));
    assert_eq!(result.unwrap_err(), ChunkKeyError::EmptyWindowCuts);
    // At 9 bits the same key is accepted unless its output has a 9th zero bit.
    let nine = KeyedConfig::new(64, 1024, 9).unwrap();
    let low9 = u128::from_be_bytes(Aes128Prf(Aes128::new(&key.into())).eval(&[0; 16])) & 0x1FF == 0;
    assert_eq!(
        ChunkKey::new(&nine, [1; 16], Aes128Prf(Aes128::new(&key.into()))).is_err(),
        low9
    );
}

/// `chunk_key` derives the next key when the first is rejected.
#[test]
fn chunk_key_retries_after_a_rejected_key() {
    let config = KeyedConfig::new(64, 1024, 8).unwrap();
    let rejected_first = (0u32..)
        .map(|n| {
            let mut secret = [0u8; 32];
            secret[..4].copy_from_slice(&n.to_be_bytes());
            secret
        })
        .find(|secret| {
            let hkdf = Hkdf::<Sha256>::new(None, secret);
            let mut aes_key = [0u8; 16];
            let mut poly_key = [0u8; 16];
            let count = 0u32.to_be_bytes();
            hkdf.expand_multi_info(&[b"reliakit-chunk aes", &count], &mut aes_key)
                .unwrap();
            hkdf.expand_multi_info(&[b"reliakit-chunk poly", &count], &mut poly_key)
                .unwrap();
            ChunkKey::new(&config, poly_key, Aes128Prf(Aes128::new(&aes_key.into()))).is_err()
        })
        .unwrap();
    let key = chunk_key(&rejected_first, &config);
    let data: Vec<u8> = (0..100_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 7) as u8)
        .collect();
    let lens: Vec<usize> = keyed_chunks(&data, &key).map(|c| c.len()).collect();
    // A rejected key would make every chunk exactly 64 bytes.
    assert!(lens.iter().any(|&len| len != 64));
}
