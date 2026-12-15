// Generates reliakit-chunk keyed-mode vectors from the reference code of
// "Breaking and Fixing Content-Defined Chunking" (secure-kcdc f3d9c50,
// prf-chunker/src/chunker.rs, patched with accessors only: reference.patch).
// Drives PHTEChunker::update/eval byte by byte. Never uses chunkify.
#![allow(dead_code)]
mod chunker;
use chunker::{FSWChunker, PHTEChunker};

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }

fn main() {
    assert!(cfg!(target_endian = "little"), "the reference ftob is native-endian");
    let mut seed = 0x5EED_0001u64;
    let mut random_master = [0u8; 32];
    for b in random_master.iter_mut() { *b = splitmix(&mut seed) as u8; }
    let mut counting = [0u8; 32];
    for (i, b) in counting.iter_mut().enumerate() { *b = i as u8 + 1; }
    let masters = [[0u8; 32], counting, random_master];

    let mut s = 0x5EED_0002u64;
    let random: Vec<u8> = (0..100).map(|_| splitmix(&mut s) as u8).collect();
    let inputs: [(&str, Vec<u8>); 4] = [
        ("random", random),
        ("zeros", vec![0u8; 70]),
        ("ones", vec![0xFFu8; 70]),
        ("ramp", (0..=255u8).collect()),
    ];
    for (ki, master) in masters.iter().enumerate() {
        let (aes_key, poly) = PHTEChunker::derived_keys(master);
        println!("key {ki} master={} aes={} poly={}", hex(master), hex(&aes_key), hex(&poly));
        for (name, data) in &inputs {
            println!("input {ki} {name} {}", data.len());
            let mut c = PHTEChunker::new(master);
            for (pos, &byte) in data.iter().enumerate() {
                c.update(byte);
                let (block, out) = c.block_and_output();
                assert_eq!(&block[..8], &c.state_u64().to_le_bytes());
                assert_eq!(&block[8..], &[0u8; 8]);
                println!("{pos} {:016x} {} {}", c.state_u64(), hex(&out), c.eval() as u8);
            }
        }
    }
}
