//! The demo at the top of the README is `examples/llm_stream.rs`, exactly.

const README: &str = include_str!("../README.md");
const EXAMPLE: &str = include_str!("../examples/llm_stream.rs");

#[test]
fn the_readme_demo_is_the_llm_stream_example() {
    // Git may check the README out with CRLF line endings (on Windows), while
    // `*.rs` is always LF.
    let readme = README.replace("\r\n", "\n");
    let marker = "<!-- examples/llm_stream.rs -->\n```rust\n";
    let start = readme.find(marker).expect("README marker") + marker.len();
    let end = start
        + readme[start..]
            .find("\n```\n")
            .expect("end of the README block")
        + 1;
    assert_eq!(
        &readme[start..end],
        EXAMPLE,
        "README demo differs from examples/llm_stream.rs"
    );
}
