//! Prints a Markdown table of chunking throughput in MB/s (10^6 bytes per
//! second). Run with `cargo run --release`.

use std::hint::black_box;
use std::time::Instant;

use chunk_keyed_bench::{SEED, SIZES, fastcdc_crate, keyed, keys, random_data, reliakit_fastcdc};
use reliakit_chunk::GearTable;

const LEN: usize = 256 * 1024 * 1024;
const RUNS: usize = 7;

/// A named chunker run that returns the chunk count.
type Row<'a> = (&'static str, Box<dyn FnMut() -> usize + 'a>);

/// Median MB/s over `RUNS` runs after one warm-up, and the chunk count.
fn measure(mut run: impl FnMut() -> usize) -> (f64, usize) {
    let count = run();
    let mut rates: Vec<f64> = (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            black_box(run());
            LEN as f64 / start.elapsed().as_secs_f64() / 1e6
        })
        .collect();
    rates.sort_by(f64::total_cmp);
    (rates[RUNS / 2], count)
}

fn main() {
    let data = random_data(LEN);
    let seeded = GearTable::with_seed(SEED);
    println!(
        "Input: {} MiB of pseudo-random bytes, median of {RUNS} runs.\n",
        LEN >> 20
    );
    println!("| Sizes | Chunker | MB/s | Chunks | Mean chunk |");
    println!("|---|---|---:|---:|---:|");
    for sizes in SIZES {
        let (single, batch, hash_only) = keys(sizes);
        let rows: [Row<'_>; 7] = [
            (
                "reliakit-chunk FastCDC, default table",
                Box::new(|| reliakit_fastcdc(black_box(&data), sizes, &GearTable::DEFAULT)),
            ),
            (
                "reliakit-chunk FastCDC, `with_seed`",
                Box::new(|| reliakit_fastcdc(black_box(&data), sizes, &seeded)),
            ),
            (
                "fastcdc 5.0.0 v2020, no seed",
                Box::new(|| fastcdc_crate(black_box(&data), sizes, 0)),
            ),
            (
                "fastcdc 5.0.0 v2020, with seed",
                Box::new(|| fastcdc_crate(black_box(&data), sizes, SEED)),
            ),
            (
                "reliakit-chunk keyed, AES one block per call",
                Box::new(|| keyed(black_box(&data), &single)),
            ),
            (
                "reliakit-chunk keyed, AES 16 blocks per call",
                Box::new(|| keyed(black_box(&data), &batch)),
            ),
            (
                "reliakit-chunk keyed, hash only, no cipher (not secure; for comparison)",
                Box::new(|| keyed(black_box(&data), &hash_only)),
            ),
        ];
        for (name, mut run) in rows {
            let (rate, count) = measure(&mut run);
            println!(
                "| {} | {name} | {rate:.0} | {count} | {} |",
                sizes.name,
                LEN / count
            );
        }
    }
}
