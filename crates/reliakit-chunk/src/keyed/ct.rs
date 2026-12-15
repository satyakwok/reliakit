//! Source check for the branch-free code.
//!
//! The field arithmetic, the rolling update and the block encoding must not
//! branch, loop, index or return early on secret values. This test reads their
//! source up to the end marker and rejects the constructs that would. It is the
//! first of two checks; the second, in CI, looks for conditional branches in
//! the compiled code (`.github/scripts/ct_check.py`).

/// Entry points that make the compiler emit the checked functions as separate
/// symbols. Compiled only with `--cfg reliakit_ct_check`, which the CI job
/// sets; never part of the public API.
#[cfg(reliakit_ct_check)]
pub mod symbols {
    use super::super::{field, window};

    /// Calls every field function.
    pub fn field_ops(a: u64, b: u64, wide: u128) -> u64 {
        field::add(field::sub(field::mul(a, b), b), field::reduce(wide))
    }

    /// Calls the rolling update and the block encoding.
    pub fn window_ops(bytes: &[u8], k: u64, k_w: u64) -> [u8; 16] {
        let mut state = window::Window::new();
        for &byte in bytes {
            state.update(byte, k, k_w);
        }
        window::block(state.state())
    }
}

#[cfg(test)]
mod tests {
    use std::string::String;
    use std::vec::Vec;

    /// The file as checked out, with Windows line endings made `\n`.
    fn source(text: &str) -> String {
        text.replace("\r\n", "\n")
    }

    /// The code before the end marker, without comments and attributes.
    fn code(source: &str) -> String {
        let end = source
            .find("// END OF CONSTANT-TIME CODE")
            .unwrap_or(source.len());
        source[..end]
            .lines()
            .map(|line| line.split("//").next().unwrap_or_default().trim())
            .filter(|line| !line.starts_with("#["))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn words(code: &str) -> Vec<&str> {
        code.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter(|w| !w.is_empty())
            .collect()
    }

    const FORBIDDEN_WORDS: [&str; 7] = ["if", "match", "while", "for", "loop", "return", "else"];

    #[test]
    fn field_has_no_branches_loops_indexing_or_early_exits() {
        let code = code(&source(include_str!("field.rs")));
        for word in words(&code) {
            assert!(!FORBIDDEN_WORDS.contains(&word), "`{word}` in field.rs");
        }
        assert!(!code.contains('?'), "`?` in field.rs");
        assert!(!code.contains('['), "indexing in field.rs");
        assert!(
            !code.contains("&&") && !code.contains("||"),
            "short-circuit in field.rs"
        );
    }

    /// The text of `name` from its signature to `end`, the line that closes it.
    fn body<'a>(source: &'a str, name: &str, end: &str) -> &'a str {
        let start = source.find(name).unwrap();
        &source[start..start + source[start..].find(end).unwrap()]
    }

    #[test]
    fn window_update_and_block_have_no_branches() {
        let source = &source(include_str!("window.rs"));
        // `update` is a method (closes at 4 spaces), `block` a free function.
        for (name, end) in [("fn update", "\n    }\n"), ("fn block", "\n}\n")] {
            let body = code(body(source, name, end));
            for word in words(&body) {
                assert!(
                    !FORBIDDEN_WORDS.contains(&word),
                    "`{word}` in window.rs {name}"
                );
            }
            assert!(!body.contains('?') && !body.contains("&&") && !body.contains("||"));
        }
        // The only indexing in `update` is by the byte counter, which is public.
        let update = body(source, "fn update", "\n    }\n");
        for (at, _) in update.match_indices('[') {
            assert_eq!(&update[at..at + 6], "[slot]", "unexpected index in update");
        }
    }

    #[test]
    fn crlf_sources_are_scanned_like_lf_ones() {
        let lf = include_str!("window.rs").replace("\r\n", "\n");
        let crlf = lf.replace('\n', "\r\n");
        assert_eq!(source(&crlf), lf);
        assert_eq!(code(&source(&crlf)), code(&lf));
    }

    #[test]
    fn the_scan_sees_forbidden_words() {
        let sample = "fn f(x: u64) -> u64 { if x > 1 { return 2 } x }";
        assert!(words(&code(sample)).contains(&"if"));
        assert!(code("let a = 1; // if this\n// END OF CONSTANT-TIME CODE\nif").contains("let a"));
        assert!(!code("let a = 1; // if this\n// END OF CONSTANT-TIME CODE\nif").contains("if"));
    }
}
