//! Formula escaping (OWASP CSV Injection): the writer option and the helper.

use reliakit_csv::{CsvWriter, escape_formula_field, read_str};

/// Every leading character on the OWASP CSV Injection page.
const LEADING: [char; 11] = [
    '=', '+', '-', '@', '\t', '\r', '\n', '\u{FF1D}', '\u{FF0B}', '\u{FF0D}', '\u{FF20}',
];

fn escaped(fields: &[&str]) -> String {
    let mut writer = CsvWriter::new().with_formula_escape(true);
    writer.write_record(fields);
    writer.into_string()
}

fn plain(fields: &[&str]) -> String {
    let mut writer = CsvWriter::new();
    writer.write_record(fields);
    writer.into_string()
}

#[test]
fn every_owasp_character_is_prefixed_and_quoted() {
    for c in LEADING {
        let cell = format!("{c}SUM(A1:A9)");
        let expected = format!("\"'{cell}\"");
        assert_eq!(escape_formula_field(&cell), expected, "{c:?}");
        assert_eq!(escaped(&[&cell]), format!("{expected}\r\n"), "{c:?}");
        // The character alone is a cell too.
        let alone = c.to_string();
        assert_eq!(escape_formula_field(&alone), format!("\"'{c}\""), "{c:?}");
    }
}

#[test]
fn escaped_cells_read_back_with_the_quote_in_front() {
    let cells: Vec<String> = LEADING.iter().map(|c| format!("{c}1+2")).collect();
    let fields: Vec<&str> = cells.iter().map(String::as_str).collect();
    let records = read_str(&escaped(&fields)).unwrap();
    let expected: Vec<String> = cells.iter().map(|cell| format!("'{cell}")).collect();
    assert_eq!(records, [expected]);
}

#[test]
fn cells_that_also_need_quoting_are_quoted_once() {
    let cases = [
        ("=1+2,3", "\"'=1+2,3\""),
        ("=1+2\";=1+2", "\"'=1+2\"\";=1+2\""),
        ("=1+2'\" ;,=1+2", "\"'=1+2'\"\" ;,=1+2\""),
        ("-1\r\n=2", "\"'-1\r\n=2\""),
        ("@x\ny", "\"'@x\ny\""),
        ("\"=quoted\"", "\"\"\"=quoted\"\"\""),
    ];
    for (cell, expected) in cases {
        assert_eq!(escape_formula_field(cell), expected, "{cell:?}");
        assert_eq!(escaped(&[cell]), format!("{expected}\r\n"), "{cell:?}");
    }
}

#[test]
fn empty_cells_stay_empty() {
    assert_eq!(escape_formula_field(""), "");
    assert_eq!(escaped(&["", "=x", ""]), ",\"'=x\",\r\n");
    assert_eq!(escaped(&[""]), "\r\n");
}

#[test]
fn characters_that_are_not_leading_are_unchanged() {
    let cases = [
        ("1-2", "1-2"),
        ("a=b", "a=b"),
        ("x+y", "x+y"),
        ("ada@example.com", "ada@example.com"),
        ("tab\tinside", "tab\tinside"),
        ("a\u{FF1D}b", "a\u{FF1D}b"),
        (" =1+2", " =1+2"),
        ("'=1+2", "'=1+2"),
        ("500", "500"),
        ("a,=b", "\"a,=b\""),
        ("a\n=b", "\"a\n=b\""),
    ];
    for (cell, expected) in cases {
        assert_eq!(escape_formula_field(cell), expected, "{cell:?}");
        assert_eq!(escaped(&[cell]), format!("{expected}\r\n"), "{cell:?}");
    }
}

#[test]
fn option_off_is_byte_identical_to_the_default_writer() {
    // The bytes the 1.0 writer produces for these fields.
    let records: [(&[&str], &str); 5] = [
        (&["=1+2", "-500", "@SUM(A1)"], "=1+2,-500,@SUM(A1)\r\n"),
        (&["+1", "\tx", "\u{FF1D}1"], "+1,\tx,\u{FF1D}1\r\n"),
        (&["\rx", "\ny"], "\"\rx\",\"\ny\"\r\n"),
        (&["=a,b", "=\"q\""], "\"=a,b\",\"=\"\"q\"\"\"\r\n"),
        (&["", "plain"], ",plain\r\n"),
    ];
    let mut default = CsvWriter::new();
    let mut off = CsvWriter::new().with_formula_escape(false);
    let mut expected = String::new();
    for (fields, line) in records {
        assert_eq!(plain(fields), line);
        default.write_record(fields);
        off.write_record(fields);
        expected.push_str(line);
    }
    assert_eq!(default.as_str(), expected);
    assert_eq!(off.into_string(), expected);
    assert_eq!(CsvWriter::default().with_formula_escape(false).as_str(), "");
}

#[test]
fn the_option_applies_to_records_written_after_it() {
    let mut writer = CsvWriter::new();
    writer.write_record(["=1"]);
    let mut writer = writer.with_formula_escape(true);
    writer.write_record(["=1"]);
    let mut writer = writer.with_formula_escape(false);
    writer.write_record(["=1"]);
    assert_eq!(writer.into_string(), "=1\r\n\"'=1\"\r\n=1\r\n");
}

#[test]
fn the_helper_matches_the_writer_on_every_field() {
    let cells = [
        "", "=", "-500", "a,b", "\"", "x", "@a,b", "\u{FF20}", "\n", "1-2",
    ];
    for cell in cells {
        assert_eq!(
            format!("{}\r\n", escape_formula_field(cell)),
            escaped(&[cell]),
            "{cell:?}"
        );
    }
}

#[test]
fn semicolons_are_quoted_for_semicolon_locales() {
    // Excel in locales that use ';' as the list separator splits an unquoted
    // field there, so the text after it would start a new cell.
    let cases = [
        ("a;=1+2", "\"a;=1+2\""),
        ("x;@SUM(A1)", "\"x;@SUM(A1)\""),
        ("a;=cmd|' /C calc'!A0", "\"a;=cmd|' /C calc'!A0\""),
    ];
    for (cell, expected) in cases {
        assert_eq!(escape_formula_field(cell), expected, "{cell:?}");
        let line = format!("{expected}\r\n");
        assert_eq!(escaped(&[cell]), line, "{cell:?}");
        // The cell reads back unchanged, as one field.
        assert_eq!(read_str(&line).unwrap(), [[cell]], "{cell:?}");
        assert_eq!(
            read_str(&escaped(&[cell, "next"])).unwrap(),
            [[cell, "next"]],
            "{cell:?}"
        );
    }
    // The default writer still leaves them unquoted.
    assert_eq!(plain(&["a;=1+2"]), "a;=1+2\r\n");
}
