//! Keyed chunking with AES-128 from the `aes` crate and keys from HKDF-SHA256.

use aes::Aes128;
use aes::cipher::{BlockEncrypt, KeyInit};
use hkdf::Hkdf;
use reliakit_chunk::{ChunkKey, ChunkPrf, KeyedConfig, keyed_chunks};
use sha2::Sha256;

/// AES-128 encryption of one block, the pseudorandom function of the chunker.
pub struct Aes128Prf(pub Aes128);

impl ChunkPrf for Aes128Prf {
    fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
        let mut block = aes::Block::from(*block);
        self.0.encrypt_block(&mut block);
        block.into()
    }

    // The chunker passes up to 16 blocks; AES hardware encrypts them in parallel.
    fn eval_blocks(&self, blocks: &mut [[u8; 16]]) {
        let mut batch = [aes::Block::default(); 16];
        for part in blocks.chunks_mut(16) {
            let batch = &mut batch[..part.len()];
            for (to, from) in batch.iter_mut().zip(part.iter()) {
                *to = aes::Block::from(*from);
            }
            self.0.encrypt_blocks(batch);
            for (to, from) in part.iter_mut().zip(batch.iter()) {
                *to = (*from).into();
            }
        }
    }
}

/// Derives a chunk key from a secret of at least 32 random bytes: an AES-128
/// key and a polynomial key, from HKDF-SHA256 under two labels.
pub fn chunk_key(secret: &[u8], config: &KeyedConfig) -> ChunkKey<Aes128Prf> {
    let hkdf = Hkdf::<Sha256>::new(None, secret);
    let mut counter = 0u32;
    loop {
        let mut aes_key = [0u8; 16];
        let mut poly_key = [0u8; 16];
        let count = counter.to_be_bytes();
        hkdf.expand_multi_info(&[b"reliakit-chunk aes", &count], &mut aes_key)
            .expect("16 bytes is a valid HKDF-SHA256 output length");
        hkdf.expand_multi_info(&[b"reliakit-chunk poly", &count], &mut poly_key)
            .expect("16 bytes is a valid HKDF-SHA256 output length");
        let prf = Aes128Prf(Aes128::new(&aes_key.into()));
        if let Ok(key) = ChunkKey::new(config, poly_key, prf) {
            return key;
        }
        // About one key in 2^bits is rejected: derive the next one.
        counter += 1;
    }
}

pub fn main() {
    // Use your own secret from a key store. One key per bounded data set:
    // see "How much data per key" in the README.
    let secret = [0x42u8; 32];
    let config = KeyedConfig::new(16 * 1024, 256 * 1024, 14).expect("valid sizes");
    let key = chunk_key(&secret, &config);

    let data: Vec<u8> = (0..1_000_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 11) as u8)
        .collect();
    let mut count = 0;
    for chunk in keyed_chunks(&data, &key) {
        assert!(chunk.len() <= 256 * 1024);
        count += 1;
    }
    println!("{} bytes in {count} chunks", data.len());
}
