# Summary

[Introduction](introduction.md)

# Crates

- [reliakit](crates/reliakit.md)
- [reliakit-primitives](crates/reliakit-primitives.md)
- [reliakit-secret](crates/reliakit-secret.md)
- [reliakit-validate](crates/reliakit-validate.md)
- [reliakit-collections](crates/reliakit-collections.md)
- [reliakit-codec](crates/reliakit-codec.md)
- [reliakit-json](crates/reliakit-json.md)
- [reliakit-csv](crates/reliakit-csv.md)
- [reliakit-chunk](crates/reliakit-chunk.md)
- [reliakit-backoff](crates/reliakit-backoff.md)
- [reliakit-retry](crates/reliakit-retry.md)
- [reliakit-bulkhead](crates/reliakit-bulkhead.md)
- [reliakit-health](crates/reliakit-health.md)
- [reliakit-circuit](crates/reliakit-circuit.md)
- [reliakit-ratelimit](crates/reliakit-ratelimit.md)
- [reliakit-timeout](crates/reliakit-timeout.md)
- [reliakit-core](crates/reliakit-core.md)
- [reliakit-derive](crates/reliakit-derive.md)
- [reliakit-decide](crates/reliakit-decide.md)

# Cookbook

- [Cookbook](cookbook/index.md)
  - [Validate input at the boundary](cookbook/validate-input-at-the-boundary.md)
  - [Redact secrets in logs](cookbook/redact-secrets-in-logs.md)
  - [Retry with backoff](cookbook/retry-with-backoff.md)
  - [Rate-limit a worker](cookbook/rate-limit-a-worker.md)
  - [Deterministic encode/decode for signing](cookbook/deterministic-codec-for-signing.md)
  - [Circuit breaker for a flaky service](cookbook/circuit-breaker-for-flaky-service.md)
  - [Bound an operation with a deadline](cookbook/timeout-operation.md)
  - [Strict JSON at the boundary](cookbook/strict-json-boundary.md)
  - [CSV import with limits](cookbook/csv-import-with-limits.md)
  - [Limit concurrency with a bulkhead](cookbook/limit-concurrency-with-a-bulkhead.md)
  - [Aggregate checks for a health endpoint](cookbook/health-check-endpoint.md)
  - [Make a graded, explainable decision](cookbook/graded-explainable-decision.md)
  - [Chunk data for deduplication](cookbook/chunk-data-for-deduplication.md)
  - [Bound a buffer so it cannot grow without limit](cookbook/bound-a-buffer.md)

# For tools

- [For AI agents](ai-agents.md)
