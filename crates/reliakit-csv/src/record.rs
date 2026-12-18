//! Typed encoding and decoding of whole records.

use alloc::string::String;
use alloc::vec::Vec;

use crate::error::{CsvDecodeError, CsvFromStrError};
use crate::limits::CsvLimits;
use crate::reader::records_with_limits;
use crate::writer::CsvWriter;

/// A record type that can be written as a CSV row.
///
/// Implementors describe a fixed column [`header`](Self::header) and append
/// their fields, in the same order, in [`encode_fields`](Self::encode_fields).
/// The companion [`CsvDecode`] reads the row back.
pub trait CsvEncode {
    /// The column headers, in field order.
    fn header() -> Vec<&'static str>;

    /// Appends this record's fields, in column order, to `out`.
    fn encode_fields(&self, out: &mut Vec<String>);
}

/// A record type that can be read from a CSV row.
pub trait CsvDecode: Sized {
    /// Decodes a record from its fields, or returns a [`CsvDecodeError`].
    ///
    /// Implementors should reject a wrong field count with
    /// [`CsvDecodeError::field_count`].
    fn decode_fields(fields: &[&str]) -> Result<Self, CsvDecodeError>;
}

/// Encodes a slice of records to CSV text, with a leading header row.
///
/// The header comes from [`CsvEncode::header`]; each record follows in order.
/// Output is deterministic (see [`CsvWriter`]).
pub fn to_csv_string<T: CsvEncode>(records: &[T]) -> String {
    let mut writer = CsvWriter::new();
    writer.write_record(T::header());
    let mut fields: Vec<String> = Vec::new();
    for record in records {
        fields.clear();
        record.encode_fields(&mut fields);
        writer.write_record(&fields);
    }
    writer.into_string()
}

/// Encodes a slice of records to CSV text with no header row.
pub fn to_csv_string_headerless<T: CsvEncode>(records: &[T]) -> String {
    let mut writer = CsvWriter::new();
    let mut fields: Vec<String> = Vec::new();
    for record in records {
        fields.clear();
        record.encode_fields(&mut fields);
        writer.write_record(&fields);
    }
    writer.into_string()
}

/// Reads CSV text into typed records, validating the header row.
///
/// The first record must equal [`CsvEncode::header`] exactly (same fields, same
/// order); the rest are decoded with [`CsvDecode::decode_fields`]. Uses
/// conservative [`CsvLimits`].
///
/// An empty input yields no records. An input whose only record is the header
/// also yields no records.
pub fn from_csv_str<T: CsvEncode + CsvDecode>(input: &str) -> Result<Vec<T>, CsvFromStrError> {
    from_csv_str_with_limits(input, &CsvLimits::conservative())
}

/// Reads CSV text into typed records, validating the header, with explicit limits.
pub fn from_csv_str_with_limits<T: CsvEncode + CsvDecode>(
    input: &str,
    limits: &CsvLimits,
) -> Result<Vec<T>, CsvFromStrError> {
    let expected = T::header();
    decode_records(input, limits, |index, fields| {
        if index > 0 {
            return T::decode_fields(fields)
                .map(Some)
                .map_err(|error| error.at_record(index));
        }
        if fields != expected.as_slice() {
            return Err(CsvDecodeError::header_mismatch().at_record(0));
        }
        Ok(None)
    })
}

/// Reads headerless CSV text into typed records, decoding every record.
pub fn from_csv_str_headerless<T: CsvDecode>(input: &str) -> Result<Vec<T>, CsvFromStrError> {
    from_csv_str_headerless_with_limits(input, &CsvLimits::conservative())
}

/// Reads headerless CSV text into typed records, with explicit limits.
pub fn from_csv_str_headerless_with_limits<T: CsvDecode>(
    input: &str,
    limits: &CsvLimits,
) -> Result<Vec<T>, CsvFromStrError> {
    decode_records(input, limits, |index, fields| {
        T::decode_fields(fields)
            .map(Some)
            .map_err(|error| error.at_record(index))
    })
}

/// Reads `input` record by record and decodes each with `decode`, which gets
/// the record's index and fields and returns a value, `None` for a record to
/// skip (the header), or an error.
///
/// A read error anywhere in the input wins over a header or decode error, as
/// when the whole input was read before decoding: after the first decode
/// error, decoding stops but reading goes on to the end, and that error is
/// returned only if the rest of the input reads cleanly.
fn decode_records<T>(
    input: &str,
    limits: &CsvLimits,
    mut decode: impl FnMut(usize, &[&str]) -> Result<Option<T>, CsvDecodeError>,
) -> Result<Vec<T>, CsvFromStrError> {
    let mut out = Vec::new();
    let mut first_error: Option<CsvDecodeError> = None;
    for (index, record) in records_with_limits(input, limits).enumerate() {
        let record = record?;
        if first_error.is_some() {
            continue;
        }
        let fields: Vec<&str> = record.iter().collect();
        match decode(index, &fields) {
            Ok(Some(value)) => out.push(value),
            Ok(None) => {}
            Err(error) => first_error = Some(error),
        }
    }
    match first_error {
        Some(error) => Err(error.into()),
        None => Ok(out),
    }
}
