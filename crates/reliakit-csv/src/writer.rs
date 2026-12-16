//! Deterministic CSV writing.

use alloc::string::String;

/// Builds CSV text one record at a time.
///
/// Output is deterministic: a field is quoted only when it contains a delimiter
/// (`,`), a quote (`"`), or a line break (`\r`/`\n`); an embedded quote is
/// doubled; and every record is terminated with `\r\n` (per RFC 4180).
/// In-memory writing cannot fail.
///
/// Formula escaping for spreadsheet apps is off by default; see
/// [`with_formula_escape`](Self::with_formula_escape).
///
/// ```
/// use reliakit_csv::CsvWriter;
///
/// let mut writer = CsvWriter::new();
/// writer.write_record(["id", "note"]);
/// writer.write_record(["1", "has \"quotes\""]);
/// assert_eq!(writer.into_string(), "id,note\r\n1,\"has \"\"quotes\"\"\"\r\n");
/// ```
#[derive(Debug, Clone, Default)]
pub struct CsvWriter {
    out: String,
    formula_escape: bool,
}

impl CsvWriter {
    /// Creates an empty writer.
    pub const fn new() -> Self {
        Self {
            out: String::new(),
            formula_escape: false,
        }
    }

    /// Turns formula escaping on or off for the records written after this
    /// call. It is off by default, so the output of [`new`](Self::new) is
    /// unchanged.
    ///
    /// When it is on, a field that starts with a character a spreadsheet app
    /// may read as the start of a formula gets a single quote (`'`) in front
    /// and is always quoted. A field that contains `;` is quoted too, because
    /// spreadsheet apps in locales that use `;` as the list separator split an
    /// unquoted field there. This is the OWASP mitigation for CSV injection;
    /// [`escape_formula_field`] lists the characters and the limits.
    ///
    /// It changes the data: `-500` is written as `"'-500"` and read back as
    /// `'-500`. Turn it on for files people open in Excel, LibreOffice Calc or
    /// Google Sheets. Leave it off for data exchanged between programs, which
    /// need the exact text.
    ///
    /// ```
    /// use reliakit_csv::CsvWriter;
    ///
    /// let mut writer = CsvWriter::new().with_formula_escape(true);
    /// writer.write_record(["=HYPERLINK(\"http://x\")", "-500", "a-b", "a;=1+2"]);
    /// assert_eq!(
    ///     writer.into_string(),
    ///     "\"'=HYPERLINK(\"\"http://x\"\")\",\"'-500\",a-b,\"a;=1+2\"\r\n"
    /// );
    /// ```
    #[must_use]
    pub const fn with_formula_escape(mut self, enabled: bool) -> Self {
        self.formula_escape = enabled;
        self
    }

    /// Writes one record from an iterator of field values, terminated by `\r\n`.
    pub fn write_record<I, S>(&mut self, fields: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut first = true;
        for field in fields {
            if !first {
                self.out.push(',');
            }
            first = false;
            let field = field.as_ref();
            if self.formula_escape {
                write_formula_escaped(&mut self.out, field);
            } else {
                write_field(&mut self.out, field);
            }
        }
        self.out.push_str("\r\n");
    }

    /// Returns the number of bytes written so far.
    pub fn len(&self) -> usize {
        self.out.len()
    }

    /// Returns `true` if no records have been written.
    pub fn is_empty(&self) -> bool {
        self.out.is_empty()
    }

    /// Returns a borrowed view of the CSV written so far.
    pub fn as_str(&self) -> &str {
        &self.out
    }

    /// Consumes the writer and returns the CSV text.
    pub fn into_string(self) -> String {
        self.out
    }
}

/// Encodes one cell as a CSV field that spreadsheet apps do not read as a
/// formula, for CSV built without [`CsvWriter`].
///
/// If the cell starts with one of the characters that the OWASP CSV Injection
/// page lists, the result is the cell with a single quote (`'`) in front,
/// wrapped in double quotes, with every `"` doubled. Any other cell is quoted
/// only when it contains `,`, `;`, `"`, `\r` or `\n`. `;` is quoted because
/// spreadsheet apps in locales that use it as the list separator (such as
/// Indonesia and much of Europe) split an unquoted field there, so the text
/// after it would start a new cell. The result is a complete field, ready to
/// place between separators; do not quote it again.
///
/// The leading characters are `=`, `+`, `-`, `@`, tab (`0x09`), carriage
/// return (`0x0D`), line feed (`0x0A`), and the full-width `＝` (U+FF1D),
/// `＋` (U+FF0B), `－` (U+FF0D) and `＠` (U+FF20), which some locales also
/// read as formulas. Only the first character counts: a separator (`,` or
/// `;`) or a quote (`"`) later in the cell cannot start a new cell, because a
/// field that contains one is quoted.
///
/// Limits, from the same page: the quote changes the data (`-500` becomes
/// `'-500`), Excel may drop the quote when a file is saved and opened again,
/// and no escaping is safe for every spreadsheet app and every program that
/// reads the file. See
/// <https://owasp.org/www-community/attacks/CSV_Injection>.
///
/// ```
/// use reliakit_csv::escape_formula_field;
///
/// assert_eq!(escape_formula_field("=1+2"), "\"'=1+2\"");
/// assert_eq!(escape_formula_field("@SUM(A1)"), "\"'@SUM(A1)\"");
/// assert_eq!(escape_formula_field("=1+2\";=1+2"), "\"'=1+2\"\";=1+2\"");
/// // Not leading: unchanged, quoted only when needed.
/// assert_eq!(escape_formula_field("1-2"), "1-2");
/// assert_eq!(escape_formula_field("a,=b"), "\"a,=b\"");
/// assert_eq!(escape_formula_field("a;=1+2"), "\"a;=1+2\"");
/// ```
pub fn escape_formula_field(cell: &str) -> String {
    let mut out = String::with_capacity(cell.len() + 3);
    write_formula_escaped(&mut out, cell);
    out
}

/// Appends a field with formula escaping: a `'` in front and quoted if it
/// starts like a formula, quoted if it contains `;`, otherwise as
/// [`write_field`] writes it.
fn write_formula_escaped(out: &mut String, field: &str) {
    if starts_like_formula(field) {
        write_quoted(out, "'", field);
    } else if field.contains(';') {
        write_quoted(out, "", field);
    } else {
        write_field(out, field);
    }
}

/// Whether a spreadsheet app may read a cell with this first character as a
/// formula (OWASP CSV Injection).
fn starts_like_formula(field: &str) -> bool {
    matches!(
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
    )
}

/// Appends a single field to `out`, quoting and escaping only as required.
fn write_field(out: &mut String, field: &str) {
    if needs_quoting(field) {
        write_quoted(out, "", field);
    } else {
        out.push_str(field);
    }
}

/// Appends `prefix` and `field` as one quoted field, doubling every quote in
/// `field`.
fn write_quoted(out: &mut String, prefix: &str, field: &str) {
    out.push('"');
    out.push_str(prefix);
    for c in field.chars() {
        if c == '"' {
            out.push('"');
        }
        out.push(c);
    }
    out.push('"');
}

/// A field needs quoting if it contains a delimiter, a quote, or a line break.
fn needs_quoting(field: &str) -> bool {
    field
        .bytes()
        .any(|b| matches!(b, b',' | b'"' | b'\r' | b'\n'))
}
