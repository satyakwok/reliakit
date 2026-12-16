//! Per-call cost of small, frequent operations: parsing validated primitives
//! from `reliakit-primitives` and taking tokens from `reliakit-ratelimit`.
//!
//! Same zero-dependency approach as `serialization.rs`. Each timed operation
//! runs a batch of calls, and the result is reported per call. Numbers are
//! indicative and host-dependent.
//!
//! ```sh
//! cargo bench -p reliakit-benches --bench operations
//! ```

use std::hint::black_box;
use std::time::{Duration, Instant};

use reliakit_primitives::{Email, HttpUrl, Uuid};
use reliakit_ratelimit::RateLimiter;

/// Calls per timed operation.
const BATCH: u64 = 1_000;

/// Runs `op` (one batch of `BATCH` calls) until the run takes at least ~300ms,
/// then reports the time per call.
fn bench(label: &str, mut op: impl FnMut()) {
    if !selected(label) {
        return;
    }
    let mut iters: u64 = 1;
    loop {
        let start = Instant::now();
        for _ in 0..iters {
            op();
        }
        let elapsed = start.elapsed();
        if elapsed >= Duration::from_millis(300) || iters >= 1 << 30 {
            let ns = elapsed.as_secs_f64() * 1e9 / (iters * BATCH) as f64;
            println!("{label:<36} {ns:>9.1} ns/call");
            return;
        }
        iters *= 2;
    }
}

/// `cargo bench -p reliakit-benches --bench operations -- <filter>` runs only
/// the workloads whose label contains `<filter>`.
fn selected(label: &str) -> bool {
    std::env::args()
        .skip(1)
        .find(|arg| !arg.starts_with('-'))
        .is_none_or(|filter| label.contains(&filter))
}

/// `BATCH` inputs, cycled from `samples`.
fn inputs(samples: &[&str]) -> Vec<String> {
    (0..BATCH as usize)
        .map(|i| samples[i % samples.len()].to_owned())
        .collect()
}

fn primitives() {
    let uuids = inputs(&[
        "67e55044-10b1-426f-9247-bb680e5fe0c8",
        "00000000-0000-0000-0000-000000000000",
        "F47AC10B-58CC-4372-A567-0E02B2C3D479",
    ]);
    bench("primitives::Uuid::parse", || {
        for s in &uuids {
            black_box(Uuid::parse(black_box(s)).unwrap());
        }
    });

    let emails = inputs(&[
        "ada@example.com",
        "first.last+tag@mail.example.co.id",
        "ops@reliakit.dev",
    ]);
    bench("primitives::Email::try_from", || {
        for s in &emails {
            black_box(Email::try_from(black_box(s.as_str())).unwrap());
        }
    });

    let bad_emails = inputs(&["no-at-sign.example.com", "two@@example.com", "trailing@"]);
    bench("primitives::Email::try_from (reject)", || {
        for s in &bad_emails {
            black_box(Email::try_from(black_box(s.as_str())).unwrap_err());
        }
    });

    let urls = inputs(&[
        "https://example.com/",
        "https://api.example.com:8443/v1/items?limit=10",
        "http://localhost:8080/health",
    ]);
    bench("primitives::HttpUrl::try_from", || {
        for s in &urls {
            black_box(HttpUrl::try_from(black_box(s.as_str())).unwrap());
        }
    });
}

fn ratelimit() {
    // Enough tokens and refill that every call is allowed.
    let mut limiter = RateLimiter::new(1_000_000, 1_000, 1);
    let mut now = 0u64;
    bench("ratelimit::try_acquire_one (allow)", || {
        for _ in 0..BATCH {
            now += 1;
            black_box(limiter.try_acquire_one(black_box(now)));
        }
    });

    // An empty bucket at a fixed time: every call is denied.
    let mut empty = RateLimiter::new(1, 1, u64::MAX);
    assert!(empty.try_acquire_one(0));
    bench("ratelimit::try_acquire_one (deny)", || {
        for _ in 0..BATCH {
            black_box(empty.try_acquire_one(black_box(0)));
        }
    });

    let mut limiter = RateLimiter::new(1_000_000, 4_000, 1);
    let mut now = 0u64;
    bench("ratelimit::try_acquire 4 tokens", || {
        for _ in 0..BATCH {
            now += 1;
            black_box(limiter.try_acquire(black_box(now), 4));
        }
    });
}

fn main() {
    println!("reliakit operation benchmarks (zero-dependency harness)\n");
    primitives();
    ratelimit();
}
