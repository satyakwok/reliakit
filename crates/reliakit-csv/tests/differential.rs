//! The byte-scanning reader against the 1.1.0 reader in `reference/`: the same
//! records, or the same error (kind, offset, line, column, record, field), for
//! random text, near-valid documents and tight limits.

mod reference;

use reliakit_csv::{CsvLimits, read_str_with_limits};

/// Small xorshift generator. Deterministic, so every run tests the same input.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }
}

/// Characters biased toward CSV syntax, plus multi-byte ones of each length.
const ALPHABET: &[char] = &[
    ',', ',', ',', '"', '"', '"', '"', '\n', '\n', '\r', '\r', 'a', 'b', '1', ' ', 'é', '€', '😀',
];

fn random_text(rng: &mut Rng, max_chars: usize) -> String {
    let len = rng.below(max_chars + 1);
    (0..len)
        .map(|_| ALPHABET[rng.below(ALPHABET.len())])
        .collect()
}

fn random_limits(rng: &mut Rng) -> CsvLimits {
    if rng.below(4) == 0 {
        return CsvLimits::conservative();
    }
    CsvLimits::conservative()
        .with_max_input_bytes(rng.below(80))
        .with_max_records(rng.below(8))
        .with_max_fields_per_record(rng.below(8))
        .with_max_field_bytes(rng.below(12))
}

fn assert_same(input: &str, limits: &CsvLimits) {
    let expected = reference::read(input, limits);
    let actual = read_str_with_limits(input, limits).map_err(|err| reference::parts(&err));
    assert_eq!(actual, expected, "input {input:?}, limits {limits:?}");
}

#[test]
fn random_text_reads_the_same() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..200_000 {
        let text = random_text(&mut rng, 24);
        let limits = random_limits(&mut rng);
        assert_same(&text, &limits);
    }
}

#[test]
fn near_valid_documents_read_the_same() {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for _ in 0..50_000 {
        let width = 1 + rng.below(4);
        let mut text = String::new();
        for _ in 0..rng.below(6) {
            for i in 0..width {
                if i > 0 {
                    text.push(',');
                }
                let field = random_text(&mut rng, 5).replace(['"', '\r'], "");
                if rng.below(2) == 0 {
                    text.push('"');
                    text.push_str(&field.replace(',', "\"\""));
                    text.push('"');
                } else {
                    text.push_str(&field.replace([',', '\n'], ""));
                }
            }
            text.push_str(if rng.below(2) == 0 { "\n" } else { "\r\n" });
        }
        // Sometimes cut it short or add one stray byte.
        let mut chars: Vec<char> = text.chars().collect();
        match rng.below(4) {
            0 if !chars.is_empty() => {
                let at = rng.below(chars.len());
                chars.truncate(at);
            }
            1 => {
                let at = rng.below(chars.len() + 1);
                chars.insert(at, ALPHABET[rng.below(ALPHABET.len())]);
            }
            _ => {}
        }
        let text: String = chars.into_iter().collect();
        let limits = random_limits(&mut rng);
        assert_same(&text, &limits);
        assert_same(&text, &CsvLimits::conservative());
    }
}

#[test]
fn edge_cases_read_the_same() {
    let cases = [
        "",
        "\n",
        "\r\n",
        "\r",
        "a",
        "a,",
        ",",
        "\"",
        "\"\"",
        "\"\"\"\"",
        "\"a\"\"b\"",
        "\"a\"b",
        "\"a\"\r",
        "a\rb",
        "a\"b",
        "a,b\nc",
        "a,b\nc,d,e\n",
        "é€😀,\"😀\"\"é\"\n",
        "\"x\n\"\n\"y\"",
    ];
    let limits = [
        CsvLimits::conservative(),
        CsvLimits::conservative().with_max_field_bytes(0),
        CsvLimits::conservative().with_max_field_bytes(1),
        CsvLimits::conservative().with_max_field_bytes(2),
        CsvLimits::conservative().with_max_field_bytes(3),
        CsvLimits::conservative().with_max_records(1),
        CsvLimits::conservative().with_max_fields_per_record(1),
        CsvLimits::conservative().with_max_input_bytes(3),
    ];
    for case in cases {
        for limits in &limits {
            assert_same(case, limits);
        }
    }
}
