//! Deterministic in-test fuzzing of the reader, the writer, and typed records.
//!
//! Random and corrupted input must never panic. Whatever is accepted stays
//! within the `CsvLimits` it was read with, and writing it back and reading
//! the text again gives the same records. Errors point at a valid location,
//! and tighter limits only ever reject.

use reliakit_csv::{
    CsvDecode, CsvDecodeError, CsvEncode, CsvError, CsvErrorKind, CsvField, CsvLimitKind,
    CsvLimits, CsvWriter, from_csv_str_with_limits, read_str, read_str_with_limits, to_csv_string,
};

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

/// Characters biased toward CSV syntax, plus a few multi-byte ones.
const ALPHABET: &[char] = &[
    ',', ',', ',', '"', '"', '"', '\n', '\n', '\r', '\r', 'a', 'b', 'c', '1', '2', ' ', '\t', 'é',
    '\u{FEFF}', '€', '😀',
];

/// Random text over [`ALPHABET`], with an occasional arbitrary scalar.
fn random_text(rng: &mut Rng, max_chars: usize) -> String {
    let len = rng.below(max_chars + 1);
    (0..len)
        .map(|_| {
            let r = rng.next();
            if r & 15 == 0 {
                char::from_u32((r >> 8) as u32 % 0x11_0000).unwrap_or('\u{FFFD}')
            } else {
                ALPHABET[(r >> 8) as usize % ALPHABET.len()]
            }
        })
        .collect()
}

/// Valid CSV from random records, then corrupted in one of several ways, so
/// both accepted and rejected input near the valid shape are exercised.
fn corrupted_document(rng: &mut Rng) -> String {
    let width = 1 + rng.below(4);
    let mut writer = CsvWriter::new();
    for _ in 0..rng.below(5) {
        let fields: Vec<String> = (0..width).map(|_| random_text(rng, 6)).collect();
        writer.write_record(&fields);
    }
    let mut text: Vec<char> = writer.into_string().chars().collect();
    match rng.below(6) {
        // Unchanged, or with LF line endings.
        0 => {}
        1 => text.retain(|c| *c != '\r'),
        // Truncated.
        2 => text.truncate(rng.below(text.len() + 1)),
        // One character replaced, inserted, or removed.
        3 if !text.is_empty() => {
            let at = rng.below(text.len());
            text[at] = ALPHABET[rng.below(ALPHABET.len())];
        }
        4 => {
            let at = rng.below(text.len() + 1);
            text.insert(at, ALPHABET[rng.below(ALPHABET.len())]);
        }
        _ if !text.is_empty() => {
            let at = rng.below(text.len());
            text.remove(at);
        }
        _ => {}
    }
    text.into_iter().collect()
}

/// Limits small enough for random input to reach every one of them. Each one
/// is tight only half the time, so one limit does not hide the others.
fn random_limits(rng: &mut Rng) -> CsvLimits {
    let permissive = CsvLimits::permissive();
    let mut tight = |bound: usize, loose: usize| {
        if rng.next() & 1 == 0 {
            rng.below(bound)
        } else {
            loose
        }
    };
    CsvLimits::permissive()
        .with_max_input_bytes(tight(64, permissive.max_input_bytes()))
        .with_max_records(tight(6, permissive.max_records()))
        .with_max_fields_per_record(tight(6, permissive.max_fields_per_record()))
        .with_max_field_bytes(tight(10, permissive.max_field_bytes()))
}

/// Checks what `read_str_with_limits` promises for `input` under `limits`.
fn check_read(input: &str, limits: &CsvLimits) {
    match read_str_with_limits(input, limits) {
        Ok(records) => check_accepted(input, limits, &records),
        Err(error) => check_error(input, &error),
    }
}

/// Accepted records stay within the limits, are rectangular, and survive a
/// write and a second read unchanged.
fn check_accepted(input: &str, limits: &CsvLimits, records: &[Vec<String>]) {
    assert!(input.len() <= limits.max_input_bytes(), "{input:?}");
    assert!(records.len() <= limits.max_records(), "{input:?}");
    if let Some(first) = records.first() {
        assert!(!first.is_empty(), "{input:?}");
    }
    for record in records {
        assert_eq!(record.len(), records[0].len(), "not rectangular: {input:?}");
        assert!(record.len() <= limits.max_fields_per_record(), "{input:?}");
        for field in record {
            assert!(field.len() <= limits.max_field_bytes(), "{input:?}");
        }
    }

    let mut writer = CsvWriter::new();
    for record in records {
        writer.write_record(record);
    }
    let written = writer.into_string();
    // Quoting and CRLF can make the text longer than the input; every other
    // limit applies to the records, which are the same.
    let again = limits.with_max_input_bytes(written.len());
    let reread = read_str_with_limits(&written, &again)
        .unwrap_or_else(|error| panic!("written text must read back: {written:?}: {error}"));
    assert_eq!(reread, records, "round trip of {input:?} via {written:?}");

    // Writing is deterministic, so the second write is the same text.
    let mut writer = CsvWriter::new();
    for record in &reread {
        writer.write_record(record);
    }
    assert_eq!(writer.as_str(), written);
}

/// An error points at a character boundary inside the input, and its line
/// and column match its offset.
fn check_error(input: &str, error: &CsvError) {
    let offset = error.offset();
    assert!(offset <= input.len(), "{input:?}: {error:?}");
    assert!(input.is_char_boundary(offset), "{input:?}: {error:?}");
    let before = &input[..offset];
    let line = 1 + before.matches('\n').count();
    let column = 1 + before.rsplit('\n').next().unwrap_or("").chars().count();
    assert_eq!((error.line(), error.column()), (line, column), "{input:?}");
    // Display never panics and never prints nothing.
    assert!(!error.to_string().is_empty());
}

/// Tighter limits only ever reject: a read that passes them gives the same
/// records without them, a non-limit error is the same error without them,
/// and a limit error names a limit the input really exceeds.
fn check_tighter_limits(input: &str, tight: &CsvLimits) {
    let loose = read_str_with_limits(input, &CsvLimits::permissive());
    match (read_str_with_limits(input, tight), &loose) {
        (Ok(records), Ok(expected)) => assert_eq!(&records, expected, "{input:?}"),
        (Ok(_), Err(error)) => {
            panic!("limits accepted what permissive rejected: {input:?}: {error}")
        }
        (Err(error), _) => match error.kind() {
            CsvErrorKind::LimitExceeded(kind) => {
                if let Ok(records) = &loose {
                    assert!(exceeds(input, records, tight, kind), "{input:?}: {error:?}");
                }
            }
            _ => assert_eq!(Err(&error), loose.as_ref(), "{input:?}"),
        },
    }
}

/// Whether `input`, read as `records`, really exceeds the limit `kind`.
fn exceeds(input: &str, records: &[Vec<String>], limits: &CsvLimits, kind: CsvLimitKind) -> bool {
    match kind {
        CsvLimitKind::InputBytes => input.len() > limits.max_input_bytes(),
        CsvLimitKind::Records => records.len() > limits.max_records(),
        CsvLimitKind::FieldsPerRecord => records
            .iter()
            .any(|record| record.len() > limits.max_fields_per_record()),
        CsvLimitKind::FieldBytes => records
            .iter()
            .flatten()
            .any(|field| field.len() > limits.max_field_bytes()),
        _ => false,
    }
}

#[test]
fn fuzz_random_text_never_panics_and_round_trips() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..30_000 {
        let input = random_text(&mut rng, 40);
        let limits = random_limits(&mut rng);
        check_read(&input, &CsvLimits::conservative());
        check_read(&input, &limits);
        check_tighter_limits(&input, &limits);
    }
}

#[test]
fn fuzz_corrupted_documents_never_panic_and_round_trip() {
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let mut accepted = 0;
    for _ in 0..30_000 {
        let input = corrupted_document(&mut rng);
        let limits = random_limits(&mut rng);
        if read_str(&input).is_ok() {
            accepted += 1;
        }
        check_read(&input, &CsvLimits::conservative());
        check_read(&input, &limits);
        check_tighter_limits(&input, &limits);
    }
    // The corpus must exercise both outcomes, not just one.
    assert!((5_000..25_000).contains(&accepted), "accepted {accepted}");
}

#[test]
fn fuzz_random_records_round_trip_through_the_writer() {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for _ in 0..20_000 {
        let width = 1 + rng.below(5);
        let records: Vec<Vec<String>> = (0..rng.below(6))
            .map(|_| (0..width).map(|_| random_text(&mut rng, 8)).collect())
            .collect();
        let mut writer = CsvWriter::new();
        for record in &records {
            writer.write_record(record);
        }
        let text = writer.into_string();
        // A record of one empty field is written as a bare line break, which
        // reads back as that record, so every record set survives.
        assert_eq!(read_str(&text).unwrap(), records, "{text:?}");
    }
}

/// A typed record covering text, integers, and optional values.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    id: i64,
    label: String,
    flag: Option<bool>,
    letter: char,
}

impl CsvEncode for Row {
    fn header() -> Vec<&'static str> {
        vec!["id", "label", "flag", "letter"]
    }

    fn encode_fields(&self, out: &mut Vec<String>) {
        out.push(self.id.encode_field());
        out.push(self.label.encode_field());
        out.push(self.flag.encode_field());
        out.push(self.letter.encode_field());
    }
}

impl CsvDecode for Row {
    fn decode_fields(fields: &[&str]) -> Result<Self, CsvDecodeError> {
        let [id, label, flag, letter] = fields else {
            return Err(CsvDecodeError::field_count());
        };
        Ok(Row {
            id: i64::decode_field(id).map_err(|e| e.at_field(0))?,
            label: String::decode_field(label).map_err(|e| e.at_field(1))?,
            flag: Option::<bool>::decode_field(flag).map_err(|e| e.at_field(2))?,
            letter: char::decode_field(letter).map_err(|e| e.at_field(3))?,
        })
    }
}

#[test]
fn fuzz_typed_records_round_trip_and_random_input_never_panics() {
    let mut rng = Rng(0x0123_4567_89AB_CDEF);
    let limits = CsvLimits::conservative();
    for _ in 0..10_000 {
        let rows: Vec<Row> = (0..rng.below(5))
            .map(|_| Row {
                id: rng.next() as i64,
                label: random_text(&mut rng, 8),
                flag: [None, Some(false), Some(true)][rng.below(3)],
                letter: random_text(&mut rng, 3).chars().next().unwrap_or('x'),
            })
            .collect();
        let text = to_csv_string(&rows);
        assert_eq!(
            from_csv_str_with_limits::<Row>(&text, &limits).unwrap(),
            rows
        );

        // Corrupt the text: decoding fails cleanly or gives rows that write
        // back to text that decodes to the same rows.
        let mut chars: Vec<char> = text.chars().collect();
        if !chars.is_empty() {
            let at = rng.below(chars.len());
            chars[at] = ALPHABET[rng.below(ALPHABET.len())];
        }
        let corrupted: String = chars.into_iter().collect();
        if let Ok(decoded) = from_csv_str_with_limits::<Row>(&corrupted, &limits) {
            let rewritten = to_csv_string(&decoded);
            assert_eq!(
                from_csv_str_with_limits::<Row>(&rewritten, &limits).unwrap(),
                decoded
            );
        }
    }
}
