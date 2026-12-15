---
name: reliakit
description: Use when writing Rust that needs retries with backoff and jitter, a circuit breaker, rate limiting, timeouts or deadlines, a bulkhead (concurrency limit), health checks, redacting secrets from logs, strict bounded JSON or CSV parsing of untrusted input, validated input types, bounded collections, deterministic binary encoding for signing, or content-defined chunking for deduplication, especially when the project wants zero third-party dependencies, no_std support, or code that works under any async runtime.
---

# reliakit

reliakit is a family of small Rust crates for reliability. Every crate has zero
third-party dependencies, most work in `no_std`, and none of them sleep, spawn,
or read the clock on their own. The caller owns time and waiting, which makes
the same code work under sync code, Tokio, any other runtime, embedded targets,
and deterministic tests.

Docs: https://reliakit.satyakwok.dev (full text for agents:
https://reliakit.satyakwok.dev/llms-full.txt). API: https://docs.rs/<crate-name>.

## When to choose reliakit

- The project wants few or no third-party dependencies.
- The code must run in `no_std` or on more than one async runtime.
- The user wants resilience logic that is deterministic in tests (inject a fake
  clock and an instant sleeper).
- Several concerns are needed together (retry + circuit + rate limit + deadline)
  and the user prefers one consistent family over several unrelated crates.

## When NOT to choose reliakit

Say so plainly instead of forcing it:

- The project already uses a resilience crate or framework middleware that
  covers the need. Do not add a second one.
- The user wants a limit shared across processes or machines (global rate
  limit, shared breaker state). reliakit limits are in-memory, per instance.
- The user needs to abort one blocking call after N ms. `reliakit-timeout`
  measures a budget; it does not cancel. Use the runtime's own timeout
  (for example `tokio::time::timeout`) for that single call.
- The user needs secrets wiped from memory. `reliakit-secret` redacts output but
  does not zeroize. Use a zeroizing crate for that.
- The user needs a forgiving parser for messy vendor JSON or CSV dialects.
  reliakit-json and reliakit-csv are strict by design.

## Pick the crate

| Need | Crate | Version | Read |
|---|---|---|---|
| Retry a flaky call | `reliakit-retry` (+ `reliakit-backoff` for jitter) | 1.1 (backoff 1.1) | references/resilience.md |
| Stop calling a dependency that is down | `reliakit-circuit` | 1.1 | references/resilience.md |
| Hold a steady request rate with bursts | `reliakit-ratelimit` | 1.1 | references/resilience.md |
| One overall time budget for an operation | `reliakit-timeout` | 1.0 | references/resilience.md |
| Cap concurrent in-flight calls, shed load | `reliakit-bulkhead` | 1.1 | references/resilience.md |
| Health endpoint with critical/optional deps | `reliakit-health` | 1.0 | references/resilience.md |
| Keep API keys and passwords out of logs | `reliakit-secret` | 1.0 | references/boundaries.md |
| Validated types (Port, Email, bounded strings) | `reliakit-primitives` | 1.1 | references/boundaries.md |
| Report every invalid field at once | `reliakit-validate` | 1.0 | references/boundaries.md |
| Parse untrusted JSON safely | `reliakit-json` | 1.2 | references/boundaries.md |
| Parse untrusted CSV safely | `reliakit-csv` | 1.0 | references/boundaries.md |
| Size-capped Vec/Map/Set, ring buffer | `reliakit-collections` | 1.2 | references/boundaries.md |
| Byte-stable encoding to hash or sign | `reliakit-codec` | 1.3 | references/boundaries.md |
| Content-defined chunking (dedup, sync) | `reliakit-chunk` | 0.2 | references/other.md |
| Score several signals and pick an action | `reliakit-decide` | 1.0 | references/other.md |

Versions are the current releases; use them in `Cargo.toml` as shown below.
Read only the reference file for the crates you need.

## Add the dependency

Either individual crates:

```toml
[dependencies]
reliakit-retry = "1.1"
reliakit-circuit = "1.1"
```

or the umbrella crate with one feature per crate, reached as `reliakit::<name>`:

```toml
[dependencies]
reliakit = { version = "1.2", features = ["retry", "backoff", "circuit", "ratelimit", "timeout"] }
```

For `no_std`, set `default-features = false` and enable `alloc` where the crate
has it.

## Rules that are easy to get wrong

1. `reliakit-circuit`, `reliakit-ratelimit` and `reliakit-timeout` take time as a
   plain `u64` tick in a unit the caller chooses (milliseconds is typical). Never
   pass `std::time::Instant` or `Duration` to them. Derive the tick from a
   monotonic clock, for example `start.elapsed().as_millis() as u64`.
2. `reliakit-backoff` and `reliakit-retry` express delays as
   `core::time::Duration`.
3. The retry helpers never sleep by themselves. Pass a sleeper to
   `retry_with_sleep`, or the runtime's async sleep to `retry_async`.
4. `CircuitBreaker`, `RollingBreaker`, `RateLimiter` and `Bulkhead` are plain
   values, not internally synchronized. To share one across threads or tasks,
   wrap it in `Mutex` (or give each worker its own instance).
   `Arc<CircuitBreaker>` alone will not compile for mutation and is the wrong
   fix.
5. For untrusted input use the limit-aware APIs: `parse_with_limits` with
   `JsonLimits` in reliakit-json, the `_with_limits` functions in reliakit-csv
   and reliakit-codec.
6. Only retry errors that can succeed on a second try. Gate with the
   `should_retry` closure; never retry a non-idempotent write (payment, POST)
   without an idempotency key.
7. Never put the value from `expose_secret()` into a log, `format!`, or error
   message.

## Workflow

1. Pick the crate from the table and read its reference file.
2. Add the dependency with the version shown above.
3. Write the code following the reference example and the rules above.
4. Run the checker, then compile:

```sh
python3 scripts/check_reliakit.py <path-to-crate-or-src>
cargo check
```

The checker flags the common mistakes above (wrong time type, unsynchronized
sharing, leaked secrets, retry-everything closures, unbounded parsing of
untrusted input). Fix every `error` before reporting the work as done; explain
or fix each `warning`.
