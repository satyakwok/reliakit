//! Validated chunk sizes and the normalization level.

use core::fmt;

use crate::mask;

/// Smallest accepted minimum chunk size, in bytes.
pub const MINIMUM_MIN: u32 = 64;
/// Largest accepted minimum chunk size, in bytes.
pub const MINIMUM_MAX: u32 = 1_048_576;
/// Smallest accepted average chunk size, in bytes.
pub const AVERAGE_MIN: u32 = 256;
/// Largest accepted average chunk size, in bytes.
pub const AVERAGE_MAX: u32 = 4_194_304;
/// Smallest accepted maximum chunk size, in bytes.
pub const MAXIMUM_MIN: u32 = 1024;
/// Largest accepted maximum chunk size, in bytes.
pub const MAXIMUM_MAX: u32 = 16_777_216;

/// How strongly chunk sizes are pulled towards the average.
///
/// Level 0 turns normalization off. Higher levels make cuts rarer before the
/// average size and more likely after it, which narrows the spread of chunk
/// sizes. The level is part of what decides cut points: two chunkers agree
/// only if they use the same level.
///
/// ```
/// use reliakit_chunk::Normalization;
///
/// assert_eq!(Normalization::default(), Normalization::Level1);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Normalization {
    /// No normalization: one mask for the whole chunk.
    Level0,
    /// The default, and the default of `fastcdc`.
    #[default]
    Level1,
    /// Stronger normalization.
    Level2,
    /// The strongest level.
    Level3,
}

impl Normalization {
    /// The number of mask steps this level moves away from the average.
    pub(crate) const fn bits(self) -> u32 {
        match self {
            Normalization::Level0 => 0,
            Normalization::Level1 => 1,
            Normalization::Level2 => 2,
            Normalization::Level3 => 3,
        }
    }
}

/// Why a [`ChunkConfig`] was rejected.
///
/// ```
/// use reliakit_chunk::{ChunkConfig, ChunkConfigError};
///
/// assert_eq!(ChunkConfig::new(63, 256, 1024), Err(ChunkConfigError::MinOutOfRange));
/// assert_eq!(ChunkConfig::new(64, 257, 1024), Err(ChunkConfigError::AvgOdd));
/// assert_eq!(ChunkConfig::new(512, 256, 1024), Err(ChunkConfigError::MinAboveAvg));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChunkConfigError {
    /// The minimum size is outside [`MINIMUM_MIN`]`..=`[`MINIMUM_MAX`].
    MinOutOfRange,
    /// The average size is outside [`AVERAGE_MIN`]`..=`[`AVERAGE_MAX`].
    AvgOutOfRange,
    /// The maximum size is outside [`MAXIMUM_MIN`]`..=`[`MAXIMUM_MAX`].
    MaxOutOfRange,
    /// The minimum size is odd.
    MinOdd,
    /// The average size is odd.
    AvgOdd,
    /// The maximum size is odd.
    MaxOdd,
    /// The minimum size is larger than the average size.
    MinAboveAvg,
    /// The average size is larger than the maximum size.
    AvgAboveMax,
}

impl fmt::Display for ChunkConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ChunkConfigError::MinOutOfRange => "minimum chunk size must be 64 to 1048576 bytes",
            ChunkConfigError::AvgOutOfRange => "average chunk size must be 256 to 4194304 bytes",
            ChunkConfigError::MaxOutOfRange => "maximum chunk size must be 1024 to 16777216 bytes",
            ChunkConfigError::MinOdd => "minimum chunk size must be even",
            ChunkConfigError::AvgOdd => "average chunk size must be even",
            ChunkConfigError::MaxOdd => "maximum chunk size must be even",
            ChunkConfigError::MinAboveAvg => "minimum chunk size must not exceed the average",
            ChunkConfigError::AvgAboveMax => "average chunk size must not exceed the maximum",
        })
    }
}

impl core::error::Error for ChunkConfigError {}

/// Chunk sizes and normalization level, validated at construction.
///
/// Sizes are in bytes. Every chunk except the last one of an input is at least
/// `min` bytes, and every chunk is at most `max` bytes. `avg` is the size the
/// chunker aims for on ordinary data; it is not a guarantee.
///
/// The sizes and the level decide the cut points together with the
/// [`GearTable`](crate::GearTable). Changing any of them changes the chunks.
///
/// ```
/// use reliakit_chunk::{ChunkConfig, Normalization};
///
/// let config = ChunkConfig::new(4096, 16384, 65536)?.with_level(Normalization::Level2);
/// assert_eq!(config.min(), 4096);
/// assert_eq!(config.avg(), 16384);
/// assert_eq!(config.max(), 65536);
/// assert_eq!(config.level(), Normalization::Level2);
/// # Ok::<(), reliakit_chunk::ChunkConfigError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkConfig {
    min: u32,
    avg: u32,
    max: u32,
    level: Normalization,
}

impl ChunkConfig {
    /// Builds a configuration with normalization level 1.
    ///
    /// # Errors
    ///
    /// Checks run in this order and the first failure is returned: `min`, `avg`
    /// and `max` in range, then `min`, `avg` and `max` even, then `min <= avg`,
    /// then `avg <= max`.
    ///
    /// ```
    /// use reliakit_chunk::{ChunkConfig, ChunkConfigError};
    ///
    /// assert!(ChunkConfig::new(64, 256, 1024).is_ok());
    /// assert_eq!(ChunkConfig::new(0, 256, 1024), Err(ChunkConfigError::MinOutOfRange));
    /// assert_eq!(ChunkConfig::new(64, 4096, 1024), Err(ChunkConfigError::AvgAboveMax));
    /// ```
    pub const fn new(min: u32, avg: u32, max: u32) -> Result<Self, ChunkConfigError> {
        if min < MINIMUM_MIN || min > MINIMUM_MAX {
            return Err(ChunkConfigError::MinOutOfRange);
        }
        if avg < AVERAGE_MIN || avg > AVERAGE_MAX {
            return Err(ChunkConfigError::AvgOutOfRange);
        }
        if max < MAXIMUM_MIN || max > MAXIMUM_MAX {
            return Err(ChunkConfigError::MaxOutOfRange);
        }
        if min % 2 != 0 {
            return Err(ChunkConfigError::MinOdd);
        }
        if avg % 2 != 0 {
            return Err(ChunkConfigError::AvgOdd);
        }
        if max % 2 != 0 {
            return Err(ChunkConfigError::MaxOdd);
        }
        if min > avg {
            return Err(ChunkConfigError::MinAboveAvg);
        }
        if avg > max {
            return Err(ChunkConfigError::AvgAboveMax);
        }
        Ok(Self {
            min,
            avg,
            max,
            level: Normalization::Level1,
        })
    }

    /// 1 KiB minimum, 4 KiB average, 16 KiB maximum, level 1.
    ///
    /// ```
    /// use reliakit_chunk::ChunkConfig;
    ///
    /// assert_eq!(Ok(ChunkConfig::avg_4k()), ChunkConfig::new(1024, 4096, 16384));
    /// ```
    pub const fn avg_4k() -> Self {
        Self::preset(4096)
    }

    /// 4 KiB minimum, 16 KiB average, 64 KiB maximum, level 1.
    ///
    /// ```
    /// use reliakit_chunk::ChunkConfig;
    ///
    /// assert_eq!(Ok(ChunkConfig::avg_16k()), ChunkConfig::new(4096, 16384, 65536));
    /// ```
    pub const fn avg_16k() -> Self {
        Self::preset(16384)
    }

    /// 16 KiB minimum, 64 KiB average, 256 KiB maximum, level 1.
    ///
    /// ```
    /// use reliakit_chunk::ChunkConfig;
    ///
    /// assert_eq!(Ok(ChunkConfig::avg_64k()), ChunkConfig::new(16384, 65536, 262144));
    /// ```
    pub const fn avg_64k() -> Self {
        Self::preset(65536)
    }

    /// A preset with `min = avg / 4` and `max = avg * 4`.
    const fn preset(avg: u32) -> Self {
        Self {
            min: avg / 4,
            avg,
            max: avg * 4,
            level: Normalization::Level1,
        }
    }

    /// Returns the configuration with another normalization level.
    ///
    /// ```
    /// use reliakit_chunk::{ChunkConfig, Normalization};
    ///
    /// let config = ChunkConfig::avg_16k().with_level(Normalization::Level0);
    /// assert_eq!(config.level(), Normalization::Level0);
    /// ```
    #[must_use]
    pub const fn with_level(mut self, level: Normalization) -> Self {
        self.level = level;
        self
    }

    /// The minimum chunk size in bytes.
    ///
    /// ```
    /// assert_eq!(reliakit_chunk::ChunkConfig::avg_4k().min(), 1024);
    /// ```
    pub const fn min(&self) -> u32 {
        self.min
    }

    /// The average chunk size in bytes.
    ///
    /// ```
    /// assert_eq!(reliakit_chunk::ChunkConfig::avg_4k().avg(), 4096);
    /// ```
    pub const fn avg(&self) -> u32 {
        self.avg
    }

    /// The maximum chunk size in bytes.
    ///
    /// ```
    /// assert_eq!(reliakit_chunk::ChunkConfig::avg_4k().max(), 16384);
    /// ```
    pub const fn max(&self) -> u32 {
        self.max
    }

    /// The normalization level.
    ///
    /// ```
    /// use reliakit_chunk::{ChunkConfig, Normalization};
    ///
    /// assert_eq!(ChunkConfig::avg_4k().level(), Normalization::Level1);
    /// ```
    pub const fn level(&self) -> Normalization {
        self.level
    }

    /// The strict mask (used below `avg`) and the loose mask (from `avg` on).
    pub(crate) const fn masks(&self) -> (u64, u64) {
        mask::select(self.avg, self.level.bits())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::ToString;

    #[test]
    fn accepts_every_bound() {
        assert!(ChunkConfig::new(MINIMUM_MIN, AVERAGE_MIN, MAXIMUM_MIN).is_ok());
        assert!(ChunkConfig::new(MINIMUM_MAX, AVERAGE_MAX, MAXIMUM_MAX).is_ok());
        assert!(ChunkConfig::new(64, 4_194_304, 16_777_216).is_ok());
        assert!(ChunkConfig::new(1_048_576, 1_048_576, 1_048_576).is_ok());
    }

    #[test]
    fn rejects_just_outside_each_bound() {
        use ChunkConfigError::*;
        assert_eq!(ChunkConfig::new(62, 256, 1024), Err(MinOutOfRange));
        assert_eq!(ChunkConfig::new(63, 256, 1024), Err(MinOutOfRange));
        assert_eq!(ChunkConfig::new(0, 256, 1024), Err(MinOutOfRange));
        assert_eq!(
            ChunkConfig::new(1_048_577, 4_194_304, 16_777_216),
            Err(MinOutOfRange)
        );
        assert_eq!(
            ChunkConfig::new(1_048_578, 4_194_304, 16_777_216),
            Err(MinOutOfRange)
        );
        assert_eq!(ChunkConfig::new(64, 254, 1024), Err(AvgOutOfRange));
        assert_eq!(ChunkConfig::new(64, 255, 1024), Err(AvgOutOfRange));
        assert_eq!(ChunkConfig::new(64, 0, 1024), Err(AvgOutOfRange));
        assert_eq!(
            ChunkConfig::new(64, 4_194_305, 16_777_216),
            Err(AvgOutOfRange)
        );
        assert_eq!(
            ChunkConfig::new(64, 4_194_306, 16_777_216),
            Err(AvgOutOfRange)
        );
        assert_eq!(ChunkConfig::new(64, 256, 1022), Err(MaxOutOfRange));
        assert_eq!(ChunkConfig::new(64, 256, 1023), Err(MaxOutOfRange));
        assert_eq!(ChunkConfig::new(64, 256, 0), Err(MaxOutOfRange));
        assert_eq!(ChunkConfig::new(64, 256, 16_777_217), Err(MaxOutOfRange));
        assert_eq!(ChunkConfig::new(64, 256, 16_777_218), Err(MaxOutOfRange));
        assert_eq!(
            ChunkConfig::new(u32::MAX, u32::MAX, u32::MAX),
            Err(MinOutOfRange)
        );
    }

    #[test]
    fn rejects_odd_sizes() {
        use ChunkConfigError::*;
        assert_eq!(ChunkConfig::new(65, 256, 1024), Err(MinOdd));
        assert_eq!(ChunkConfig::new(64, 257, 1024), Err(AvgOdd));
        assert_eq!(ChunkConfig::new(64, 256, 1025), Err(MaxOdd));
    }

    #[test]
    fn rejects_wrong_order_but_allows_equal_sizes() {
        use ChunkConfigError::*;
        assert_eq!(ChunkConfig::new(258, 256, 1024), Err(MinAboveAvg));
        assert_eq!(ChunkConfig::new(64, 1026, 1024), Err(AvgAboveMax));
        assert!(ChunkConfig::new(256, 256, 1024).is_ok());
        assert!(ChunkConfig::new(64, 1024, 1024).is_ok());
        assert!(ChunkConfig::new(1024, 1024, 1024).is_ok());
    }

    #[test]
    fn reports_the_first_failure_in_documented_order() {
        use ChunkConfigError::*;
        // Range before parity, parity before ordering, min before avg before max.
        assert_eq!(ChunkConfig::new(63, 255, 1023), Err(MinOutOfRange));
        assert_eq!(ChunkConfig::new(65, 255, 1023), Err(AvgOutOfRange));
        assert_eq!(ChunkConfig::new(65, 257, 1023), Err(MaxOutOfRange));
        assert_eq!(ChunkConfig::new(65, 257, 1025), Err(MinOdd));
        assert_eq!(ChunkConfig::new(66, 257, 1025), Err(AvgOdd));
        assert_eq!(ChunkConfig::new(2050, 2049, 1025), Err(AvgOdd));
        assert_eq!(ChunkConfig::new(2050, 2048, 1025), Err(MaxOdd));
        assert_eq!(ChunkConfig::new(4098, 4096, 1024), Err(MinAboveAvg));
    }

    #[test]
    fn presets_are_valid_and_level_one() {
        let presets = [
            (ChunkConfig::avg_4k(), 1024, 4096, 16_384),
            (ChunkConfig::avg_16k(), 4096, 16_384, 65_536),
            (ChunkConfig::avg_64k(), 16_384, 65_536, 262_144),
        ];
        for (preset, min, avg, max) in presets {
            assert_eq!(Ok(preset), ChunkConfig::new(min, avg, max));
            assert_eq!((preset.min(), preset.avg(), preset.max()), (min, avg, max));
            assert_eq!(preset.level(), Normalization::Level1);
        }
    }

    #[test]
    fn with_level_changes_only_the_level() {
        let base = ChunkConfig::avg_16k();
        for level in [
            Normalization::Level0,
            Normalization::Level1,
            Normalization::Level2,
            Normalization::Level3,
        ] {
            let changed = base.with_level(level);
            assert_eq!(changed.level(), level);
            assert_eq!(
                (changed.min(), changed.avg(), changed.max()),
                (4096, 16_384, 65_536)
            );
        }
        assert_ne!(base, base.with_level(Normalization::Level2));
    }

    #[test]
    fn level_bits_count_up_from_zero() {
        assert_eq!(Normalization::Level0.bits(), 0);
        assert_eq!(Normalization::Level1.bits(), 1);
        assert_eq!(Normalization::Level2.bits(), 2);
        assert_eq!(Normalization::Level3.bits(), 3);
    }

    #[test]
    fn masks_follow_the_level() {
        let config = ChunkConfig::avg_16k();
        assert_eq!(config.masks(), mask::select(16_384, 1));
        assert_eq!(
            config.with_level(Normalization::Level3).masks(),
            mask::select(16_384, 3)
        );
    }

    #[test]
    fn every_error_has_its_own_message() {
        use ChunkConfigError::*;
        let all = [
            MinOutOfRange,
            AvgOutOfRange,
            MaxOutOfRange,
            MinOdd,
            AvgOdd,
            MaxOdd,
            MinAboveAvg,
            AvgAboveMax,
        ];
        let messages: std::vec::Vec<_> = all.iter().map(ToString::to_string).collect();
        for (index, message) in messages.iter().enumerate() {
            assert!(!message.is_empty());
            assert!(!messages[..index].contains(message));
        }
        assert_eq!(MinOdd.to_string(), "minimum chunk size must be even");
        let as_error: &dyn core::error::Error = &MinOdd;
        assert!(as_error.source().is_none());
    }
}
