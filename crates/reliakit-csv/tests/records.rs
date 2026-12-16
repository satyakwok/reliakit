//! The streaming reader: `records()` yields what `read_str` returns, the
//! `CsvRecord` accessors, iterator behavior, and the error order of the typed
//! readers that decode while streaming.

mod reference;

use std::borrow::Cow;

use reliakit_csv::{
    CsvDecode, CsvDecodeError, CsvDecodeErrorKind, CsvEncode, CsvErrorKind, CsvField,
    CsvFromStrError, CsvLimitKind, CsvLimits, CsvRecord, from_csv_str, from_csv_str_headerless,
    read_str_with_limits, records, records_with_limits,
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

const ALPHABET: &[char] = &[
    ',', ',', ',', '"', '"', '"', '"', '\n', '\n', '\r', 'a', 'b', '1', ' ', 'é', '€', '😀',
];

/// Everything `records_with_limits` yields: the records, then the error if any.
fn streamed(input: &str, limits: &CsvLimits) -> Result<Vec<Vec<String>>, reference::RefError> {
    let mut out = Vec::new();
    for record in records_with_limits(input, limits) {
        let record = record.map_err(|err| reference::parts(&err))?;
        out.push(record.iter().map(str::to_owned).collect());
    }
    Ok(out)
}

#[test]
fn records_yield_what_read_str_and_the_old_reader_return() {
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    for _ in 0..100_000 {
        let len = rng.below(25);
        let text: String = (0..len)
            .map(|_| ALPHABET[rng.below(ALPHABET.len())])
            .collect();
        let limits = if rng.below(3) == 0 {
            CsvLimits::conservative()
        } else {
            CsvLimits::conservative()
                .with_max_input_bytes(rng.below(80))
                .with_max_records(rng.below(8))
                .with_max_fields_per_record(rng.below(8))
                .with_max_field_bytes(rng.below(12))
        };
        let read = read_str_with_limits(&text, &limits).map_err(|err| reference::parts(&err));
        assert_eq!(streamed(&text, &limits), read, "{text:?} {limits:?}");
        assert_eq!(read, reference::read(&text, &limits), "{text:?} {limits:?}");
    }
}

#[test]
fn records_come_before_a_later_error_and_then_the_iterator_ends() {
    let mut it = records("a,b\nc,d\ne\n");
    assert_eq!(it.next().unwrap().unwrap().get(0), Some("a"));
    assert_eq!(it.next().unwrap().unwrap().get(0), Some("c"));
    let err = it.next().unwrap().unwrap_err();
    assert_eq!(
        err.kind(),
        CsvErrorKind::FieldCountMismatch {
            expected: 2,
            found: 1
        }
    );
    assert!(it.next().is_none());
    assert!(it.next().is_none());
}

#[test]
fn the_input_size_limit_is_checked_on_the_first_next() {
    let limits = CsvLimits::conservative().with_max_input_bytes(3);
    let mut it = records_with_limits("a,b,c\n", &limits);
    let err = it.next().unwrap().unwrap_err();
    assert_eq!(
        err.kind(),
        CsvErrorKind::LimitExceeded(CsvLimitKind::InputBytes)
    );
    assert!(it.next().is_none());
    assert!(records("").next().is_none());
}

#[test]
fn a_record_borrows_its_fields_except_a_quoted_one_with_escapes() {
    let record: CsvRecord<'_> = records("plain,\"quoted, no escape\",\"say \"\"hi\"\"\"\n")
        .next()
        .unwrap()
        .unwrap();
    assert_eq!(record.len(), 3);
    assert!(!record.is_empty());
    assert_eq!(&record[0], "plain");
    assert_eq!(record.get(1), Some("quoted, no escape"));
    assert_eq!(record.get(3), None);

    {
        let mut iter = record.iter();
        assert_eq!(iter.len(), 3);
        assert_eq!(iter.next_back(), Some("say \"hi\""));
        assert_eq!(iter.next(), Some("plain"));
        assert_eq!(iter.len(), 1);
    }

    let copy = record.clone();
    assert_eq!(copy, record);
    let fields = record.into_fields();
    assert!(matches!(fields[0], Cow::Borrowed("plain")));
    assert!(matches!(fields[1], Cow::Borrowed("quoted, no escape")));
    assert!(matches!(&fields[2], Cow::Owned(text) if text == "say \"hi\""));
}

#[test]
fn an_empty_line_is_a_record_with_one_empty_field() {
    let record = records("\n").next().unwrap().unwrap();
    assert_eq!(record.len(), 1);
    assert!(!record.is_empty());
    assert_eq!(&record[0], "");
}

#[test]
#[should_panic]
fn indexing_out_of_range_panics() {
    let record = records("a\n").next().unwrap().unwrap();
    let _ = &record[1];
}

// ---- Typed readers: a read error anywhere wins -------------------------------

#[derive(Debug, PartialEq)]
struct Row {
    a: u8,
}

impl CsvEncode for Row {
    fn header() -> Vec<&'static str> {
        vec!["a"]
    }
    fn encode_fields(&self, out: &mut Vec<String>) {
        out.push(self.a.encode_field());
    }
}

impl CsvDecode for Row {
    fn decode_fields(fields: &[&str]) -> Result<Self, CsvDecodeError> {
        if fields.len() != 1 {
            return Err(CsvDecodeError::field_count());
        }
        Ok(Row {
            a: u8::decode_field(fields[0]).map_err(|e| e.at_field(0))?,
        })
    }
}

fn parse_kind(result: Result<Vec<Row>, CsvFromStrError>) -> CsvErrorKind {
    match result {
        Err(CsvFromStrError::Parse(err)) => err.kind(),
        other => panic!("expected a read error, got {other:?}"),
    }
}

fn decode_error(result: Result<Vec<Row>, CsvFromStrError>) -> CsvDecodeError {
    match result {
        Err(CsvFromStrError::Decode(err)) => err,
        other => panic!("expected a decode error, got {other:?}"),
    }
}

#[test]
fn a_later_read_error_wins_over_an_earlier_decode_error() {
    // Record 1 does not decode (300 is not a u8); record 3 has a stray quote.
    let input = "a\n300\n7\nx\"y\n";
    assert_eq!(
        parse_kind(from_csv_str::<Row>(input)),
        CsvErrorKind::QuoteInUnquotedField
    );
    assert_eq!(
        parse_kind(from_csv_str_headerless::<Row>("300\n7\nx\"y\n")),
        CsvErrorKind::QuoteInUnquotedField
    );
}

#[test]
fn a_later_read_error_wins_over_a_header_mismatch() {
    assert_eq!(
        parse_kind(from_csv_str::<Row>("b\n1\n2,3\n")),
        CsvErrorKind::FieldCountMismatch {
            expected: 1,
            found: 2
        }
    );
}

#[test]
fn without_a_read_error_the_first_decode_error_is_returned() {
    let err = decode_error(from_csv_str::<Row>("a\n1\n300\n400\n"));
    assert_eq!(err.kind(), CsvDecodeErrorKind::Field);
    assert_eq!(err.record(), Some(2));

    let err = decode_error(from_csv_str::<Row>("b\n300\n"));
    assert_eq!(err.kind(), CsvDecodeErrorKind::HeaderMismatch);
    assert_eq!(err.record(), Some(0));

    let err = decode_error(from_csv_str_headerless::<Row>("1\n300\n"));
    assert_eq!(err.record(), Some(1));

    assert_eq!(
        from_csv_str::<Row>("a\n1\n2\n").unwrap(),
        [Row { a: 1 }, Row { a: 2 }]
    );
    assert_eq!(from_csv_str::<Row>("a\n").unwrap(), []);
    assert_eq!(from_csv_str::<Row>("").unwrap(), []);
}
