# Resilience crates

retry, backoff, circuit, ratelimit, timeout, bulkhead, health.

All of them are clock-agnostic. Keep one monotonic millisecond tick and pass it
in:

```rust
use std::time::Instant;

fn main() {
    let start = Instant::now();
    let now: u64 = start.elapsed().as_millis() as u64; // pass this `now`
    let _ = now;
}
```

## Retry with backoff and jitter (sync)

`reliakit-retry` runs the loop and decides whether to retry; you supply the
sleeper. Apply jitter inside the sleeper with `reliakit-backoff`. The jitter
functions take caller-supplied randomness (`u32`), so the crate needs no RNG
dependency.

```rust
use core::time::Duration;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;

use reliakit_backoff::full_jitter;
use reliakit_retry::{Backoff, RetryError, RetryPolicy, retry_with_sleep};

#[derive(Debug)]
enum ApiError {
    Temporary, // worth retrying (timeout, 503, connection reset)
    Fatal,     // retrying will not help (400, 404, auth failure)
}

/// A random u32 from std only. Use your project's RNG if it has one.
fn rand_u32() -> u32 {
    RandomState::new().hash_one(std::time::Instant::now()) as u32
}

fn main() {
    // Up to 5 attempts; 50ms base, doubling, capped at 1s.
    let policy = RetryPolicy::new(
        5,
        Backoff::exponential(Duration::from_millis(50), 2).with_max_delay(Duration::from_secs(1)),
    )
    .expect("max_attempts is non-zero");

    let mut attempt = 0;
    let result: Result<&str, RetryError<ApiError>> = retry_with_sleep(
        &policy,
        || {
            attempt += 1;
            if attempt < 3 { Err(ApiError::Temporary) } else { Ok("payload") }
        },
        |error| matches!(error, ApiError::Temporary), // never retry Fatal
        |delay| std::thread::sleep(full_jitter(delay, rand_u32())),
    );

    match result {
        Ok(body) => println!("ok: {body}"),
        Err(err) => println!("gave up after {} attempt(s): {:?}", err.attempts(), err.last_error()),
    }
}
```

`equal_jitter(delay, rand)` keeps at least half the delay; `full_jitter` spreads
clients the most. Use jitter whenever many clients may retry at the same time.

## Retry under an async runtime

`retry_async` awaits the sleep future you give it. With Tokio:

```rust
use core::time::Duration;
use reliakit_retry::{Backoff, RetryError, RetryPolicy, retry_async};

#[tokio::main]
async fn main() {
    let policy = RetryPolicy::new(4, Backoff::exponential(Duration::from_millis(100), 2))
        .expect("max_attempts is non-zero");

    let mut attempt = 0u32;
    let result: Result<u32, RetryError<&str>> = retry_async(
        &policy,
        || {
            attempt += 1;
            let outcome = if attempt < 3 { Err("temporary") } else { Ok(200) };
            async move { outcome }
        },
        |error| *error == "temporary",
        tokio::time::sleep, // any fn(Duration) -> impl Future<Output = ()>
    )
    .await;

    println!("{result:?}");
}
```

For logging or metrics per retry, use `retry_with_sleep_observed` or
`retry_async_observed`; the extra closure gets the failed attempt number, the
delay, and the error.

Retry limits attempts, not wall-clock time. Pair it with a `Deadline` (below)
when the caller has a time budget.

## Circuit breaker

Check `allow(now)` before calling; report the outcome after.

```rust
use reliakit_circuit::{CircuitBreaker, State};

fn call_dependency(attempt: u32) -> Result<(), &'static str> {
    if attempt < 5 { Err("upstream 503") } else { Ok(()) }
}

fn main() {
    // Trip after 3 consecutive failures; stay open for 500ms before probing.
    let mut breaker = CircuitBreaker::new(3, 500);
    let mut now: u64 = 0; // monotonic clock, in milliseconds

    for attempt in 0..12u32 {
        if !breaker.allow(now) {
            // Open: reject fast, do not call.
            now += 120;
            continue;
        }
        match call_dependency(attempt) {
            Ok(()) => breaker.on_success(),
            Err(_) => breaker.on_failure(now),
        }
        now += 120;
    }

    assert_eq!(breaker.state(), State::Closed);
}
```

Mistakes to avoid: calling the dependency before `allow`, forgetting
`on_success`/`on_failure`, using the breaker as a retry loop (pair it with
`reliakit-retry` instead). Always give callers a fallback or clear error while
the breaker is open.

## Rate limiter (token bucket)

```rust
use reliakit_ratelimit::RateLimiter;

fn main() {
    // Burst up to 5, refill 1 token every 200ms (about 5 requests/second).
    let mut limiter = RateLimiter::try_new(5, 1, 200).expect("arguments are non-zero");
    let now: u64 = 0; // monotonic milliseconds

    if limiter.try_acquire_one(now) {
        // allowed: do the work
    } else {
        // throttled: wait exactly this long, then try again (no busy loop)
        let wait_ms = limiter.retry_after(now, 1).unwrap_or(0);
        let _ = wait_ms;
    }
}
```

Build it with `RateLimiter::try_new`, which returns a `RateLimiterError` when
the capacity, refill amount or refill interval is zero, for example when the
values come from config. `RateLimiter::new` silently turns a zero into `1`.

A rate limiter shapes traffic; it is not authentication or abuse prevention, and
it does not coordinate across processes. To cap in-flight concurrency instead of
rate, use the bulkhead.

## Deadline for a whole operation

```rust
use reliakit_timeout::{Deadline, Timeout};

fn main() {
    let deadline: Deadline = Timeout::new(1_000).start(0); // 1s budget from now=0

    let mut now: u64 = 0;
    let step = 250;
    loop {
        match deadline.check(now) {
            None => break, // budget spent: stop and report a timeout
            Some(_remaining_ms) => {
                let wait = deadline.clamp(now, step); // never wait past the deadline
                let _ = wait; // sleep or await `wait`, then do the next step
                now += step;
            }
        }
    }
}
```

A `Deadline` tells you to stop; it does not interrupt a running call. Check it
between steps.

## Bulkhead (concurrency limit with load shedding)

```rust
use reliakit_bulkhead::Bulkhead;

fn main() {
    let mut bulkhead = Bulkhead::new(3); // at most 3 concurrent calls

    if bulkhead.try_acquire_one() {
        // admitted: do the work, then always release
        bulkhead.release(1);
    } else {
        // full: fail fast instead of queueing forever
        eprintln!("bulkhead full, rejecting");
    }
}
```

Always release on every path (success, error, early return).

## Sharing a breaker or limiter across threads

These are plain values. Wrap them in a `Mutex`, keep the lock short, and do not
hold it during the network call.

```rust
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use reliakit_circuit::CircuitBreaker;

fn main() {
    let start = Instant::now();
    let breaker = Arc::new(Mutex::new(CircuitBreaker::new(5, 1_000)));

    let handles: Vec<_> = (0..4)
        .map(|_| {
            let breaker = Arc::clone(&breaker);
            thread::spawn(move || {
                let now = start.elapsed().as_millis() as u64;
                let allowed = breaker.lock().unwrap().allow(now); // lock released here
                if !allowed {
                    return;
                }
                let ok = true; // make the real call here, without holding the lock
                let now = start.elapsed().as_millis() as u64;
                let mut b = breaker.lock().unwrap();
                if ok { b.on_success() } else { b.on_failure(now) }
            })
        })
        .collect();

    for handle in handles {
        handle.join().unwrap();
    }
}
```

## Health endpoint

```rust
use reliakit_health::{Health, HealthReport};

fn main() {
    let report = HealthReport::new()
        .critical("database", Health::Healthy)
        .critical("queue", Health::Degraded)
        .detail("redelivery backlog")
        .optional("cache", Health::Unhealthy) // optional: degrades, does not fail
        .detail("primary node unreachable");

    let overall = report.overall();
    let code = if overall.is_operational() { 200 } else { 503 };
    println!("HTTP {code} (overall: {overall})");
}
```

The crate reports; it never runs probes or restarts anything.

## Combining all of them

Order inside one attempt: deadline check, rate limiter token, breaker `allow`,
then the call, then `on_success`/`on_failure`. The retry loop wraps the attempt,
and `should_retry` returns `false` once the deadline has expired. A full working
version is in the reliakit repository:
`crates/reliakit/examples/resilient_client.rs`
(https://github.com/satyakwok/reliakit/blob/main/crates/reliakit/examples/resilient_client.rs).
