//! Validated sizes for the keyed mode.

use core::fmt;

use crate::config::{MAXIMUM_MAX, MAXIMUM_MIN, MINIMUM_MAX, MINIMUM_MIN};

/// Smallest accepted `bits` for [`KeyedConfig`].
pub const BITS_MIN: u32 = 8;
/// Largest accepted `bits` for [`KeyedConfig`].
pub const BITS_MAX: u32 = 22;

/// Why a [`KeyedConfig`] was rejected.
///
/// ```
/// use reliakit_chunk::{KeyedConfig, KeyedConfigError};
///
/// assert_eq!(KeyedConfig::new(32, 1024, 12), Err(KeyedConfigError::MinOutOfRange));
/// assert_eq!(KeyedConfig::new(4096, 1024, 12), Err(KeyedConfigError::MinAboveMax));
/// assert_eq!(KeyedConfig::new(1024, 4096, 30), Err(KeyedConfigError::BitsOutOfRange));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeyedConfigError {
    /// The minimum size is outside
    /// [`MINIMUM_MIN`](crate::MINIMUM_MIN)`..=`[`MINIMUM_MAX`](crate::MINIMUM_MAX).
    MinOutOfRange,
    /// The maximum size is outside
    /// [`MAXIMUM_MIN`](crate::MAXIMUM_MIN)`..=`[`MAXIMUM_MAX`](crate::MAXIMUM_MAX).
    MaxOutOfRange,
    /// `bits` is outside [`BITS_MIN`]`..=`[`BITS_MAX`].
    BitsOutOfRange,
    /// The minimum size is larger than the maximum size.
    MinAboveMax,
}

impl fmt::Display for KeyedConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            KeyedConfigError::MinOutOfRange => "minimum chunk size must be 64 to 1048576 bytes",
            KeyedConfigError::MaxOutOfRange => "maximum chunk size must be 1024 to 16777216 bytes",
            KeyedConfigError::BitsOutOfRange => "bits must be 8 to 22",
            KeyedConfigError::MinAboveMax => "minimum chunk size must not exceed the maximum",
        })
    }
}

impl core::error::Error for KeyedConfigError {}

/// Chunk sizes for the keyed mode, validated at construction.
///
/// Sizes are in bytes. Every chunk except the last one of an input is at least
/// `min` bytes, and every chunk is at most `max` bytes. After `min`, each byte
/// ends the chunk with probability `2^-bits` on any data (this is the `λ` of
/// the paper, `λ = 2^bits`), so the mean chunk length is about
/// `min + 2^bits - 1` until `max` cuts it short.
///
/// There is no normalization in the keyed mode: the security proof covers one
/// cut probability for every position.
///
/// ```
/// use reliakit_chunk::KeyedConfig;
///
/// // About 4 KiB + 16 KiB on average, never more than 64 KiB.
/// let config = KeyedConfig::new(4096, 65536, 14)?;
/// assert_eq!((config.min(), config.max(), config.bits()), (4096, 65536, 14));
/// # Ok::<(), reliakit_chunk::KeyedConfigError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyedConfig {
    min: u32,
    max: u32,
    bits: u32,
}

impl KeyedConfig {
    /// Builds a configuration.
    ///
    /// # Errors
    ///
    /// Checks run in this order and the first failure is returned: `min` in
    /// range, `max` in range, `bits` in range, then `min <= max`. Odd sizes are
    /// allowed.
    ///
    /// ```
    /// use reliakit_chunk::{KeyedConfig, KeyedConfigError};
    ///
    /// assert!(KeyedConfig::new(64, 1024, 8).is_ok());
    /// assert_eq!(KeyedConfig::new(64, 1023, 8), Err(KeyedConfigError::MaxOutOfRange));
    /// ```
    pub const fn new(min: u32, max: u32, bits: u32) -> Result<Self, KeyedConfigError> {
        if min < MINIMUM_MIN || min > MINIMUM_MAX {
            return Err(KeyedConfigError::MinOutOfRange);
        }
        if max < MAXIMUM_MIN || max > MAXIMUM_MAX {
            return Err(KeyedConfigError::MaxOutOfRange);
        }
        if bits < BITS_MIN || bits > BITS_MAX {
            return Err(KeyedConfigError::BitsOutOfRange);
        }
        if min > max {
            return Err(KeyedConfigError::MinAboveMax);
        }
        Ok(Self { min, max, bits })
    }

    /// The minimum chunk size in bytes.
    ///
    /// ```
    /// # let config = reliakit_chunk::KeyedConfig::new(4096, 65536, 14)?;
    /// assert_eq!(config.min(), 4096);
    /// # Ok::<(), reliakit_chunk::KeyedConfigError>(())
    /// ```
    pub const fn min(&self) -> u32 {
        self.min
    }

    /// The maximum chunk size in bytes.
    ///
    /// ```
    /// # let config = reliakit_chunk::KeyedConfig::new(4096, 65536, 14)?;
    /// assert_eq!(config.max(), 65536);
    /// # Ok::<(), reliakit_chunk::KeyedConfigError>(())
    /// ```
    pub const fn max(&self) -> u32 {
        self.max
    }

    /// `bits`: a position after `min` is a cut when the low `bits` bits of the
    /// cipher output are zero.
    ///
    /// ```
    /// # let config = reliakit_chunk::KeyedConfig::new(4096, 65536, 14)?;
    /// assert_eq!(config.bits(), 14);
    /// # Ok::<(), reliakit_chunk::KeyedConfigError>(())
    /// ```
    pub const fn bits(&self) -> u32 {
        self.bits
    }

    /// The mask applied to the cipher output, read as a big-endian integer.
    #[inline]
    pub(crate) const fn mask(&self) -> u128 {
        (1u128 << self.bits) - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::ToString;

    #[test]
    fn accepts_every_bound() {
        assert!(KeyedConfig::new(MINIMUM_MIN, MAXIMUM_MIN, BITS_MIN).is_ok());
        assert!(KeyedConfig::new(MINIMUM_MAX, MAXIMUM_MAX, BITS_MAX).is_ok());
        assert!(KeyedConfig::new(1024, 1024, 8).is_ok());
        assert!(KeyedConfig::new(65, 1025, 9).is_ok());
    }

    #[test]
    fn rejects_just_outside_each_bound_in_order() {
        use KeyedConfigError::*;
        assert_eq!(KeyedConfig::new(63, 1024, 8), Err(MinOutOfRange));
        assert_eq!(
            KeyedConfig::new(MINIMUM_MAX + 1, MAXIMUM_MAX, 8),
            Err(MinOutOfRange)
        );
        assert_eq!(KeyedConfig::new(64, 1023, 8), Err(MaxOutOfRange));
        assert_eq!(KeyedConfig::new(64, MAXIMUM_MAX + 1, 8), Err(MaxOutOfRange));
        assert_eq!(KeyedConfig::new(64, 1024, 7), Err(BitsOutOfRange));
        assert_eq!(KeyedConfig::new(64, 1024, 23), Err(BitsOutOfRange));
        assert_eq!(KeyedConfig::new(2048, 1024, 8), Err(MinAboveMax));
        // Order: min, max, bits, ordering.
        assert_eq!(KeyedConfig::new(0, 0, 0), Err(MinOutOfRange));
        assert_eq!(KeyedConfig::new(64, 0, 0), Err(MaxOutOfRange));
        assert_eq!(KeyedConfig::new(4096, 1024, 0), Err(BitsOutOfRange));
    }

    #[test]
    fn mask_has_bits_low_ones() {
        assert_eq!(KeyedConfig::new(64, 1024, 8).unwrap().mask(), 0xFF);
        assert_eq!(KeyedConfig::new(64, 1024, 22).unwrap().mask(), 0x3F_FFFF);
    }

    #[test]
    fn every_error_has_its_own_message() {
        use KeyedConfigError::*;
        let messages: std::vec::Vec<_> =
            [MinOutOfRange, MaxOutOfRange, BitsOutOfRange, MinAboveMax]
                .iter()
                .map(ToString::to_string)
                .collect();
        for (index, message) in messages.iter().enumerate() {
            assert!(!message.is_empty());
            assert!(!messages[..index].contains(message));
        }
        let as_error: &dyn core::error::Error = &MinAboveMax;
        assert!(as_error.source().is_none());
    }
}
