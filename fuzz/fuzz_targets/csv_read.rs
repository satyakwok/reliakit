//! `reliakit_csv` reader on arbitrary text: never panics, gives the same records
//! and errors as the 1.1.0 reader kept in the crate's tests, `records()` yields
//! exactly what `read_str` returns, and an accepted file stays within its
//! `CsvLimits`. With formula escaping on, records written and
//! read back are the same records, each formula-like field with a `'` in front.

#![no_main]

use libfuzzer_sys::arbitrary::{Result, Unstructured};
use libfuzzer_sys::fuzz_target;
use reliakit_csv::{
    CsvLimits, CsvWriter, escape_formula_field, read_str, read_str_with_limits, records_with_limits,
};

#[path = "../../crates/reliakit-csv/tests/reference/mod.rs"]
mod reference;

/// The reader and the 1.1.0 reference agree on records and on every part of
/// an error.
fn same_as_reference(text: &str, limits: &CsvLimits) {
    let expected = reference::read(text, limits);
    let actual = read_str_with_limits(text, limits).map_err(|err| reference::parts(&err));
    assert_eq!(actual, expected);
    assert_eq!(streamed(text, limits), actual);
}

/// Everything `records_with_limits` yields: the records, then the error if any.
/// The iterator must end after an error.
fn streamed(text: &str, limits: &CsvLimits) -> Result<Vec<Vec<String>>, reference::RefError> {
    let mut iter = records_with_limits(text, limits);
    let mut out = Vec::new();
    for record in iter.by_ref() {
        match record {
            Ok(record) => out.push(record.iter().map(str::to_owned).collect()),
            Err(err) => {
                assert!(iter.next().is_none(), "the iterator ends after an error");
                return Err(reference::parts(&err));
            }
        }
    }
    Ok(out)
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let _ = read_str(&text);
    same_as_reference(&text, &CsvLimits::conservative());

    let mut u = Unstructured::new(data);
    if let Ok(limits) = small_limits(&mut u) {
        let text = String::from_utf8_lossy(u.peek_bytes(u.len()).unwrap_or_default());
        same_as_reference(&text, &limits);
        if let Ok(records) = read_str_with_limits(&text, &limits) {
            assert!(text.len() <= limits.max_input_bytes());
            assert!(records.len() <= limits.max_records());
            for record in &records {
                assert!(record.len() <= limits.max_fields_per_record());
                for field in record {
                    assert!(field.len() <= limits.max_field_bytes());
                }
            }
        }
    }

    let mut u = Unstructured::new(data);
    if let Ok(records) = arbitrary_records(&mut u) {
        round_trip(&records);
    }
});

fn small_limits(u: &mut Unstructured<'_>) -> Result<CsvLimits> {
    Ok(CsvLimits::conservative()
        .with_max_input_bytes(u.int_in_range(0..=4096)?)
        .with_max_records(u.int_in_range(0..=16)?)
        .with_max_fields_per_record(u.int_in_range(0..=16)?)
        .with_max_field_bytes(u.int_in_range(0..=64)?))
}

/// Up to 8 records with the same number of fields (1 to 8), as the reader
/// requires.
fn arbitrary_records(u: &mut Unstructured<'_>) -> Result<Vec<Vec<String>>> {
    let width = u.int_in_range(1..=8)?;
    let count = u.int_in_range(1..=8)?;
    let mut records = Vec::with_capacity(count);
    for _ in 0..count {
        let mut record = Vec::with_capacity(width);
        for _ in 0..width {
            record.push(u.arbitrary::<String>()?);
        }
        records.push(record);
    }
    Ok(records)
}

fn round_trip(records: &[Vec<String>]) {
    let mut writer = CsvWriter::new().with_formula_escape(true);
    let mut joined = String::new();
    for record in records {
        writer.write_record(record);
        let fields: Vec<String> = record.iter().map(|f| escape_formula_field(f)).collect();
        joined.push_str(&fields.join(","));
        joined.push_str("\r\n");
    }
    let written = writer.into_string();
    // The helper and the writer encode every field the same way.
    assert_eq!(written, joined);

    let read = read_str(&written).expect("escaped output reads back");
    let expected: Vec<Vec<String>> = records
        .iter()
        .map(|record| record.iter().map(|f| escaped_text(f)).collect())
        .collect();
    assert_eq!(read, expected);
}

/// The text a reader gets back for one escaped field.
fn escaped_text(field: &str) -> String {
    let formula = matches!(
        field.chars().next(),
        Some(
            '=' | '+'
                | '-'
                | '@'
                | '\t'
                | '\r'
                | '\n'
                | '\u{FF1D}'
                | '\u{FF0B}'
                | '\u{FF0D}'
                | '\u{FF20}'
        )
    );
    if formula {
        format!("'{field}")
    } else {
        field.to_owned()
    }
}
