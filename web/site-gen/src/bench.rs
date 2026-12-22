//! Benchmark numbers, read from BENCHMARKS.md at build time.

/// The workloads the page shows, in the order of `Text::bench`.
pub const WORKLOADS: [&str; 5] = [
    "ratelimit::try_acquire_one (allow)",
    "ratelimit::try_acquire_one (deny)",
    "primitives::Uuid::parse",
    "primitives::HttpUrl::try_from",
    "primitives::Email::try_from",
];

/// Finds each workload's `ns/call` figure. A workload must appear on exactly
/// one line, as its name, spaces, a number and `ns/call`.
pub fn read(markdown: &str) -> Result<[String; 5], String> {
    let mut out: [String; 5] = Default::default();
    for (slot, name) in out.iter_mut().zip(WORKLOADS) {
        let mut found = Vec::new();
        for line in markdown.lines() {
            let Some(rest) = line.trim().strip_prefix(name) else {
                continue;
            };
            let mut words = rest.split_whitespace();
            let (Some(number), Some("ns/call"), None) = (words.next(), words.next(), words.next())
            else {
                continue;
            };
            if is_decimal(number) {
                found.push(number.to_string());
            }
        }
        match found.as_slice() {
            [one] => *slot = format!("{one} ns"),
            [] => return Err(format!("BENCHMARKS.md has no ns/call figure for `{name}`")),
            _ => {
                return Err(format!(
                    "BENCHMARKS.md has more than one figure for `{name}`"
                ));
            }
        }
    }
    Ok(out)
}

fn is_decimal(text: &str) -> bool {
    let mut parts = text.split('.');
    let whole = parts.next().unwrap_or("");
    let frac = parts.next();
    parts.next().is_none()
        && !whole.is_empty()
        && whole.bytes().all(|b| b.is_ascii_digit())
        && frac.is_none_or(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
```
primitives::Uuid::parse                   39.1 ns/call
primitives::Email::try_from              124.3 ns/call
primitives::Email::try_from (reject)      75.2 ns/call
primitives::HttpUrl::try_from            103.5 ns/call
ratelimit::try_acquire_one (allow)         8.2 ns/call
ratelimit::try_acquire_one (deny)          4.6 ns/call
```
";

    #[test]
    fn reads_each_figure_once() {
        let numbers = read(SAMPLE).unwrap();
        assert_eq!(
            numbers,
            ["8.2 ns", "4.6 ns", "39.1 ns", "103.5 ns", "124.3 ns"]
        );
    }

    #[test]
    fn a_missing_figure_fails() {
        let without = SAMPLE.replace("primitives::Uuid::parse", "primitives::Uuid::other");
        assert!(read(&without).unwrap_err().contains("Uuid::parse"));
        let broken = SAMPLE.replace("39.1 ns/call", "fast ns/call");
        assert!(read(&broken).is_err());
    }

    #[test]
    fn a_repeated_figure_fails() {
        let twice = format!("{SAMPLE}primitives::Uuid::parse   40.0 ns/call\n");
        assert!(read(&twice).unwrap_err().contains("more than one"));
    }

    #[test]
    fn the_repository_file_has_every_figure() {
        let file = include_str!("../../../BENCHMARKS.md");
        assert!(read(file).is_ok());
    }
}
