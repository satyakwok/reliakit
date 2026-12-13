# For AI agents

This page is for coding assistants and other tools that write code against
reliakit. The six rules below are the same ones published in the repository's
[`context7.json`](https://github.com/satyakwok/reliakit/blob/main/context7.json).

## Rules

1. reliakit-circuit, reliakit-ratelimit and reliakit-timeout take time as a plain u64 tick in a unit the caller chooses (milliseconds is typical). Do not pass std::time::Instant or Duration to them.
2. reliakit-backoff and reliakit-retry express delays as core::time::Duration.
3. The retry helpers never sleep by themselves. Pass your own sleep function to retry_with_sleep, or your runtime's async sleep to retry_async.
4. CircuitBreaker and RateLimiter are plain values and are not internally synchronized. Wrap them in your own lock to share them across threads or tasks.
5. For untrusted input, use the limit-aware APIs: JsonLimits in reliakit-json, the _with_limits functions in reliakit-csv and reliakit-codec.
6. For no_std, set default-features = false and enable the alloc feature where the crate has one.

## Agent skill

The repository ships an agent skill in
[`skills/reliakit`](https://github.com/satyakwok/reliakit/tree/main/skills/reliakit):
which crate to pick, tested examples, and a checker for common mistakes.
Install it with:

```sh
npx skills add satyakwok/reliakit
```

## Machine-readable entry points

- [`llms.txt`](llms.txt): a short index of this site with one line per page.
- [`llms-full.txt`](llms-full.txt): every page of this site as one Markdown file.
- API reference for each crate: `https://docs.rs/<crate>`, for example
  [docs.rs/reliakit-retry](https://docs.rs/reliakit-retry).
