//! The chunkers measured by `main.rs`, as functions that return the chunk
//! count, so the tests can check them too.

use aes::Aes128;
use aes::cipher::{BlockEncrypt, KeyInit};
use reliakit_chunk::{
    ChunkConfig, ChunkKey, ChunkPrf, GearTable, KeyedConfig, chunks, keyed_chunks,
};

/// AES-128, one block per call: the trait's default `eval_blocks`.
pub struct AesSingle(pub Aes128);

impl ChunkPrf for AesSingle {
    fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
        let mut block = aes::Block::from(*block);
        self.0.encrypt_block(&mut block);
        block.into()
    }
}

/// AES-128 with `eval_blocks` handing up to 16 blocks to the cipher at once.
pub struct AesBatch(pub Aes128);

impl ChunkPrf for AesBatch {
    fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
        let mut block = aes::Block::from(*block);
        self.0.encrypt_block(&mut block);
        block.into()
    }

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

/// Not a cipher: sets the lowest output bit so no position is a cut. Used only
/// to time the hash without the cipher.
pub struct NoCipher;

impl ChunkPrf for NoCipher {
    fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
        let mut out = *block;
        out[15] |= 1;
        out
    }
}

/// Fixed benchmark key material. Not a real key.
pub const AES_KEY: [u8; 16] = *b"bench aes key 01";
/// Fixed benchmark polynomial key. Not a real key.
pub const POLY_KEY: [u8; 16] = *b"bench poly key 1";
/// The seed for the seeded gear tables.
pub const SEED: u64 = 0x0123_4567_89AB_CDEF;

/// One size class: FastCDC sizes and keyed sizes with a similar mean.
#[derive(Clone, Copy)]
pub struct Sizes {
    pub name: &'static str,
    pub min: u32,
    pub avg: u32,
    pub max: u32,
    /// Keyed mode: mean about `min + 2^bits`.
    pub bits: u32,
}

pub const SIZES: [Sizes; 2] = [
    Sizes {
        name: "avg 16 KiB",
        min: 4096,
        avg: 16384,
        max: 65536,
        bits: 14,
    },
    Sizes {
        name: "avg 1 MiB",
        min: 262_144,
        avg: 1_048_576,
        max: 4_194_304,
        bits: 20,
    },
];

/// reliakit-chunk FastCDC mode, default or seeded table. Returns the chunk count.
pub fn reliakit_fastcdc(data: &[u8], sizes: Sizes, table: &GearTable) -> usize {
    let config = ChunkConfig::new(sizes.min, sizes.avg, sizes.max).unwrap();
    chunks(data, &config, table).count()
}

/// The fastcdc crate, v2020, Level1, optional seed. Returns the chunk count.
pub fn fastcdc_crate(data: &[u8], sizes: Sizes, seed: u64) -> usize {
    use fastcdc::v2020::{FastCDC, Normalization};
    let (min, avg, max) = (sizes.min as usize, sizes.avg as usize, sizes.max as usize);
    FastCDC::with_level_and_seed(data, min, avg, max, Normalization::Level1, seed).count()
}

/// The keyed config for a size class.
pub fn keyed_config(sizes: Sizes) -> KeyedConfig {
    KeyedConfig::new(sizes.min, sizes.max, sizes.bits).unwrap()
}

/// reliakit-chunk keyed mode with the given cipher. Returns the chunk count.
pub fn keyed<P: ChunkPrf>(data: &[u8], key: &ChunkKey<P>) -> usize {
    keyed_chunks(data, key).count()
}

/// Keys for a size class.
pub fn keys(sizes: Sizes) -> (ChunkKey<AesSingle>, ChunkKey<AesBatch>, ChunkKey<NoCipher>) {
    let config = keyed_config(sizes);
    let single = ChunkKey::new(&config, POLY_KEY, AesSingle(Aes128::new(&AES_KEY.into()))).unwrap();
    let batch = ChunkKey::new(&config, POLY_KEY, AesBatch(Aes128::new(&AES_KEY.into()))).unwrap();
    let hash_only = ChunkKey::new(&config, POLY_KEY, NoCipher).unwrap();
    (single, batch, hash_only)
}

/// `len` bytes of SplitMix64 output, little-endian.
pub fn random_data(len: usize) -> Vec<u8> {
    let mut state = 0xB3E7_C4A1u64;
    let mut out = Vec::with_capacity(len + 8);
    while out.len() < len {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        out.extend_from_slice(&(z ^ (z >> 31)).to_le_bytes());
    }
    out.truncate(len);
    out
}
