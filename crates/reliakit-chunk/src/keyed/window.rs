//! The rolling polynomial hash over the last 64 bytes, and the block layout.
//!
//! This is `Update` and the `ftob` encoding of Chk-PHTE (paper A, section 4.2,
//! Fig. 4) with `w = 64` and `btof(b) = b`. Like `field`, it does not branch on
//! the key or the data: the ring buffer is indexed by the number of bytes taken,
//! and slots that were never written hold 0, which is what `Update` subtracts
//! while the window is filling (`b_old <- 0`).

use super::field;

/// The window length `w`.
pub(crate) const WINDOW: usize = 64;

/// The polynomial state `u` and the bytes of the current window.
#[derive(Clone)]
pub(crate) struct Window {
    ring: [u8; WINDOW],
    /// Bytes taken so far, modulo 256. The next byte goes to slot
    /// `next % 64`; 256 is a multiple of 64, so wrapping keeps the order.
    next: u8,
    /// `u`, canonical in `0..p`.
    state: u64,
}

impl Window {
    /// `Init`: `u = 0` and an empty window.
    #[inline]
    pub(crate) const fn new() -> Self {
        Self {
            ring: [0; WINDOW],
            next: 0,
            state: 0,
        }
    }

    /// `Update` with one byte. `k` is the polynomial key and `k_w` is `k^w`.
    ///
    /// Fig. 4 computes `(u - b_old k^(w-1)) k + b`. This computes the same
    /// field element as `u k + (b - b_old k^w)`, which keeps the subtraction
    /// off the chain from one state to the next.
    #[cfg_attr(reliakit_ct_check, inline(never))]
    #[cfg_attr(not(reliakit_ct_check), inline)]
    pub(crate) fn update(&mut self, byte: u8, k: u64, k_w: u64) {
        let slot = usize::from(self.next & 63);
        let old = self.ring[slot];
        let incoming = field::sub(u64::from(byte), field::mul(u64::from(old), k_w));
        self.state = field::add(field::mul(self.state, k), incoming);
        self.ring[slot] = byte;
        self.next = self.next.wrapping_add(1);
    }

    /// The current `u`.
    #[inline]
    pub(crate) const fn state(&self) -> u64 {
        self.state
    }
}

/// `ftob(u)`: `u` as 8 bytes little-endian, then 8 zero bytes.
#[cfg_attr(reliakit_ct_check, inline(never))]
#[cfg_attr(not(reliakit_ct_check), inline)]
pub(crate) const fn block(u: u64) -> [u8; 16] {
    let b = u.to_le_bytes();
    [
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], 0, 0, 0, 0, 0, 0, 0, 0,
    ]
}

/// The cut decision: the cipher output read as a big-endian integer `c`, cut
/// when `c mod 2^bits = 0`.
#[inline]
pub(crate) const fn is_cut(output: &[u8; 16], mask: u128) -> bool {
    u128::from_be_bytes(*output) & mask == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `WindowEval` from Fig. 4, computed directly: the sum of
    /// `b_i * k^(w-1-i)` over the last `w` bytes, zero-padded on the left.
    fn window_eval(bytes: &[u8], k: u64) -> u64 {
        let start = bytes.len().saturating_sub(WINDOW);
        let mut u = 0u64;
        for &b in &bytes[start..] {
            // Horner's rule gives the same polynomial.
            u = field::add(field::mul(u, k), u64::from(b));
        }
        u
    }

    fn power(k: u64, e: u32) -> u64 {
        let mut r = 1;
        for _ in 0..e {
            r = field::mul(r, k);
        }
        r
    }

    #[test]
    fn rolling_update_equals_window_eval_at_every_position() {
        let k = 0x1234_5678_9ABC_DEF1 % field::P;
        let k_w = power(k, 64);
        let data: std::vec::Vec<u8> = (0..400u32)
            .map(|i| (i.wrapping_mul(2654435761) >> 7) as u8)
            .collect();
        let mut window = Window::new();
        for (index, &b) in data.iter().enumerate() {
            window.update(b, k, k_w);
            assert_eq!(
                window.state(),
                window_eval(&data[..=index], k),
                "at {index}"
            );
        }
    }

    #[test]
    fn block_is_little_endian_then_zeros() {
        assert_eq!(
            block(0x0102_0304_0506_0708),
            [8, 7, 6, 5, 4, 3, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(block(0), [0; 16]);
    }

    #[test]
    fn cut_reads_the_output_big_endian() {
        let mut output = [0xFFu8; 16];
        output[15] = 0;
        assert!(is_cut(&output, 0xFF));
        assert!(!is_cut(&output, 0x1FF));
        output[14] = 0xFE;
        assert!(is_cut(&output, 0x1FF));
        assert!(!is_cut(&output, 0x3FF));
    }
}
