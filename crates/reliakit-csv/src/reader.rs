//! Strict, bounded CSV reading.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;
use core::iter::FusedIterator;
use core::ops::Index;

use crate::error::{CsvError, CsvErrorKind, CsvLimitKind};
use crate::limits::CsvLimits;

/// Parses CSV text into records, using conservative [`CsvLimits`].
///
/// Each record is a `Vec<String>` of fields. The result is rectangular: every
/// record has the same number of fields as the first, or the read fails. See
/// the [crate] documentation for the exact accepted grammar.
///
/// ```
/// use reliakit_csv::read_str;
///
/// assert_eq!(read_str("a,b\n1,2\n").unwrap(), [["a", "b"], ["1", "2"]]);
/// assert_eq!(read_str("").unwrap(), Vec::<Vec<String>>::new());
/// ```
pub fn read_str(input: &str) -> Result<Vec<Vec<String>>, CsvError> {
    read_str_with_limits(input, &CsvLimits::conservative())
}

/// Parses CSV text into records with explicit [`CsvLimits`].
pub fn read_str_with_limits(input: &str, limits: &CsvLimits) -> Result<Vec<Vec<String>>, CsvError> {
    records_with_limits(input, limits)
        .map(|record| {
            record.map(|record| {
                record
                    .into_fields()
                    .into_iter()
                    .map(Cow::into_owned)
                    .collect()
            })
        })
        .collect()
}

/// Reads CSV text one record at a time, using conservative [`CsvLimits`].
///
/// The same grammar, limits and errors as [`read_str`], without building the
/// whole result: each record borrows its fields from `input`, and only a quoted
/// field that contains `""` gets its own copy. Memory stays bounded by one
/// record.
///
/// The input size limit is checked on the first call to `next`. After an
/// error the iterator ends.
///
/// ```
/// use reliakit_csv::records;
///
/// let mut total = 0u64;
/// for record in records("item,qty\napple,3\npear,5\n").skip(1) {
///     let record = record.unwrap();
///     total += record[1].parse::<u64>().unwrap();
/// }
/// assert_eq!(total, 8);
/// ```
pub fn records(input: &str) -> CsvRecords<'_> {
    records_with_limits(input, &CsvLimits::conservative())
}

/// Reads CSV text one record at a time, with explicit [`CsvLimits`].
///
/// See [`records`].
pub fn records_with_limits<'a>(input: &'a str, limits: &CsvLimits) -> CsvRecords<'a> {
    CsvRecords {
        scanner: Scanner {
            input,
            pos: 0,
            limits: *limits,
        },
        started: false,
        done: false,
        record_index: 0,
        expected_width: None,
    }
}

/// An iterator over the records of CSV text, from [`records`] or
/// [`records_with_limits`].
///
/// Yields `Ok` for each record, or one `Err` and then nothing.
pub struct CsvRecords<'a> {
    scanner: Scanner<'a>,
    started: bool,
    done: bool,
    record_index: usize,
    expected_width: Option<usize>,
}

impl<'a> CsvRecords<'a> {
    fn next_record(&mut self) -> Option<Result<CsvRecord<'a>, CsvError>> {
        let limits = self.scanner.limits;
        let input = self.scanner.input;
        if !self.started {
            self.started = true;
            if input.len() > limits.max_input_bytes() {
                return Some(Err(CsvError::new(
                    CsvErrorKind::LimitExceeded(CsvLimitKind::InputBytes),
                    0,
                    1,
                    1,
                    0,
                    0,
                )));
            }
        }
        if self.scanner.pos >= input.len() {
            return None;
        }

        let record_index = self.record_index;
        if record_index >= limits.max_records() {
            return Some(Err(self.scanner.error_at(
                self.scanner.pos,
                CsvErrorKind::LimitExceeded(CsvLimitKind::Records),
                record_index,
                0,
            )));
        }

        let mut fields = Vec::with_capacity(self.expected_width.unwrap_or(0));
        if let Err(err) = self
            .scanner
            .record(record_index, |field| fields.push(field))
        {
            return Some(Err(err));
        }

        match self.expected_width {
            None => self.expected_width = Some(fields.len()),
            Some(width) if fields.len() != width => {
                // Reported just past the offending record's terminator.
                return Some(Err(self.scanner.error_at(
                    self.scanner.pos,
                    CsvErrorKind::FieldCountMismatch {
                        expected: width,
                        found: fields.len(),
                    },
                    record_index,
                    fields.len().saturating_sub(1),
                )));
            }
            Some(_) => {}
        }

        self.record_index += 1;
        Some(Ok(CsvRecord { fields }))
    }
}

impl<'a> Iterator for CsvRecords<'a> {
    type Item = Result<CsvRecord<'a>, CsvError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let item = self.next_record();
        if !matches!(item, Some(Ok(_))) {
            self.done = true;
        }
        item
    }
}

impl FusedIterator for CsvRecords<'_> {}

/// One record from [`records`]: its fields, borrowed from the input where
/// possible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvRecord<'a> {
    fields: Vec<Cow<'a, str>>,
}

impl<'a> CsvRecord<'a> {
    /// The number of fields.
    pub fn len(&self) -> usize {
        self.fields.len()
    }

    /// Always `false`: a record has at least one field. An empty line is a
    /// record with one empty field.
    pub fn is_empty(&self) -> bool {
        // The scanner yields at least one field per record, and a record is
        // never built empty, so there is nothing to check.
        false
    }

    /// The field at `index`, or `None` if it is out of range.
    ///
    /// ```
    /// let record = reliakit_csv::records("a,b\n").next().unwrap().unwrap();
    /// assert_eq!(record.get(1), Some("b"));
    /// assert_eq!(record.get(2), None);
    /// ```
    pub fn get(&self, index: usize) -> Option<&str> {
        self.fields.get(index).map(|field| field.as_ref())
    }

    /// The fields, in order.
    ///
    /// ```
    /// let record = reliakit_csv::records("a,\"b,c\"\n").next().unwrap().unwrap();
    /// assert_eq!(record.iter().collect::<Vec<_>>(), ["a", "b,c"]);
    /// ```
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &str> + DoubleEndedIterator + '_ {
        self.fields.iter().map(|field| field.as_ref())
    }

    /// The fields, borrowed from the input except a quoted field that contains
    /// `""`.
    ///
    /// ```
    /// use std::borrow::Cow;
    ///
    /// let record = reliakit_csv::records("a,\"say \"\"hi\"\"\"\n").next().unwrap().unwrap();
    /// let fields = record.into_fields();
    /// assert!(matches!(fields[0], Cow::Borrowed("a")));
    /// assert_eq!(fields[1], "say \"hi\"");
    /// ```
    pub fn into_fields(self) -> Vec<Cow<'a, str>> {
        self.fields
    }
}

impl Index<usize> for CsvRecord<'_> {
    type Output = str;

    /// The field at `index`.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range, like slice indexing.
    fn index(&self, index: usize) -> &str {
        &self.fields[index]
    }
}

/// How a single field ended.
enum FieldEnd {
    /// A `,` delimiter; another field follows.
    Delimiter,
    /// A `\n` or `\r\n` record terminator, or end of input.
    Record,
}

/// Scans CSV text byte by byte. Every byte the grammar cares about (`,`, `"`,
/// `\r`, `\n`) is ASCII, so a field is found by searching bytes, and its text
/// is a slice of the input. Line and column are computed only for an error.
struct Scanner<'a> {
    input: &'a str,
    /// Byte offset of the next unread byte.
    pos: usize,
    limits: CsvLimits,
}

impl<'a> Scanner<'a> {
    /// An error at byte `offset`, with its 1-based line and column.
    fn error_at(&self, offset: usize, kind: CsvErrorKind, record: usize, field: usize) -> CsvError {
        let before = &self.input[..offset];
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        let line = 1 + before.bytes().filter(|&b| b == b'\n').count();
        let column = 1 + before[line_start..].chars().count();
        CsvError::new(kind, offset, line, column, record, field)
    }

    /// The field byte limit error for a field whose text starting at byte
    /// `from` has `room` bytes left: reported at the character that holds the
    /// first byte over the limit, as a character-by-character reader would.
    fn field_too_long(&self, from: usize, room: usize, record: usize, field: usize) -> CsvError {
        // The last character that starts at or before the first byte over.
        let over = from + room;
        let offset = self.input[from..]
            .char_indices()
            .map(|(i, _)| from + i)
            .take_while(|&start| start <= over)
            .last()
            .unwrap_or(from);
        self.error_at(
            offset,
            CsvErrorKind::LimitExceeded(CsvLimitKind::FieldBytes),
            record,
            field,
        )
    }

    /// Scans one record (one or more fields), passing each field to `push`.
    /// Assumes `self.pos < self.input.len()`.
    fn record(
        &mut self,
        record_index: usize,
        mut push: impl FnMut(Cow<'a, str>),
    ) -> Result<(), CsvError> {
        let mut field_index = 0;
        loop {
            if field_index >= self.limits.max_fields_per_record() {
                return Err(self.error_at(
                    self.pos,
                    CsvErrorKind::LimitExceeded(CsvLimitKind::FieldsPerRecord),
                    record_index,
                    field_index,
                ));
            }
            let (field, end) = if self.input.as_bytes().get(self.pos) == Some(&b'"') {
                self.quoted_field(record_index, field_index)?
            } else {
                self.unquoted_field(record_index, field_index)?
            };
            push(field);
            match end {
                FieldEnd::Delimiter => field_index += 1,
                FieldEnd::Record => return Ok(()),
            }
        }
    }

    fn unquoted_field(
        &mut self,
        record_index: usize,
        field_index: usize,
    ) -> Result<(Cow<'a, str>, FieldEnd), CsvError> {
        let bytes = self.input.as_bytes();
        let start = self.pos;
        let end = bytes[start..]
            .iter()
            .position(|&b| matches!(b, b',' | b'\n' | b'\r' | b'"'))
            .map_or(bytes.len(), |i| start + i);
        let max = self.limits.max_field_bytes();
        if end - start > max {
            return Err(self.field_too_long(start, max, record_index, field_index));
        }
        let text = Cow::Borrowed(&self.input[start..end]);
        match bytes.get(end) {
            None => {
                self.pos = end;
                Ok((text, FieldEnd::Record))
            }
            Some(b',') => {
                self.pos = end + 1;
                Ok((text, FieldEnd::Delimiter))
            }
            Some(b'"') => Err(self.error_at(
                end,
                CsvErrorKind::QuoteInUnquotedField,
                record_index,
                field_index,
            )),
            Some(_) => {
                self.pos = end;
                self.terminator(record_index, field_index)?;
                Ok((text, FieldEnd::Record))
            }
        }
    }

    fn quoted_field(
        &mut self,
        record_index: usize,
        field_index: usize,
    ) -> Result<(Cow<'a, str>, FieldEnd), CsvError> {
        let bytes = self.input.as_bytes();
        let max = self.limits.max_field_bytes();
        let start = self.pos + 1; // past the opening quote
        let mut at = start;
        let mut decoded = 0usize;
        let mut escapes = false;
        let close = loop {
            let Some(quote) = bytes[at..].iter().position(|&b| b == b'"').map(|i| at + i) else {
                if decoded + (bytes.len() - at) > max {
                    return Err(self.field_too_long(at, max - decoded, record_index, field_index));
                }
                return Err(self.error_at(
                    bytes.len(),
                    CsvErrorKind::UnterminatedQuotedField,
                    record_index,
                    field_index,
                ));
            };
            if decoded + (quote - at) > max {
                return Err(self.field_too_long(at, max - decoded, record_index, field_index));
            }
            decoded += quote - at;
            if bytes.get(quote + 1) != Some(&b'"') {
                break quote;
            }
            // `""` is one literal `"`.
            if decoded + 1 > max {
                return Err(self.error_at(
                    quote,
                    CsvErrorKind::LimitExceeded(CsvLimitKind::FieldBytes),
                    record_index,
                    field_index,
                ));
            }
            decoded += 1;
            escapes = true;
            at = quote + 2;
        };

        let raw = &self.input[start..close];
        let text = if escapes {
            let mut owned = String::with_capacity(decoded);
            for (i, part) in raw.split("\"\"").enumerate() {
                if i > 0 {
                    owned.push('"');
                }
                owned.push_str(part);
            }
            Cow::Owned(owned)
        } else {
            Cow::Borrowed(raw)
        };

        self.pos = close + 1;
        match bytes.get(self.pos) {
            None => Ok((text, FieldEnd::Record)),
            Some(b',') => {
                self.pos += 1;
                Ok((text, FieldEnd::Delimiter))
            }
            Some(b'\n' | b'\r') => {
                self.terminator(record_index, field_index)?;
                Ok((text, FieldEnd::Record))
            }
            Some(_) => Err(self.error_at(
                self.pos,
                CsvErrorKind::TextAfterQuotedField,
                record_index,
                field_index,
            )),
        }
    }

    /// Consumes a `\n` or `\r\n` at `self.pos`; a `\r` without `\n` is an
    /// error.
    fn terminator(&mut self, record_index: usize, field_index: usize) -> Result<(), CsvError> {
        let bytes = self.input.as_bytes();
        match (bytes[self.pos], bytes.get(self.pos + 1)) {
            (b'\n', _) => self.pos += 1,
            (_, Some(b'\n')) => self.pos += 2,
            _ => {
                return Err(self.error_at(
                    self.pos,
                    CsvErrorKind::BareCarriageReturn,
                    record_index,
                    field_index,
                ));
            }
        }
        Ok(())
    }
}
