//! The demos of the landing page, run by the real crates in WebAssembly.
//!
//! Every export takes and returns plain numbers, so no binding generator and
//! no shared memory is needed. Each call replays the timeline from 0.
//!
//! The exports are found by name, so they need `#[unsafe(no_mangle)]`, which
//! the `unsafe_code` lint counts as unsafe. The crate denies `unsafe_code` and
//! each export expects that one lint, so anything else unsafe fails to build.

#![deny(unsafe_code)]

use core::time::Duration;
use reliakit_circuit::{CircuitBreaker, State};
use reliakit_ratelimit::RateLimiter;
use reliakit_retry::{Backoff, RetryPolicy, retry_with_sleep};
use reliakit_secret::Secret;
use std::cell::{Cell, RefCell};

/// Time between two calls, in ms.
const STEP: u64 = 100;

/// Bits 0-1: 0 ok, 1 failed, 2 rejected. Bit 2: a HalfOpen probe.
/// Bits 4-5: state afterwards, 0 Closed, 1 Open, 2 HalfOpen.
#[expect(unsafe_code, reason = "exported by name to JavaScript")]
#[unsafe(no_mangle)]
pub extern "C" fn circuit(threshold: u32, cooldown: u32, call: u32) -> u32 {
    let mut cb = CircuitBreaker::new(threshold, u64::from(cooldown));
    let mut out = 0;
    for i in 0..=u64::from(call) {
        let now = i * STEP;
        let allowed = cb.allow(now);
        let probe = cb.state() == State::HalfOpen;
        let kind = if !allowed {
            2
        } else if (150..850).contains(&now) {
            cb.on_failure(now);
            1
        } else {
            cb.on_success();
            0
        };
        let state = match cb.state() {
            State::Closed => 0,
            State::Open => 1,
            State::HalfOpen => 2,
        };
        out = kind | u32::from(probe) << 2 | state << 4;
    }
    out
}

/// Bit 0: allowed. Bits 1-7: tokens left. Bits 8 and up: retry_after in ms.
#[expect(unsafe_code, reason = "exported by name to JavaScript")]
#[unsafe(no_mangle)]
pub extern "C" fn limiter(capacity: u32, interval: u32, call: u32) -> u32 {
    let mut rl = RateLimiter::new(u64::from(capacity), 1, u64::from(interval));
    let mut out = 0;
    for i in 0..=u64::from(call) {
        let now = i * STEP;
        let allowed = rl.try_acquire_one(now);
        let left = rl.available(now) as u32;
        let wait = rl.retry_after(now, 1).unwrap_or(0) as u32;
        out = u32::from(allowed) | left << 1 | wait << 8;
    }
    out
}

/// `kind`: 0 constant, 1 fibonacci, 2 exponential. Bits 0-23: when the attempt
/// starts, in ms. Bit 24: it worked. `u32::MAX`: there is no such attempt.
#[expect(unsafe_code, reason = "exported by name to JavaScript")]
#[unsafe(no_mangle)]
pub extern "C" fn retry_attempt(kind: u32, attempt: u32) -> u32 {
    let ms = Duration::from_millis(100);
    let backoff = match kind {
        0 => Backoff::constant(ms),
        1 => Backoff::fibonacci(ms),
        _ => Backoff::exponential(ms, 2),
    };
    let Some(policy) = RetryPolicy::new(5, backoff) else {
        return u32::MAX;
    };
    let now = Cell::new(0u32);
    let log = RefCell::new(Vec::new());
    let _ = retry_with_sleep(
        &policy,
        || {
            let ok = now.get() >= 600;
            log.borrow_mut().push(now.get() | u32::from(ok) << 24);
            if ok { Ok(()) } else { Err(()) }
        },
        |_| true,
        |d| now.set(now.get() + d.as_millis() as u32),
    );
    log.borrow()
        .get(attempt as usize)
        .copied()
        .unwrap_or(u32::MAX)
}

/// Byte `index` of what `{}` prints for the key, or 0 after the end.
#[expect(unsafe_code, reason = "exported by name to JavaScript")]
#[unsafe(no_mangle)]
pub extern "C" fn log_byte(wrapped: u32, index: u32) -> u32 {
    let key = "demo-key-1234";
    let line = if wrapped == 0 {
        key.to_string()
    } else {
        Secret::new(key).to_string()
    };
    line.as_bytes()
        .get(index as usize)
        .copied()
        .map_or(0, u32::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 15 calls of a circuit timeline as `result`, `p` for a HalfOpen
    /// probe, and the state afterwards.
    fn circuit_line(threshold: u32, cooldown: u32) -> String {
        (0..15)
            .map(|n| {
                let r = circuit(threshold, cooldown, n);
                let kind = ["ok", "F", "-"][(r & 3) as usize];
                let probe = if r & 4 != 0 { "p" } else { "" };
                let state = ["C", "O", "H"][(r >> 4 & 3) as usize];
                format!("{kind}{probe}{state}")
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The 15 calls of a limiter timeline as `allowed/left/retry_after`.
    fn limiter_line(capacity: u32, interval: u32) -> String {
        (0..15)
            .map(|n| {
                let r = limiter(capacity, interval, n);
                format!("{}/{}/{}", r & 1, r >> 1 & 127, r >> 8)
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Every attempt of a retry run as `ok@start` or `F@start`.
    fn retry_line(kind: u32) -> String {
        (0..)
            .map(|a| retry_attempt(kind, a))
            .take_while(|&r| r != u32::MAX)
            .map(|r| {
                let ok = if r >> 24 & 1 == 1 { "ok" } else { "F" };
                format!("{ok}@{}", r & 0xFF_FFFF)
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn log_line(wrapped: u32) -> String {
        (0..)
            .map(|i| log_byte(wrapped, i))
            .take_while(|&b| b != 0)
            .map(|b| char::from(b as u8))
            .collect()
    }

    // The service fails from 150 to 850 ms. Three failures (200, 300, 400)
    // open the breaker; it refuses calls until 400 + 500, then one probe at
    // 900 succeeds and closes it.
    #[test]
    fn circuit_opens_after_threshold_and_closes_after_a_probe() {
        assert_eq!(
            circuit_line(3, 500),
            "okC okC FC FC FO -O -O -O -O okpC okC okC okC okC okC"
        );
    }

    // With a threshold of 1 every probe inside the outage fails and opens it
    // again, until the probe at 1000 ms.
    #[test]
    fn circuit_failed_probes_reopen() {
        assert_eq!(
            circuit_line(1, 200),
            "okC okC FO -O FpO -O FpO -O FpO -O okpC okC okC okC okC"
        );
        assert_eq!(
            circuit_line(5, 800),
            "okC okC FC FC FC FC FO -O -O -O -O -O -O -O okpC"
        );
    }

    // One token every 200 ms into a bucket of 3, one request every 100 ms.
    #[test]
    fn limiter_spends_and_refills_tokens() {
        assert_eq!(
            limiter_line(3, 200),
            "1/2/0 1/1/0 1/1/0 1/0/100 1/0/200 0/0/100 1/0/200 0/0/100 1/0/200 0/0/100 1/0/200 0/0/100 1/0/200 0/0/100 1/0/200"
        );
        assert_eq!(
            limiter_line(1, 400),
            "1/0/400 0/0/300 0/0/200 0/0/100 1/0/400 0/0/300 0/0/200 0/0/100 1/0/400 0/0/300 0/0/200 0/0/100 1/0/400 0/0/300 0/0/200"
        );
    }

    // The operation works from 600 ms on, with 5 attempts and 100 ms steps.
    #[test]
    fn retry_waits_by_backoff_kind() {
        assert_eq!(retry_line(0), "F@0 F@100 F@200 F@300 F@400");
        assert_eq!(retry_line(1), "F@0 F@100 F@200 F@400 ok@700");
        assert_eq!(retry_line(2), "F@0 F@100 F@300 ok@700");
    }

    #[test]
    fn secret_is_redacted_when_printed() {
        assert_eq!(log_line(0), "demo-key-1234");
        assert_eq!(log_line(1), "[REDACTED]");
        assert_eq!(log_byte(1, 1000), 0);
    }
}
