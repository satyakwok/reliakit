//! Throughput benchmarks for reliakit's serialization crates.
//!
//! There is no third-party benchmark framework here: each workload is timed with
//! [`std::time`] and kept honest with [`std::hint::black_box`], so the benchmark
//! itself stays within the zero-dependency rule. Numbers are indicative
//! (single-run, host-dependent), not a competitive claim.
//!
//! ```sh
//! cargo bench -p reliakit-benches
//! ```

use std::hint::black_box;
use std::time::{Duration, Instant};

use reliakit_codec::{decode_from_slice, encode_to_vec};
use reliakit_csv::{CsvLimits, CsvWriter, read_str_with_limits, records_with_limits};
use reliakit_json::{JsonEvent, JsonLimits, Streamer, parse, parse_with_limits};

/// Run `op` for at least ~300ms, then report nanoseconds per operation and
/// throughput over a `payload`-byte working set. The iteration count grows until
/// the measured run clears the time floor, which keeps short and long workloads
/// comparable without a fixed, guessed iteration count.
fn bench(label: &str, payload: usize, mut op: impl FnMut()) {
    if !selected(label) {
        return;
    }
    let mut iters: u64 = 32;
    loop {
        let start = Instant::now();
        for _ in 0..iters {
            op();
        }
        let elapsed = start.elapsed();
        if elapsed >= Duration::from_millis(300) || iters >= 1 << 30 {
            let ns = elapsed.as_secs_f64() * 1e9 / iters as f64;
            let mib = (payload as f64 * iters as f64) / (1024.0 * 1024.0) / elapsed.as_secs_f64();
            println!("{label:<32} {ns:>11.1} ns/op   {mib:>9.1} MiB/s");
            return;
        }
        iters *= 2;
    }
}

fn json_payload(records: usize) -> String {
    let mut s = String::from("{\"items\":[");
    for i in 0..records {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!(
            "{{\"id\":{i},\"name\":\"service-{i}\",\"active\":{},\"score\":{i}.5}}",
            i % 2 == 0
        ));
    }
    s.push_str("]}");
    s
}

/// `cargo bench -p reliakit-benches -- <filter>` runs only the workloads
/// whose label contains `<filter>`.
fn selected(label: &str) -> bool {
    std::env::args()
        .skip(1)
        .find(|arg| !arg.starts_with('-'))
        .is_none_or(|filter| label.contains(&filter))
}

/// Deterministic xorshift for the JSON documents below.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Appends words until `s` reaches `len` bytes: mostly ASCII, some
/// multi-byte scalars, some escapes.
fn push_text(s: &mut String, rng: &mut Rng, len: usize) {
    const WORDS: [&str; 8] = [
        "reliakit",
        "service",
        r"h\u00e9llo",
        r"caf\u00e9",
        r"line\n",
        r"q\\",
        "\u{e9}t\u{e9}",
        "\u{20ac}5",
    ];
    while s.len() < len {
        s.push_str(WORDS[rng.below(WORDS.len() as u64) as usize]);
        s.push(' ');
    }
}

/// About `target` bytes of mixed JSON: records with nested objects and
/// arrays, strings with and without escapes, integers, decimals and literals.
fn json_mixed(target: usize) -> String {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let mut s = String::from(r#"{"records":["#);
    let mut i = 0u64;
    while s.len() < target {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!(
            r#"{{"id":{i},"name":"service-{i}","active":{},"score":{}.{},"ratio":-{}e-{},"owner":null,"note":""#,
            i % 3 == 0,
            rng.below(100_000),
            rng.below(1000),
            rng.below(10),
            rng.below(9) + 1,
        ));
        let note_end = s.len() + 16 + rng.below(48) as usize;
        push_text(&mut s, &mut rng, note_end);
        s.push_str(&format!(
            r#"","tags":["a","bb","ccc"],"address":{{"city":"Jakarta","zip":"{:05}","geo":[{}.{},{}.{}]}}}}"#,
            rng.below(100_000),
            rng.below(90),
            rng.below(1_000_000),
            rng.below(180),
            rng.below(1_000_000),
        ));
        i += 1;
    }
    s.push_str("]}");
    s
}

/// 64 strings of 16 KiB each: long runs of text with rare escapes.
fn json_long_strings() -> String {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut s = String::from("[");
    for i in 0..64 {
        if i > 0 {
            s.push(',');
        }
        s.push('"');
        let end = s.len() + 16 * 1024;
        while s.len() < end {
            match rng.below(64) {
                0 => s.push_str(r"\n"),
                1 => s.push_str(r"\u00e9"),
                2 => s.push('\u{e9}'),
                3 => s.push('\u{20ac}'),
                _ => s.push(char::from(b'a' + rng.below(26) as u8)),
            }
        }
        s.push('"');
    }
    s.push(']');
    s
}

/// About `target` bytes of numbers: integers, negatives, decimals and
/// exponents.
fn json_numbers(target: usize) -> String {
    let mut rng = Rng(0xd1b5_4a32_d192_ed03);
    let mut s = String::from("[");
    while s.len() < target {
        if s.len() > 1 {
            s.push(',');
        }
        let n = rng.next();
        let text = match n % 4 {
            0 => format!("{}", n >> 40),
            1 => format!("-{}", n >> 44),
            2 => format!("{}.{}", n >> 50, (n >> 8) % 100_000),
            _ => format!("{}.{}e-{}", (n >> 60) + 1, (n >> 8) % 1000, n % 300),
        };
        s.push_str(&text);
    }
    s.push(']');
    s
}

/// `objects` objects with 10 short keys each.
fn json_small_objects(objects: usize) -> String {
    const KEYS: [&str; 10] = [
        "id", "kind", "name", "ok", "n", "x", "y", "tag", "ref", "ts",
    ];
    let mut s = String::from("[");
    for i in 0..objects {
        if i > 0 {
            s.push(',');
        }
        s.push('{');
        for (k, key) in KEYS.iter().enumerate() {
            if k > 0 {
                s.push(',');
            }
            s.push_str(&format!(r#""{key}":{}"#, i + k));
        }
        s.push('}');
    }
    s.push(']');
    s
}

/// One object with `keys` distinct keys in no particular order.
fn json_wide_object(keys: usize) -> String {
    let mut s = String::from("{");
    for i in 0..keys {
        if i > 0 {
            s.push(',');
        }
        let key = (i as u32).wrapping_mul(0x9e37_79b9);
        s.push_str(&format!(r#""key-{key:08x}":{i}"#));
    }
    s.push('}');
    s
}

/// Parse workloads over documents of different shapes. Each is parsed with
/// `JsonLimits::permissive()` so the shape, not a default limit, decides
/// what is measured.
fn json_workloads() {
    let limits = JsonLimits::permissive();
    let documents = [
        ("json::parse mixed 1MiB", json_mixed(MIB)),
        ("json::parse long strings 1MiB", json_long_strings()),
        ("json::parse numbers 1MiB", json_numbers(MIB)),
        ("json::parse small objects", json_small_objects(10_000)),
        ("json::parse wide object 50k", json_wide_object(50_000)),
    ];
    for (label, doc) in &documents {
        bench(label, doc.len(), || {
            black_box(parse_with_limits(black_box(doc.as_bytes()), limits).unwrap());
        });
    }

    let mixed = &documents[0].1;
    bench("json::stream mixed 1MiB", mixed.len(), || {
        let mut streamer = Streamer::new(black_box(mixed.as_bytes()), limits).unwrap();
        while !matches!(streamer.next_event().unwrap(), JsonEvent::Eof) {}
    });
}

fn codec_records(records: u64) -> Vec<(u64, String)> {
    (0..records).map(|i| (i, format!("service-{i}"))).collect()
}

/// One mebibyte, the working set of the byte-buffer workloads.
const MIB: usize = 1024 * 1024;

/// Deterministic filler bytes from a small xorshift generator, so the byte
/// workloads do not measure an all-zero page.
fn filler_bytes(len: usize) -> Vec<u8> {
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state.to_le_bytes()[0]
        })
        .collect()
}

/// Encode and decode workloads over 1 MiB of binary data: a byte vector, a
/// vector of 32-byte arrays (hashes, keys), and a string of the same size as
/// the reference for one bulk copy.
fn codec_byte_buffers() {
    let bytes = filler_bytes(MIB);
    let encoded = encode_to_vec(&bytes).unwrap();
    bench("codec::encode Vec<u8> 1MiB", MIB, || {
        black_box(encode_to_vec(black_box(&bytes)).unwrap());
    });
    bench("codec::decode Vec<u8> 1MiB", MIB, || {
        let decoded: (Vec<u8>, usize) = decode_from_slice(black_box(&encoded)).unwrap();
        black_box(decoded);
    });

    let hashes: Vec<[u8; 32]> = bytes
        .chunks_exact(32)
        .map(|chunk| {
            let mut hash = [0u8; 32];
            hash.copy_from_slice(chunk);
            hash
        })
        .collect();
    let encoded = encode_to_vec(&hashes).unwrap();
    bench("codec::encode Vec<[u8;32]> 1MiB", MIB, || {
        black_box(encode_to_vec(black_box(&hashes)).unwrap());
    });
    bench("codec::decode Vec<[u8;32]> 1MiB", MIB, || {
        let decoded: (Vec<[u8; 32]>, usize) = decode_from_slice(black_box(&encoded)).unwrap();
        black_box(decoded);
    });

    let text: String = bytes
        .iter()
        .map(|byte| char::from(b'a' + byte % 26))
        .collect();
    let encoded = encode_to_vec(&text).unwrap();
    bench("codec::encode String 1MiB", MIB, || {
        black_box(encode_to_vec(black_box(&text)).unwrap());
    });
    bench("codec::decode String 1MiB", MIB, || {
        let decoded: (String, usize) = decode_from_slice(black_box(&encoded)).unwrap();
        black_box(decoded);
    });
}

/// About `target` bytes of CSV records: an id, a name, a number, a note that
/// is quoted when it holds a comma or a quote, and a formula-like cell.
fn csv_records(target: usize) -> Vec<[String; 5]> {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let mut records = Vec::new();
    let mut size = 0;
    let mut i = 0u64;
    while size < target {
        let note = match rng.below(4) {
            0 => format!("plain note {i}"),
            1 => format!("note, with a comma {i}"),
            2 => format!("said \"hello\" {i}"),
            _ => format!("caf\u{e9} na\u{ef}ve {i}"),
        };
        let record = [
            i.to_string(),
            format!("service-{i}"),
            format!("{}.{}", rng.below(100_000), rng.below(100)),
            note,
            format!("={}+{}", rng.below(1000), rng.below(1000)),
        ];
        size += record.iter().map(|field| field.len() + 1).sum::<usize>() + 1;
        records.push(record);
        i += 1;
    }
    records
}

fn write_csv(records: &[[String; 5]], formula_escape: bool) -> String {
    let mut writer = CsvWriter::new().with_formula_escape(formula_escape);
    for record in records {
        writer.write_record(record);
    }
    writer.into_string()
}

fn csv_workloads() {
    const MIB: usize = 1024 * 1024;
    let records = csv_records(MIB);
    let text = write_csv(&records, false);
    let limits = CsvLimits::permissive();
    bench("csv::read_str 1MiB", text.len(), || {
        black_box(read_str_with_limits(black_box(&text), &limits).unwrap());
    });
    bench("csv::records 1MiB", text.len(), || {
        for record in records_with_limits(black_box(&text), &limits) {
            black_box(record.unwrap());
        }
    });
    bench("csv::write 1MiB", text.len(), || {
        black_box(write_csv(black_box(&records), false));
    });
    let escaped = write_csv(&records, true);
    bench("csv::write formula escape 1MiB", escaped.len(), || {
        black_box(write_csv(black_box(&records), true));
    });
}

fn main() {
    println!("reliakit serialization benchmarks (zero-dependency harness)\n");

    let json = json_payload(200);
    let json_bytes = json.len();
    bench("json::parse", json_bytes, || {
        black_box(parse(black_box(json.as_bytes())).unwrap());
    });

    json_workloads();

    let records = codec_records(500);
    let encoded = encode_to_vec(&records).unwrap();
    let enc_len = encoded.len();

    bench("codec::encode_to_vec", enc_len, || {
        black_box(encode_to_vec(black_box(&records)).unwrap());
    });

    bench("codec::decode_from_slice", enc_len, || {
        let decoded: (Vec<(u64, String)>, usize) = decode_from_slice(black_box(&encoded)).unwrap();
        black_box(decoded);
    });

    codec_byte_buffers();

    csv_workloads();

    println!(
        "\npayloads: json {json_bytes} B (200 records), codec {enc_len} B (500 records), byte buffers and CSV 1 MiB each"
    );
}
