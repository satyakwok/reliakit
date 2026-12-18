//! Arithmetic modulo `p = 2^64 - 2^32 + 1`, written without branches.
//!
//! Every function here takes and returns canonical values (`0 <= v < p`),
//! except `reduce`, which accepts any `u128`. None of them branches, loops,
//! indexes memory or returns early: carries and borrows become all-ones or
//! all-zeros masks. A test in `ct.rs` reads this file up to the end marker and
//! rejects those constructs, and a CI job checks the compiled functions for
//! conditional branches (see the keyed-mode RFC, section 4).

/// The modulus, `2^64 - 2^32 + 1`.
pub(crate) const P: u64 = 0xFFFF_FFFF_0000_0001;

/// `2^64 mod p`, which is `2^32 - 1`.
const EPSILON: u64 = 0xFFFF_FFFF;

/// All ones when `flag` is set, else zero.
#[cfg_attr(reliakit_ct_check, inline(never))]
#[cfg_attr(not(reliakit_ct_check), inline)]
const fn mask(flag: bool) -> u64 {
    0u64.wrapping_sub(flag as u64)
}

/// Maps a value below `2^64` to `0..p` by subtracting `p` once when needed.
#[cfg_attr(reliakit_ct_check, inline(never))]
#[cfg_attr(not(reliakit_ct_check), inline)]
const fn canonical(value: u64) -> u64 {
    let (reduced, borrow) = value.overflowing_sub(P);
    // A borrow means `value < p`: add `p` back, giving `value` itself.
    reduced.wrapping_add(P & mask(borrow))
}

/// `(a + b) mod p`.
#[cfg_attr(reliakit_ct_check, inline(never))]
#[cfg_attr(not(reliakit_ct_check), inline)]
pub(crate) const fn add(a: u64, b: u64) -> u64 {
    let (sum, carry) = a.overflowing_add(b);
    // A carry dropped 2^64, which is 2^32 - 1 mod p. With a, b < p the
    // corrected sum is below p, so it cannot carry again.
    canonical(sum.wrapping_add(EPSILON & mask(carry)))
}

/// `(a - b) mod p`.
#[cfg_attr(reliakit_ct_check, inline(never))]
#[cfg_attr(not(reliakit_ct_check), inline)]
pub(crate) const fn sub(a: u64, b: u64) -> u64 {
    let (difference, borrow) = a.overflowing_sub(b);
    // A borrow added 2^64; the true result a - b + p is that minus 2^32 - 1.
    difference.wrapping_sub(EPSILON & mask(borrow))
}

/// `x mod p` for any 128-bit `x`.
#[cfg_attr(reliakit_ct_check, inline(never))]
#[cfg_attr(not(reliakit_ct_check), inline)]
pub(crate) const fn reduce(x: u128) -> u64 {
    let low = x as u64;
    let high = (x >> 64) as u64;
    let high_high = high >> 32;
    let high_low = high & EPSILON;
    // x = low + high_low * 2^64 + high_high * 2^96
    //   = low + high_low * (2^32 - 1) - high_high   (mod p)
    let (t0, borrow) = low.overflowing_sub(high_high);
    // After a borrow t0 >= 2^64 - 2^32 + 1, so this cannot underflow.
    let t0 = t0.wrapping_sub(EPSILON & mask(borrow));
    let t1 = high_low.wrapping_mul(EPSILON);
    let (t2, carry) = t0.overflowing_add(t1);
    // After a carry t2 <= 2^64 - 2^33, so adding 2^32 - 1 cannot carry.
    canonical(t2.wrapping_add(EPSILON & mask(carry)))
}

/// `(a * b) mod p`.
#[cfg_attr(reliakit_ct_check, inline(never))]
#[cfg_attr(not(reliakit_ct_check), inline)]
pub(crate) const fn mul(a: u64, b: u64) -> u64 {
    reduce((a as u128).wrapping_mul(b as u128))
}

// END OF CONSTANT-TIME CODE. Everything below is tests.

#[cfg(test)]
mod tests {
    use super::*;

    const EDGES: [u64; 8] = [0, 1, 2, EPSILON - 1, EPSILON, EPSILON + 1, P - 2, P - 1];

    fn model_mul(a: u64, b: u64) -> u64 {
        ((a as u128 * b as u128) % P as u128) as u64
    }

    fn model_add(a: u64, b: u64) -> u64 {
        ((a as u128 + b as u128) % P as u128) as u64
    }

    fn model_sub(a: u64, b: u64) -> u64 {
        ((a as u128 + P as u128 - b as u128) % P as u128) as u64
    }

    struct SplitMix(u64);

    impl SplitMix {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
    }

    #[test]
    fn modulus_is_goldilocks() {
        assert_eq!(P as u128, (1u128 << 64) - (1u128 << 32) + 1);
        assert_eq!(((1u128 << 64) % P as u128) as u64, EPSILON);
    }

    #[test]
    fn edge_values_match_the_model() {
        for &a in &EDGES {
            for &b in &EDGES {
                assert_eq!(mul(a, b), model_mul(a, b), "mul {a} {b}");
                assert_eq!(add(a, b), model_add(a, b), "add {a} {b}");
                assert_eq!(sub(a, b), model_sub(a, b), "sub {a} {b}");
            }
        }
    }

    #[test]
    fn random_values_match_the_model() {
        let mut rng = SplitMix(0xF1E1D);
        for _ in 0..200_000 {
            let a = rng.next() % P;
            let b = rng.next() % P;
            assert_eq!(mul(a, b), model_mul(a, b));
            assert_eq!(add(a, b), model_add(a, b));
            assert_eq!(sub(a, b), model_sub(a, b));
        }
    }

    #[test]
    fn reduce_handles_every_kind_of_128_bit_value() {
        let mut rng = SplitMix(0x12345);
        let mut values = std::vec![
            0u128,
            1,
            P as u128,
            P as u128 - 1,
            P as u128 + 1,
            u64::MAX as u128,
            u128::MAX,
            u128::MAX - 1,
            (P as u128) * (P as u128),
            ((P - 1) as u128) * ((P - 1) as u128),
            1u128 << 96,
            (1u128 << 96) - 1,
            (1u128 << 64) * EPSILON as u128,
        ];
        for _ in 0..200_000 {
            values.push((rng.next() as u128) << 64 | rng.next() as u128);
            values.push(rng.next() as u128);
        }
        for x in values {
            assert_eq!(reduce(x) as u128, x % P as u128, "{x:#x}");
            assert!(reduce(x) < P);
        }
    }

    #[test]
    fn canonical_subtracts_p_only_at_or_above_p() {
        assert_eq!(canonical(P - 1), P - 1);
        assert_eq!(canonical(P), 0);
        assert_eq!(canonical(u64::MAX), u64::MAX - P);
        assert_eq!(canonical(0), 0);
    }
}
