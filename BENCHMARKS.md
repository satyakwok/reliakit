# Benchmarks

reliakit ships a small, **zero-dependency** benchmark harness in the `benches`
crate. It does not pull in criterion or any other framework: each workload is
timed with `std::time` and kept honest with `std::hint::black_box`, so measuring
performance never breaks the project's zero-dependency rule.

## Running

```sh
cargo bench -p reliakit-benches
```

The harness grows its iteration count until a run clears a ~300 ms floor, then
reports nanoseconds per operation and throughput over the working set. Pass a
filter to run only the workloads whose label contains it:

```sh
cargo bench -p reliakit-benches -- json
```

The large JSON workloads parse with `JsonLimits::permissive()`, so the shape of
the document, not a default limit, decides what is measured.

## What is measured

| Workload | What it does |
|---|---|
| `json::parse` | Parse a ~11 KB JSON document (200 records) into a `JsonValue` |
| `json::parse mixed 1MiB` | Parse ~1 MiB of records: nested objects and arrays, escaped and multi-byte strings, numbers, literals |
| `json::parse long strings 1MiB` | Parse 64 strings of 16 KiB each, with rare escapes and multi-byte scalars |
| `json::parse numbers 1MiB` | Parse an array of ~1 MiB of integers, decimals and exponents |
| `json::parse small objects` | Parse 10,000 objects with 10 short keys each |
| `json::parse wide object 50k` | Parse one object with 50,000 distinct keys |
| `json::stream mixed 1MiB` | Pull every event from the mixed document with `Streamer`, decoding nothing |
| `codec::encode_to_vec` | Encode 500 `(u64, String)` records to canonical bytes |
| `codec::decode_from_slice` | Decode those canonical bytes back into the records |
| `codec::encode Vec<u8> 1MiB` | Encode a 1 MiB byte vector |
| `codec::decode Vec<u8> 1MiB` | Decode it back |
| `codec::encode Vec<[u8;32]> 1MiB` | Encode 32,768 arrays of 32 bytes (hashes, keys) |
| `codec::decode Vec<[u8;32]> 1MiB` | Decode them back |
| `codec::encode String 1MiB` | Encode a 1 MiB string, the reference for one bulk copy |
| `codec::decode String 1MiB` | Decode it back, UTF-8 validation included |
| `csv::read_str 1MiB` | Read ~1 MiB of 5-field records (plain, quoted, multi-byte and formula-like cells) with `CsvLimits::permissive()` |
| `csv::records 1MiB` | Read the same text one record at a time with `records_with_limits`, fields borrowed |
| `csv::write 1MiB` | Write the same records with `CsvWriter` |
| `csv::write formula escape 1MiB` | Write them with `with_formula_escape(true)` |

The `operations` bench measures the per-call cost of small, frequent
operations, in batches of 1,000 calls:

| Workload | What it does |
|---|---|
| `primitives::Uuid::parse` | Parse a hyphenated UUID |
| `primitives::Email::try_from` | Validate an email address from `&str` |
| `primitives::Email::try_from (reject)` | Reject an invalid email address |
| `primitives::HttpUrl::try_from` | Validate an HTTP(S) URL from `&str` |
| `ratelimit::try_acquire_one (allow)` | Take one token from a bucket that always has one |
| `ratelimit::try_acquire_one (deny)` | Be denied by an empty bucket |
| `ratelimit::try_acquire 4 tokens` | Take four tokens at once |

```sh
cargo bench -p reliakit-benches --bench operations
```

## Indicative numbers

These are single-run, host-dependent figures from one developer machine; they
are a sanity check, **not** a competitive claim. Run the harness yourself for
numbers that reflect your hardware.

```
json::parse                         372050.1 ns/op        30.2 MiB/s
codec::encode_to_vec                  3604.9 ns/op      3014.2 MiB/s
codec::decode_from_slice             61857.1 ns/op       175.7 MiB/s
codec::encode Vec<u8> 1MiB           41867.2 ns/op     23885.1 MiB/s
codec::decode Vec<u8> 1MiB           64649.4 ns/op     15468.1 MiB/s
codec::encode Vec<[u8;32]> 1MiB      40475.6 ns/op     24706.2 MiB/s
codec::decode Vec<[u8;32]> 1MiB     410286.0 ns/op      2437.3 MiB/s
codec::encode String 1MiB            36415.0 ns/op     27461.2 MiB/s
codec::decode String 1MiB           117174.7 ns/op      8534.3 MiB/s
```

Added later, from a separate run (`reliakit-csv` 1.1, `reliakit-primitives` 1.1,
`reliakit-ratelimit` 1.1). Compare these with each other, not with the figures
above.

```
csv::read_str 1MiB                22694841.1 ns/op        45.2 MiB/s
csv::write 1MiB                    2031803.0 ns/op       505.2 MiB/s
csv::write formula escape 1MiB     3660725.4 ns/op       294.9 MiB/s

primitives::Uuid::parse                   39.1 ns/call
primitives::Email::try_from              124.3 ns/call
primitives::Email::try_from (reject)      75.2 ns/call
primitives::HttpUrl::try_from            103.5 ns/call
ratelimit::try_acquire_one (allow)         8.2 ns/call
ratelimit::try_acquire_one (deny)          4.6 ns/call
ratelimit::try_acquire 4 tokens            8.4 ns/call
```

`reliakit-csv` 1.2 (byte scanner and `records`), three runs on one machine.
Compare these with each other only.

```
csv::read_str 1MiB                 9603190.7 ns/op       106.9 MiB/s
csv::records 1MiB                  3057583.0 ns/op       335.7 MiB/s
csv::read_str 1MiB                 9703803.2 ns/op       105.8 MiB/s
csv::records 1MiB                  2903019.3 ns/op       353.6 MiB/s
csv::read_str 1MiB                 8844812.0 ns/op       116.1 MiB/s
csv::records 1MiB                  3431956.0 ns/op       299.1 MiB/s
```

Byte containers are encoded and decoded in bulk since `reliakit-codec` 1.2.
Before that, on the same host, the four `Vec<u8>` and `Vec<[u8;32]>` workloads
ran at 104.1, 123.5, 104.2 and 87.9 MiB/s.

`reliakit-json` 1.1 parses faster with the same results. Median of three runs,
interleaved with the 1.0 parser on the same busy host, so compare the columns
with each other rather than with the figures above:

| Workload | 1.0 | 1.1 |
|---|---:|---:|
| `json::parse` | 29.0 MiB/s | 58.4 MiB/s |
| `json::parse mixed 1MiB` | 20.5 MiB/s | 29.4 MiB/s |
| `json::parse long strings 1MiB` | 51.7 MiB/s | 162.0 MiB/s |
| `json::parse numbers 1MiB` | 52.6 MiB/s | 55.7 MiB/s |
| `json::parse small objects` | 17.5 MiB/s | 19.6 MiB/s |
| `json::parse wide object 50k` | 10.7 MiB/s | 23.0 MiB/s |
| `json::stream mixed 1MiB` | 43.0 MiB/s | 68.6 MiB/s |

## Why no criterion

criterion is a third-party dependency, and the workspace forbids third-party
crates everywhere, including dev and tooling dependencies (CI enforces this
against `Cargo.lock`). The hand-rolled harness keeps that guarantee. For the
non-runtime cost of depending on reliakit (zero dependencies, no `unsafe`,
`no_std`, compile footprint), see the Footprint section of the root README.
