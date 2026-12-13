//! Scaling benchmarks for the bounded map and set in `reliakit-collections`.
//!
//! Compares the `PartialEq` types (`BoundedSet`, `BoundedMap`: `O(n²)`
//! construction, `O(n)` lookup) with the `Ord` types (`BoundedOrdSet`,
//! `BoundedOrdMap`: `O(n log n)` construction, `O(log n)` lookup) at 1,000,
//! 10,000, and 100,000 elements. Same zero-dependency approach as
//! `serialization.rs`; numbers are indicative and host-dependent.
//!
//! ```sh
//! cargo bench -p reliakit-benches --bench collections
//! ```

use std::hint::black_box;
use std::time::{Duration, Instant};

use reliakit_collections::{BoundedMap, BoundedOrdMap, BoundedOrdSet, BoundedSet};

/// Largest size measured, and the `MAX` bound of every collection here.
const MAX: usize = 100_000;

/// Lookups per timed operation in the lookup workloads.
const LOOKUPS: usize = 1_000;

/// Runs `op` until the run takes at least ~300ms, then reports the time per
/// operation. Unlike `serialization.rs` it starts from one iteration, since a
/// single quadratic construction at 100,000 elements takes seconds.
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
            let ns = elapsed.as_secs_f64() * 1e9 / iters as f64;
            println!("{label:<44} {:>14}", format_ns(ns));
            return;
        }
        iters *= 2;
    }
}

fn format_ns(ns: f64) -> String {
    if ns >= 1e9 {
        format!("{:.2} s", ns / 1e9)
    } else if ns >= 1e6 {
        format!("{:.2} ms", ns / 1e6)
    } else if ns >= 1e3 {
        format!("{:.2} µs", ns / 1e3)
    } else {
        format!("{ns:.1} ns")
    }
}

/// `cargo bench -p reliakit-benches --bench collections -- <filter>` runs only
/// the workloads whose label contains `<filter>`.
fn selected(label: &str) -> bool {
    std::env::args()
        .skip(1)
        .find(|arg| !arg.starts_with('-'))
        .is_none_or(|filter| label.contains(&filter))
}

/// `n` distinct keys in scrambled order: multiplying by an odd constant is a
/// bijection on `u64`, so no two keys collide and the order is not sorted.
fn keys(n: usize) -> Vec<u64> {
    (0..n as u64)
        .map(|i| i.wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .collect()
}

/// `LOOKUPS` keys spread over the whole map, all present.
fn probes(keys: &[u64]) -> Vec<u64> {
    (0..LOOKUPS).map(|i| keys[i * 7_919 % keys.len()]).collect()
}

fn main() {
    println!("reliakit-collections benchmarks (zero-dependency harness)\n");
    for n in [1_000, 10_000, 100_000] {
        let keys = keys(n);
        let entries: Vec<(u64, u64)> = keys.iter().map(|&k| (k, k)).collect();
        let probes = probes(&keys);

        // Construction: duplicate checking over `n` elements. The input clone
        // is timed too, in both, and is small next to the check.
        bench(&format!("BoundedSet::new {n}"), || {
            black_box(BoundedSet::<u64, 0, MAX>::new(black_box(keys.clone())).unwrap());
        });
        bench(&format!("BoundedOrdSet::new {n}"), || {
            black_box(BoundedOrdSet::<u64, 0, MAX>::new(black_box(keys.clone())).unwrap());
        });
        bench(&format!("BoundedMap::new {n}"), || {
            black_box(BoundedMap::<u64, u64, 0, MAX>::new(black_box(entries.clone())).unwrap());
        });
        bench(&format!("BoundedOrdMap::new {n}"), || {
            black_box(BoundedOrdMap::<u64, u64, 0, MAX>::new(black_box(entries.clone())).unwrap());
        });

        // Lookup: `LOOKUPS` hits per operation.
        let set = BoundedSet::<u64, 0, MAX>::new(keys.clone()).unwrap();
        let ord_set = BoundedOrdSet::<u64, 0, MAX>::new(keys.clone()).unwrap();
        let map = BoundedMap::<u64, u64, 0, MAX>::new(entries.clone()).unwrap();
        let ord_map = BoundedOrdMap::<u64, u64, 0, MAX>::new(entries.clone()).unwrap();
        bench(&format!("BoundedSet::contains x{LOOKUPS} {n}"), || {
            for key in &probes {
                assert!(set.contains(black_box(key)));
            }
        });
        bench(&format!("BoundedOrdSet::contains x{LOOKUPS} {n}"), || {
            for key in &probes {
                assert!(ord_set.contains(black_box(key)));
            }
        });
        bench(&format!("BoundedMap::get x{LOOKUPS} {n}"), || {
            for key in &probes {
                black_box(map.get(black_box(key)).unwrap());
            }
        });
        bench(&format!("BoundedOrdMap::get x{LOOKUPS} {n}"), || {
            for key in &probes {
                black_box(ord_map.get(black_box(key)).unwrap());
            }
        });
    }
}
