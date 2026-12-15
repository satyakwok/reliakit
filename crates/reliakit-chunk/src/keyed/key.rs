//! The caller's block cipher and the validated key.

use core::fmt;

use super::config::KeyedConfig;
use super::field;
use super::window::{self, WINDOW};

/// A block cipher used as a pseudorandom function on one 16-byte block.
///
/// The keyed mode calls it once for (almost) every byte after the minimum
/// chunk size. Implement it with AES-128 encryption from an audited crate;
/// this crate contains no cipher. The [README] shows an implementation with
/// the `aes` crate, which CI builds and runs.
///
/// [README]: https://github.com/satyakwok/reliakit/tree/main/crates/reliakit-chunk#keyed-mode
///
/// ```
/// use reliakit_chunk::ChunkPrf;
///
/// // Only to show the shape. A real implementation encrypts the block.
/// struct NotACipher;
///
/// impl ChunkPrf for NotACipher {
///     fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
///         let mut out = *block;
///         out.reverse();
///         out
///     }
/// }
///
/// assert_eq!(NotACipher.eval(&[1; 16]), [1; 16]);
/// ```
pub trait ChunkPrf {
    /// Encrypts one block.
    fn eval(&self, block: &[u8; 16]) -> [u8; 16];

    /// Encrypts every block in place. The default calls [`eval`](Self::eval)
    /// on each; override it when the cipher handles several independent blocks
    /// faster together. The chunker passes 1 to 16 blocks at a time.
    ///
    /// ```
    /// use reliakit_chunk::ChunkPrf;
    ///
    /// struct Flip;
    /// impl ChunkPrf for Flip {
    ///     fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
    ///         block.map(|b| !b)
    ///     }
    /// }
    ///
    /// let mut blocks = [[0u8; 16], [1; 16]];
    /// Flip.eval_blocks(&mut blocks);
    /// assert_eq!(blocks, [[0xFF; 16], [0xFE; 16]]);
    /// ```
    fn eval_blocks(&self, blocks: &mut [[u8; 16]]) {
        for block in blocks {
            *block = self.eval(block);
        }
    }
}

impl<C: ChunkPrf + ?Sized> ChunkPrf for &C {
    fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
        (**self).eval(block)
    }

    fn eval_blocks(&self, blocks: &mut [[u8; 16]]) {
        (**self).eval_blocks(blocks);
    }
}

#[cfg(feature = "std")]
impl<C: ChunkPrf + ?Sized> ChunkPrf for std::boxed::Box<C> {
    fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
        (**self).eval(block)
    }

    fn eval_blocks(&self, blocks: &mut [[u8; 16]]) {
        (**self).eval_blocks(blocks);
    }
}

#[cfg(feature = "std")]
impl<C: ChunkPrf + ?Sized> ChunkPrf for std::sync::Arc<C> {
    fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
        (**self).eval(block)
    }

    fn eval_blocks(&self, blocks: &mut [[u8; 16]]) {
        (**self).eval_blocks(blocks);
    }
}

#[cfg(feature = "std")]
impl<C: ChunkPrf + ?Sized> ChunkPrf for std::rc::Rc<C> {
    fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
        (**self).eval(block)
    }

    fn eval_blocks(&self, blocks: &mut [[u8; 16]]) {
        (**self).eval_blocks(blocks);
    }
}

/// Why a [`ChunkKey`] was rejected. Derive another key and try again.
///
/// ```
/// use reliakit_chunk::{ChunkKey, ChunkKeyError, ChunkPrf, KeyedConfig};
///
/// struct Cipher;
/// impl ChunkPrf for Cipher {
///     fn eval(&self, block: &[u8; 16]) -> [u8; 16] { block.map(|b| b ^ 0xA5) }
/// }
///
/// let config = KeyedConfig::new(1024, 16384, 12)?;
/// let err = ChunkKey::new(&config, [0; 16], Cipher).unwrap_err();
/// assert_eq!(err, ChunkKeyError::ZeroPolyKey);
/// # Ok::<(), reliakit_chunk::KeyedConfigError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChunkKeyError {
    /// The polynomial key is 0 modulo `p`, which would make the hash depend on
    /// the last byte only. All-zero key bytes give this.
    ZeroPolyKey,
    /// The cipher cuts on the empty window for this configuration. With such a
    /// key every chunk would be exactly `min` bytes long, whatever the data,
    /// because each chunk's first decision is made on the empty window. This
    /// happens for about one key in `2^bits`.
    EmptyWindowCuts,
}

impl fmt::Display for ChunkKeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ChunkKeyError::ZeroPolyKey => "polynomial key is zero modulo p; derive another key",
            ChunkKeyError::EmptyWindowCuts => {
                "key cuts on the empty window, so every chunk would be the minimum size; derive another key"
            }
        })
    }
}

impl core::error::Error for ChunkKeyError {}

/// A polynomial key and a block cipher, checked for one [`KeyedConfig`].
///
/// This is the key of Chk-PHTE (Truong, Merz, Scarlata, Günther, Paterson,
/// "Breaking and Fixing Content-Defined Chunking", IACR ePrint 2025/558,
/// section 4.2): `K_poly` for the polynomial hash and the cipher key inside
/// `prf`. Both must be secret, uniformly random and independent; derive them
/// from one secret with a KDF such as HKDF-SHA256, under two different labels.
///
/// The cipher is held as `P`. Pass `&cipher` to borrow it, `cipher` to own it,
/// or an `Arc` to share it.
///
/// `Debug` shows the configuration only. There is no `Display`, no
/// `PartialEq`, and the crate does not promise to erase key material from
/// memory when it is dropped.
///
/// ```
/// use reliakit_chunk::{ChunkKey, ChunkPrf, KeyedConfig};
///
/// # struct Aes128Prf;
/// # impl ChunkPrf for Aes128Prf {
/// #     fn eval(&self, block: &[u8; 16]) -> [u8; 16] { block.map(|b| b.rotate_left(3) ^ 0x5C) }
/// # }
/// let config = KeyedConfig::new(4096, 65536, 14)?;
/// let poly_key = [7u8; 16]; // from your KDF
/// let key = ChunkKey::new(&config, poly_key, Aes128Prf)?;
/// assert_eq!(key.config(), &config);
/// assert!(!format!("{key:?}").contains('7'));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct ChunkKey<P> {
    k: u64,
    k_w: u64,
    config: KeyedConfig,
    prf: P,
}

impl<P: ChunkPrf> ChunkKey<P> {
    /// Checks the key for `config`.
    ///
    /// `poly_key` is read as a big-endian 128-bit integer and reduced modulo
    /// `p = 2^64 - 2^32 + 1`. Use 16 uniformly random bytes: the result is
    /// then within `2^-64` of uniform.
    ///
    /// # Errors
    ///
    /// [`ChunkKeyError::ZeroPolyKey`] when `poly_key` is 0 modulo `p`, then
    /// [`ChunkKeyError::EmptyWindowCuts`] when the cipher's output for the
    /// empty window is a cut. Both are rare for random keys; derive another
    /// key.
    ///
    /// ```
    /// use reliakit_chunk::{ChunkKey, ChunkKeyError, ChunkPrf, KeyedConfig};
    ///
    /// struct AllZero;
    /// impl ChunkPrf for AllZero {
    ///     fn eval(&self, _: &[u8; 16]) -> [u8; 16] { [0; 16] }
    /// }
    ///
    /// let config = KeyedConfig::new(1024, 16384, 12)?;
    /// let err = ChunkKey::new(&config, [1; 16], AllZero).unwrap_err();
    /// assert_eq!(err, ChunkKeyError::EmptyWindowCuts);
    /// # Ok::<(), reliakit_chunk::KeyedConfigError>(())
    /// ```
    pub fn new(config: &KeyedConfig, poly_key: [u8; 16], prf: P) -> Result<Self, ChunkKeyError> {
        let k = field::reduce(u128::from_be_bytes(poly_key));
        if k == 0 {
            return Err(ChunkKeyError::ZeroPolyKey);
        }
        // k^w with a fixed sequence of multiplications.
        let mut k_w = k;
        for _ in 1..WINDOW {
            k_w = field::mul(k_w, k);
        }
        // `Init` is u = 0, so the empty window's block is ftob(0).
        if window::is_cut(&prf.eval(&window::block(0)), config.mask()) {
            return Err(ChunkKeyError::EmptyWindowCuts);
        }
        Ok(Self {
            k,
            k_w,
            config: *config,
            prf,
        })
    }
}

impl<P> ChunkKey<P> {
    /// The configuration this key was checked for.
    ///
    /// ```
    /// # use reliakit_chunk::{ChunkKey, ChunkPrf, KeyedConfig};
    /// # struct C;
    /// # impl ChunkPrf for C { fn eval(&self, b: &[u8; 16]) -> [u8; 16] { b.map(|x| x ^ 0x5C) } }
    /// let config = KeyedConfig::new(1024, 16384, 12)?;
    /// let key = ChunkKey::new(&config, [9; 16], C)?;
    /// assert_eq!(key.config().bits(), 12);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub const fn config(&self) -> &KeyedConfig {
        &self.config
    }

    pub(crate) const fn poly(&self) -> (u64, u64) {
        (self.k, self.k_w)
    }

    pub(crate) const fn prf(&self) -> &P {
        &self.prf
    }
}

impl<P: Clone> Clone for ChunkKey<P> {
    fn clone(&self) -> Self {
        Self {
            k: self.k,
            k_w: self.k_w,
            config: self.config,
            prf: self.prf.clone(),
        }
    }
}

impl<P> fmt::Debug for ChunkKey<P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChunkKey")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::format;

    struct Xor(u8);
    impl ChunkPrf for Xor {
        fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
            block.map(|b| b ^ self.0)
        }
    }

    fn config() -> KeyedConfig {
        KeyedConfig::new(1024, 16384, 12).unwrap()
    }

    #[test]
    fn poly_key_is_reduced_big_endian() {
        let mut bytes = [0u8; 16];
        bytes[15] = 5;
        assert_eq!(ChunkKey::new(&config(), bytes, Xor(1)).unwrap().poly().0, 5);
        // p itself and 2p reduce to zero.
        let p = (field::P as u128).to_be_bytes();
        assert_eq!(
            ChunkKey::new(&config(), p, Xor(1)).unwrap_err(),
            ChunkKeyError::ZeroPolyKey
        );
        let two_p = (2 * field::P as u128).to_be_bytes();
        assert_eq!(
            ChunkKey::new(&config(), two_p, Xor(1)).unwrap_err(),
            ChunkKeyError::ZeroPolyKey
        );
        let max = ChunkKey::new(&config(), [0xFF; 16], Xor(1)).unwrap();
        assert_eq!(max.poly().0 as u128, u128::MAX % field::P as u128);
    }

    #[test]
    fn k_w_is_k_to_the_64() {
        let key = ChunkKey::new(&config(), [3; 16], Xor(1)).unwrap();
        let (k, k_w) = key.poly();
        let mut expected = 1u64;
        for _ in 0..64 {
            expected = field::mul(expected, k);
        }
        assert_eq!(k_w, expected);
    }

    /// A cipher with one fixed output.
    struct Fixed([u8; 16]);
    impl ChunkPrf for Fixed {
        fn eval(&self, _: &[u8; 16]) -> [u8; 16] {
            self.0
        }
    }

    #[test]
    fn empty_window_cut_is_rejected_for_this_bits_only() {
        let mut out = [0xAB; 16];
        out[15] = 0;
        out[14] = 0x10; // exactly 12 low zero bits
        let twelve = KeyedConfig::new(1024, 16384, 12).unwrap();
        let thirteen = KeyedConfig::new(1024, 16384, 13).unwrap();
        assert_eq!(
            ChunkKey::new(&twelve, [1; 16], Fixed(out)).unwrap_err(),
            ChunkKeyError::EmptyWindowCuts
        );
        assert!(ChunkKey::new(&thirteen, [1; 16], Fixed(out)).is_ok());
    }

    #[test]
    fn zero_key_is_checked_before_the_cipher() {
        struct Counting(core::cell::Cell<u32>);
        impl ChunkPrf for Counting {
            fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
                self.0.set(self.0.get() + 1);
                block.map(|b| !b)
            }
        }
        let cipher = Counting(core::cell::Cell::new(0));
        assert_eq!(
            ChunkKey::new(&config(), [0; 16], &cipher).unwrap_err(),
            ChunkKeyError::ZeroPolyKey
        );
        assert_eq!(cipher.0.get(), 0, "the cipher must not run for a zero key");
        assert!(ChunkKey::new(&config(), [1; 16], &cipher).is_ok());
        assert_eq!(cipher.0.get(), 1);
    }

    #[test]
    fn debug_shows_no_key_material() {
        let key = ChunkKey::new(&config(), [0x42; 16], Xor(0x99)).unwrap();
        let text = format!("{key:?} {key:#?}");
        assert!(text.contains("ChunkKey"));
        assert!(text.contains("bits: 12"));
        assert!(!text.contains(&format!("{}", key.poly().0)));
        assert!(!text.contains(&format!("{:x}", key.poly().0)));
        assert!(!text.contains("153")); // 0x99
    }

    #[test]
    fn clone_copies_the_key() {
        #[derive(Clone)]
        struct C(u8);
        impl ChunkPrf for C {
            fn eval(&self, block: &[u8; 16]) -> [u8; 16] {
                block.map(|b| b ^ self.0)
            }
        }
        let key = ChunkKey::new(&config(), [5; 16], C(9)).unwrap();
        let copy = key.clone();
        assert_eq!(copy.poly(), key.poly());
        assert_eq!(copy.config(), key.config());
        assert_eq!(copy.prf().0, 9);
    }

    #[test]
    fn errors_have_messages() {
        use std::string::ToString;
        assert_ne!(
            ChunkKeyError::ZeroPolyKey.to_string(),
            ChunkKeyError::EmptyWindowCuts.to_string()
        );
        let as_error: &dyn core::error::Error = &ChunkKeyError::ZeroPolyKey;
        assert!(as_error.source().is_none());
    }

    #[test]
    fn references_forward() {
        let block = [7u8; 16];
        let expected = Xor(3).eval(&block);
        assert_eq!(<&Xor as ChunkPrf>::eval(&&Xor(3), &block), expected);
        let mut blocks = [block; 2];
        <&Xor as ChunkPrf>::eval_blocks(&&Xor(3), &mut blocks);
        assert_eq!(blocks, [expected; 2]);
    }

    #[cfg(feature = "std")]
    #[test]
    fn smart_pointers_forward() {
        use std::{boxed::Box, rc::Rc, sync::Arc};
        let block = [7u8; 16];
        let expected = Xor(3).eval(&block);
        assert_eq!(Box::new(Xor(3)).eval(&block), expected);
        assert_eq!(Arc::new(Xor(3)).eval(&block), expected);
        assert_eq!(Rc::new(Xor(3)).eval(&block), expected);
        let mut blocks = [block; 3];
        Arc::new(Xor(3)).eval_blocks(&mut blocks);
        assert_eq!(blocks, [expected; 3]);
        Box::new(Xor(3)).eval_blocks(&mut blocks[..2]);
        Rc::new(Xor(3)).eval_blocks(&mut blocks[2..]);
        assert_eq!(blocks, [block; 3]);
    }
}
