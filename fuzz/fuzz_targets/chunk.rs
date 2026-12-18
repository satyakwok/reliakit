//! `reliakit_chunk`, both modes: the chunks join back into the exact input,
//! every chunk but the last is within `min..=max`, and the same input and key
//! always give the same chunks.

#![no_main]

use libfuzzer_sys::arbitrary::{Result, Unstructured};
use libfuzzer_sys::fuzz_target;
use reliakit_chunk::{
    BITS_MAX, BITS_MIN, Chunk, ChunkConfig, ChunkKey, ChunkPrf, GearTable, KeyedConfig, chunks,
    keyed_chunks,
};

fuzz_target!(|data: &[u8]| {
    let mut u = Unstructured::new(data);
    let Ok(setup) = Setup::new(&mut u) else {
        return;
    };
    let input = u.take_rest();

    if let Some(config) = setup.config {
        let table = GearTable::with_seed(setup.seed);
        let first: Vec<Chunk> = chunks(input, &config, &table).collect();
        check(input, &first, config.min(), config.max());
        let again: Vec<Chunk> = chunks(input, &config, GearTable::with_seed(setup.seed)).collect();
        assert_eq!(first, again);
    }

    if let Some(config) = setup.keyed {
        let Ok(key) = ChunkKey::new(&config, setup.poly_key, Mix(setup.prf_key)) else {
            return;
        };
        let first: Vec<Chunk> = keyed_chunks(input, &key).collect();
        check(input, &first, config.min(), config.max());
        let key = ChunkKey::new(&config, setup.poly_key, Mix(setup.prf_key)).expect("same key");
        let again: Vec<Chunk> = keyed_chunks(input, &key).collect();
        assert_eq!(first, again);
    }
});

struct Setup {
    config: Option<ChunkConfig>,
    seed: u64,
    keyed: Option<KeyedConfig>,
    poly_key: [u8; 16],
    prf_key: [u8; 16],
}

impl Setup {
    fn new(u: &mut Unstructured<'_>) -> Result<Self> {
        // Small sizes, so that a short input already has several chunks.
        let min = u.int_in_range(32..=1024u32)? * 2;
        let avg = u.int_in_range(128..=2048u32)? * 2;
        let max = u.int_in_range(512..=4096u32)? * 2;
        let keyed_min = u.int_in_range(64..=2048u32)?;
        let keyed_max = u.int_in_range(1024..=8192u32)?;
        let bits = u.int_in_range(BITS_MIN..=BITS_MAX)?;
        Ok(Self {
            config: ChunkConfig::new(min, avg, max).ok(),
            seed: u.arbitrary()?,
            keyed: KeyedConfig::new(keyed_min, keyed_max, bits).ok(),
            poly_key: u.arbitrary()?,
            prf_key: u.arbitrary()?,
        })
    }
}

fn check(input: &[u8], chunks: &[Chunk], min: u32, max: u32) {
    let mut offset = 0u64;
    for (i, chunk) in chunks.iter().enumerate() {
        assert_eq!(
            chunk.offset(),
            offset,
            "chunk {i} starts where the last ended"
        );
        let len = u64::try_from(chunk.len()).expect("length fits u64");
        assert!(len > 0, "chunk {i} is empty");
        assert!(len <= u64::from(max), "chunk {i} is longer than max");
        if i + 1 < chunks.len() {
            assert!(len >= u64::from(min), "chunk {i} is shorter than min");
        }
        offset += len;
    }
    assert_eq!(offset, input.len() as u64, "chunks cover the whole input");
    let joined: Vec<u8> = chunks
        .iter()
        .flat_map(|c| {
            let start = usize::try_from(c.offset()).expect("offset fits usize");
            input[start..start + c.len()].iter().copied()
        })
        .collect();
    assert_eq!(joined, input);
}

/// A keyed stand-in for AES-128: deterministic and well mixed, enough to
/// exercise the chunker. Not a cipher.
struct Mix([u8; 16]);

impl ChunkPrf for Mix {
    fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
        let key = u128::from_le_bytes(self.0);
        let mut x = u128::from_le_bytes(*block) ^ key;
        for _ in 0..3 {
            x = x.wrapping_mul(0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C835 | 1);
            x ^= x >> 67;
            x ^= key.rotate_left(29);
        }
        x.to_le_bytes()
    }
}
