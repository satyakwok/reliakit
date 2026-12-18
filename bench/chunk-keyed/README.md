# Keyed chunking benchmark

Throughput of `reliakit-chunk`'s keyed mode (Chk-PHTE, IACR ePrint 2025/558,
section 4.2, with AES-128 from the `aes` crate) against its FastCDC mode and the
`fastcdc` crate with and without a seed.

This crate is not part of the reliakit workspace, is never published, and is
not built by CI, because it depends on third-party crates (`aes`, `fastcdc`).
It has its own `[workspace]`, exact version pins and a committed `Cargo.lock`.

## Run

```sh
cd bench/chunk-keyed
cargo test --release        # the AES wrappers match the reference vectors
cargo run --release         # prints the table below
```

The input is 256 MiB of pseudo-random bytes (SplitMix64). Each row is the
median of 7 timed runs after one warm-up, in MB/s (10^6 bytes per second). The
benchmark key is a fixed test value.

Size classes: "avg 16 KiB" is FastCDC `(4096, 16384, 65536)` and keyed
`min 4096, max 65536, bits 14`; "avg 1 MiB" is FastCDC
`(262144, 1048576, 4194304)` and keyed `min 262144, max 4194304, bits 20`. The
keyed mean is about `min + 2^bits`, so the mean chunk lengths are close but not
equal.

## Results

AMD EPYC processor (virtual machine, 6 vCPUs, AES-NI available), Linux 6.8,
rustc 1.100.1, `codegen-units = 1`, 2026-12-15. The machine was shared: load
average 2 to 4 during the run, so take differences under about 10% as noise.

| Sizes | Chunker | MB/s | Chunks | Mean chunk |
|---|---|---:|---:|---:|
| avg 16 KiB | reliakit-chunk FastCDC, default table | 1659 | 13488 | 19901 |
| avg 16 KiB | reliakit-chunk FastCDC, `with_seed` | 1685 | 13467 | 19932 |
| avg 16 KiB | fastcdc 5.0.0 v2020, no seed | 1925 | 13488 | 19901 |
| avg 16 KiB | fastcdc 5.0.0 v2020, with seed | 1875 | 13467 | 19932 |
| avg 16 KiB | reliakit-chunk keyed, AES one block per call | 64 | 13429 | 19989 |
| avg 16 KiB | reliakit-chunk keyed, AES 16 blocks per call | 87 | 13429 | 19989 |
| avg 16 KiB | reliakit-chunk keyed, hash only, no cipher (not secure; for comparison) | 103 | 4096 | 65536 |
| avg 1 MiB | reliakit-chunk FastCDC, default table | 1703 | 204 | 1315860 |
| avg 1 MiB | reliakit-chunk FastCDC, `with_seed` | 1716 | 203 | 1322342 |
| avg 1 MiB | fastcdc 5.0.0 v2020, no seed | 1896 | 204 | 1315860 |
| avg 1 MiB | fastcdc 5.0.0 v2020, with seed | 2017 | 203 | 1322342 |
| avg 1 MiB | reliakit-chunk keyed, AES one block per call | 67 | 210 | 1278264 |
| avg 1 MiB | reliakit-chunk keyed, AES 16 blocks per call | 85 | 210 | 1278264 |
| avg 1 MiB | reliakit-chunk keyed, hash only, no cipher (not secure; for comparison) | 102 | 64 | 4194304 |

## Reading the numbers

- The keyed mode is about 20 times slower than the FastCDC mode here: 85 MB/s
  with batched AES against about 1,700 MB/s. This is the price of a cipher
  call and a modular polynomial hash per byte, where FastCDC does a shift, an
  add and a table lookup.
- Most of the keyed time is the polynomial hash, not AES. The hash alone runs
  at about 100 MB/s. It is serial (each state depends on the previous one) and
  written without branches, so each byte waits for a 64-bit multiply, a
  reduction mod `p` and an addition. With the "hash only" cipher nothing is
  ever a cut, so every chunk is `max` bytes and a larger share of the input is
  hashed than in the AES rows; its rate is an upper bound for the keyed mode.
- Batching 16 blocks per `eval_blocks` call is about 30% faster than one block
  per call on this machine.
- The paper (section 4.3) reports its Chk-PHTE 57% to 104% slower with AES
  than without on an Intel Core i7-1260P. Here AES costs about 20% over the
  hash alone when batched and 50 to 60% one block per call. The two setups
  differ (CPU, field code, driver), so this is not a like-for-like comparison.
- `reliakit-chunk`'s FastCDC mode is 10 to 15% slower than `fastcdc` 5.0.0 on
  this machine, with identical chunks.
