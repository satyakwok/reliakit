//! Replays the reference vectors through the public API.
//!
//! `reference_vectors.txt` records, for every byte of four inputs under three
//! keys, the reference code's polynomial state `u`, the AES-128 output for
//! `ftob(u)`, and its cut decision at 20 bits. This crate has no AES, so the
//! cipher here is a lookup table of those recorded outputs. That checks:
//!
//! - the poly key derivation input (8 bytes, big-endian, as 16 with zeros on
//!   the left) and the rolling hash, through the blocks the chunker asks for;
//! - the block layout `ftob(u)`, which must be exactly the reference's;
//! - the decision rule on the recorded output, through where chunks end.
//!
//! The same file is checked with real AES-128 and HKDF in
//! `examples/chunk-keyed-aes`.

use std::cell::RefCell;
use std::collections::HashMap;

use reliakit_chunk::{ChunkKey, ChunkPrf, KeyedConfig, keyed_chunks};

struct Position {
    state: u64,
    output: [u8; 16],
    cut20: bool,
}

struct Case {
    key: usize,
    name: String,
    data: Vec<u8>,
    positions: Vec<Position>,
}

struct Vectors {
    poly: Vec<[u8; 8]>,
    cases: Vec<Case>,
}

fn hex<const N: usize>(text: &str) -> [u8; N] {
    assert_eq!(text.len(), 2 * N, "{text}");
    let mut out = [0u8; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap();
    }
    out
}

fn input(name: &str, len: usize) -> Vec<u8> {
    match name {
        "random" => {
            // SplitMix64 from 0x5EED0002, low byte of each output.
            let mut state = 0x5EED_0002u64;
            (0..len)
                .map(|_| {
                    state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
                    super::support::mix(state) as u8
                })
                .collect()
        }
        "zeros" => vec![0; len],
        "ones" => vec![0xFF; len],
        "ramp" => (0..len).map(|i| i as u8).collect(),
        other => panic!("unknown input {other}"),
    }
}

fn load() -> Vectors {
    let text = include_str!("reference_vectors.txt");
    let mut vectors = Vectors {
        poly: Vec::new(),
        cases: Vec::new(),
    };
    for line in text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let fields: Vec<&str> = line.split(' ').collect();
        match fields[0] {
            "key" => {
                assert_eq!(fields[1].parse::<usize>().unwrap(), vectors.poly.len());
                vectors
                    .poly
                    .push(hex(fields[4].strip_prefix("poly=").unwrap()));
            }
            "input" => {
                let len = fields[3].parse().unwrap();
                vectors.cases.push(Case {
                    key: fields[1].parse().unwrap(),
                    name: fields[2].to_string(),
                    data: input(fields[2], len),
                    positions: Vec::new(),
                });
            }
            _ => {
                let case = vectors.cases.last_mut().unwrap();
                assert_eq!(fields[0].parse::<usize>().unwrap(), case.positions.len());
                case.positions.push(Position {
                    state: u64::from_str_radix(fields[1], 16).unwrap(),
                    output: hex(fields[2]),
                    cut20: fields[3] == "1",
                });
            }
        }
    }
    vectors
}

/// The reference's AES, as a table from block to output. It records every
/// block it is asked for.
struct Recorded {
    table: HashMap<[u8; 16], [u8; 16]>,
    asked: RefCell<Vec<[u8; 16]>>,
}

impl ChunkPrf for Recorded {
    fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
        self.asked.borrow_mut().push(*block);
        // The empty window, u = 0, is not in the vectors. Any non-cut answer
        // stands in for it; it is checked in `ChunkKey::new` only.
        *self.table.get(block).unwrap_or(&[0xFF; 16])
    }
}

fn block(u: u64) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&u.to_le_bytes());
    b
}

fn key_bytes(poly: [u8; 8]) -> [u8; 16] {
    let mut bytes = [0u8; 16];
    bytes[8..].copy_from_slice(&poly);
    bytes
}

#[test]
fn the_file_has_every_case() {
    let vectors = load();
    assert_eq!(vectors.poly.len(), 3);
    assert_eq!(vectors.cases.len(), 12);
    for case in &vectors.cases {
        assert_eq!(case.positions.len(), case.data.len(), "{}", case.name);
        for p in &case.positions {
            // The recorded decision is the 20-bit rule on the recorded output.
            assert_eq!(p.cut20, u128::from_be_bytes(p.output) & 0xF_FFFF == 0);
        }
    }
}

#[test]
fn the_rolling_hash_and_block_layout_match_the_reference() {
    let vectors = load();
    // A long enough max that no chunk ends at max, and 20 bits as recorded.
    let min = 64usize;
    let config = KeyedConfig::new(min as u32, 16_777_216, 20).unwrap();
    for case in &vectors.cases {
        let table = case
            .positions
            .iter()
            .map(|p| (block(p.state), p.output))
            .collect();
        let prf = Recorded {
            table,
            asked: RefCell::new(Vec::new()),
        };
        let key = ChunkKey::new(&config, key_bytes(vectors.poly[case.key]), &prf).unwrap();
        prf.asked.borrow_mut().clear();

        // `min` bytes are taken unhashed, so the hashed part of the chunk is
        // exactly the vector input.
        let mut data = vec![0xEE; min];
        data.extend_from_slice(&case.data);
        let expected_end = case
            .positions
            .iter()
            .position(|p| p.cut20)
            .map_or(data.len(), |at| min + at + 1);
        let first = keyed_chunks(&data, &key).next().unwrap();
        assert_eq!(first.len(), expected_end, "key {} {}", case.key, case.name);

        let asked = prf.asked.borrow();
        let hashed = expected_end - min;
        assert!(asked.len() >= hashed, "every hashed position is evaluated");
        for (at, p) in case.positions.iter().take(hashed).enumerate() {
            assert_eq!(
                asked[at],
                block(p.state),
                "key {} {} position {at}",
                case.key,
                case.name
            );
        }
    }
}

#[test]
fn the_decision_rule_matches_on_the_recorded_outputs() {
    // At 8 bits the recorded outputs cut often. Each chunk ends where the
    // first recorded output of its hashed part has 8 low zero bits.
    let vectors = load();
    let min = 64usize;
    let config = KeyedConfig::new(min as u32, 16_777_216, 8).unwrap();
    let mut cuts_seen = 0;
    for case in &vectors.cases {
        let table = case
            .positions
            .iter()
            .map(|p| (block(p.state), p.output))
            .collect();
        let prf = Recorded {
            table,
            asked: RefCell::new(Vec::new()),
        };
        let key = ChunkKey::new(&config, key_bytes(vectors.poly[case.key]), &prf).unwrap();
        let mut data = vec![0xEE; min];
        data.extend_from_slice(&case.data);
        let expected = case
            .positions
            .iter()
            .position(|p| u128::from_be_bytes(p.output) & 0xFF == 0)
            .map_or(data.len(), |at| min + at + 1);
        cuts_seen += usize::from(expected < data.len());
        assert_eq!(keyed_chunks(&data, &key).next().unwrap().len(), expected);
    }
    // The vectors are only useful here if some of them cut.
    assert!(cuts_seen > 0);
}
