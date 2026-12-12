//! Cut-point masks and the rule that picks them from the average size.
//
// The `MASKS` table is copied from the `fastcdc` crate, version 5.0.0
// (`src/v2020/mod.rs`), which is MIT licensed:
//
//     Copyright (c) 2019 Nathan Fiedler
//
// `fastcdc` documents the entries for 64 B to 128 KiB as taken from the C
// reference implementation of FastCDC (the destor repository) and the rest
// from restic-FastCDC. The full permission notice is in this crate's README
// under "Third-party notices".

/// One mask per size bucket, indexed by the rounded base-2 logarithm of the
/// average size plus or minus the normalization level.
#[rustfmt::skip]
pub(crate) const MASKS: [u64; 26] = [
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000001804110,
    0x0000000001803110,
    0x0000000018035100,
    0x0000001800035300,
    0x0000019000353000,
    0x0000590003530000,
    0x0000d90003530000,
    0x0000d90103530000,
    0x0000d90303530000,
    0x0000d90313530000,
    0x0000d90f03530000,
    0x0000d90303537000,
    0x0000d90703537000,
    0x0000d90707537000,
    0x0000d91707537000,
    0x0000d91747537000,
    0x0000d91767537000,
    0x0000d93767537000,
    0x0000d93777537000,
    0x0000d93777577000,
    0x0000db3777577000,
];

/// `round(log2(avg))` in integer arithmetic.
///
/// `log2(avg) >= k + 0.5` exactly when `avg * avg >= 2^(2k + 1)`, with
/// `k = floor(log2(avg))`. The two sides are never equal for an integer, so
/// there is no tie to break. `avg` is at most `2^22` here, so the square fits
/// in a `u64` with room to spare.
pub(crate) const fn rounded_log2(avg: u32) -> u32 {
    let floor = 31u32.saturating_sub(avg.leading_zeros());
    let square = (avg as u64) * (avg as u64);
    let half = 1u64 << (2 * floor + 1);
    if square >= half { floor + 1 } else { floor }
}

/// The strict and loose masks for an average size and a level.
///
/// A validated `avg` gives 8 to 22 bits and `level` is at most 3, so both
/// indexes stay within 5 to 25.
pub(crate) const fn select(avg: u32, level: u32) -> (u64, u64) {
    let bits = rounded_log2(avg);
    (
        MASKS[(bits + level) as usize],
        MASKS[(bits - level) as usize],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AVERAGE_MAX, AVERAGE_MIN};

    /// `(first average size, bits)` for each run of equal `round(log2(avg))`,
    /// generated from `fastcdc::v2020::select_masks` at fastcdc 5.0.0
    /// (commit eeb3cbe8ed4eeef020aa346707bbdb29abd814ad) by walking every
    /// average size from 256 to 4_194_304. The generator also checked that
    /// `select_masks` returns `MASKS[bits + level]` and `MASKS[bits - level]`
    /// for every one of those sizes at every level. Commit
    /// b025a70229a13d9482c943d27e494c40e84e0892 gives the same table.
    const FASTCDC_BUCKETS: [(u32, u32); 15] = [
        (256, 8),
        (363, 9),
        (725, 10),
        (1449, 11),
        (2897, 12),
        (5793, 13),
        (11586, 14),
        (23171, 15),
        (46341, 16),
        (92682, 17),
        (185364, 18),
        (370728, 19),
        (741456, 20),
        (1482911, 21),
        (2965821, 22),
    ];

    /// The same table again, kept apart from the one the crate uses so a
    /// changed entry cannot go unnoticed.
    #[rustfmt::skip]
    const FASTCDC_MASKS: [u64; 26] = [
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000001804110,
    0x0000000001803110,
    0x0000000018035100,
    0x0000001800035300,
    0x0000019000353000,
    0x0000590003530000,
    0x0000d90003530000,
    0x0000d90103530000,
    0x0000d90303530000,
    0x0000d90313530000,
    0x0000d90f03530000,
    0x0000d90303537000,
    0x0000d90703537000,
    0x0000d90707537000,
    0x0000d91707537000,
    0x0000d91747537000,
    0x0000d91767537000,
    0x0000d93767537000,
    0x0000d93777537000,
    0x0000d93777577000,
    0x0000db3777577000,
    ];

    fn fastcdc_bits(avg: u32) -> u32 {
        FASTCDC_BUCKETS
            .iter()
            .rev()
            .find(|(first, _)| avg >= *first)
            .map(|(_, bits)| *bits)
            .expect("avg is at least 256")
    }

    #[test]
    fn mask_table_matches_fastcdc() {
        assert_eq!(MASKS, FASTCDC_MASKS);
    }

    #[test]
    fn rounded_log2_matches_fastcdc_for_every_average() {
        let mut checked = 0u32;
        for avg in AVERAGE_MIN..=AVERAGE_MAX {
            assert_eq!(rounded_log2(avg), fastcdc_bits(avg), "avg {avg}");
            checked += 1;
        }
        assert_eq!(checked, 4_194_049);
    }

    #[test]
    fn select_matches_fastcdc_for_every_average_and_level() {
        for avg in AVERAGE_MIN..=AVERAGE_MAX {
            let bits = fastcdc_bits(avg);
            for level in 0..=3 {
                let want = (
                    FASTCDC_MASKS[(bits + level) as usize],
                    FASTCDC_MASKS[(bits - level) as usize],
                );
                assert_eq!(select(avg, level), want, "avg {avg} level {level}");
            }
        }
    }

    #[test]
    fn bucket_edges_round_at_the_square_root_of_two() {
        assert_eq!(rounded_log2(256), 8);
        assert_eq!(rounded_log2(362), 8);
        assert_eq!(rounded_log2(363), 9);
        assert_eq!(rounded_log2(511), 9);
        assert_eq!(rounded_log2(512), 9);
        assert_eq!(rounded_log2(724), 9);
        assert_eq!(rounded_log2(725), 10);
        assert_eq!(rounded_log2(2_965_820), 21);
        assert_eq!(rounded_log2(2_965_821), 22);
        assert_eq!(rounded_log2(4_194_304), 22);
    }

    #[test]
    fn rounded_log2_is_total() {
        assert_eq!(rounded_log2(0), 0);
        assert_eq!(rounded_log2(1), 0);
        assert_eq!(rounded_log2(2), 1);
        assert_eq!(rounded_log2(3), 2);
        assert_eq!(rounded_log2(u32::MAX), 32);
    }

    #[test]
    fn selected_masks_are_never_the_zero_padding() {
        for avg in [AVERAGE_MIN, 362, 363, 16_384, AVERAGE_MAX] {
            for level in 0..=3 {
                let (strict, loose) = select(avg, level);
                assert_ne!(strict, 0);
                assert_ne!(loose, 0);
                assert!(strict.count_ones() >= loose.count_ones());
            }
        }
    }
}
