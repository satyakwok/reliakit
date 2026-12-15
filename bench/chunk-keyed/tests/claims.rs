//! Checks that the benchmark measures what its README says.

use aes::Aes128;
use aes::cipher::KeyInit;
use chunk_keyed_bench::{
    AesBatch, AesSingle, SEED, SIZES, fastcdc_crate, keyed, keys, random_data, reliakit_fastcdc,
};
use reliakit_chunk::{ChunkPrf, GearTable, keyed_chunks};

const VECTORS: &str =
    include_str!("../../../crates/reliakit-chunk/tests/keyed/reference_vectors.txt");

fn hex<const N: usize>(text: &str) -> [u8; N] {
    let mut out = [0u8; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap();
    }
    out
}

/// Both AES wrappers give the reference code's AES outputs.
#[test]
fn aes_matches_the_reference_vectors() {
    let mut cipher = None;
    let mut checked = 0;
    for line in VECTORS
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let fields: Vec<&str> = line.split(' ').collect();
        match fields[0] {
            "key" => cipher = Some(hex::<16>(fields[3].strip_prefix("aes=").unwrap())),
            "input" => {}
            _ => {
                let key = cipher.unwrap();
                let state = u64::from_str_radix(fields[1], 16).unwrap();
                let mut block = [0u8; 16];
                block[..8].copy_from_slice(&state.to_le_bytes());
                let output: [u8; 16] = hex(fields[2]);
                assert_eq!(AesSingle(Aes128::new(&key.into())).eval(&block), output);
                let mut blocks = [block; 5];
                AesBatch(Aes128::new(&key.into())).eval_blocks(&mut blocks);
                assert_eq!(blocks, [output; 5]);
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 1488);
}

/// The single and batched keyed runs cut at the same places.
#[test]
fn batching_does_not_change_cuts() {
    let data = random_data(8 << 20);
    for sizes in SIZES {
        let (single, batch, _) = keys(sizes);
        let a: Vec<_> = keyed_chunks(&data, &single).collect();
        let b: Vec<_> = keyed_chunks(&data, &batch).collect();
        assert_eq!(a, b);
        assert_eq!(keyed(&data, &single), a.len());
    }
}

/// reliakit-chunk's FastCDC mode and the fastcdc crate agree, with and without
/// a seed, so the two are timed on the same work.
#[test]
fn fastcdc_modes_agree_on_counts() {
    let data = random_data(8 << 20);
    for sizes in SIZES {
        assert_eq!(
            reliakit_fastcdc(&data, sizes, &GearTable::DEFAULT),
            fastcdc_crate(&data, sizes, 0)
        );
        assert_eq!(
            reliakit_fastcdc(&data, sizes, &GearTable::with_seed(SEED)),
            fastcdc_crate(&data, sizes, SEED)
        );
    }
}
