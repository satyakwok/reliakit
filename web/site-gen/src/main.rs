//! Builds the reliakit landing page into an mdBook output directory.
//!
//! ```text
//! reliakit-site-gen --out <dir> --assets <dir> --wasm <file> --benchmarks <file>
//!                   [--fixture <file>]
//! ```
//!
//! Writes `index.html` (English), `id/index.html` (Indonesian), the files in
//! `site/`, `sitemap.xml` and `robots.txt`. The mdBook `index.html` is
//! replaced; every other file of the book is left as it is. Standard library
//! only.

#![forbid(unsafe_code)]

mod bench;
mod demo;
mod page;
mod text;
mod wasm;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Pages the sitemap leaves out: mdBook's helper pages.
const NOT_IN_SITEMAP: [&str; 3] = ["404.html", "print.html", "toc.html"];

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

struct Args {
    out: PathBuf,
    assets: PathBuf,
    wasm: PathBuf,
    benchmarks: PathBuf,
    fixture: Option<PathBuf>,
}

fn parse(args: Vec<String>) -> Result<Args, String> {
    let mut map = BTreeMap::new();
    let mut it = args.into_iter();
    while let Some(flag) = it.next() {
        let value = it.next().ok_or(format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--out" | "--assets" | "--wasm" | "--benchmarks" | "--fixture" => {
                map.insert(flag, PathBuf::from(value));
            }
            _ => return Err(format!("unknown option {flag}")),
        }
    }
    let mut need = |k: &str| map.remove(k).ok_or(format!("missing {k}"));
    Ok(Args {
        out: need("--out")?,
        assets: need("--assets")?,
        wasm: need("--wasm")?,
        benchmarks: need("--benchmarks")?,
        fixture: map.remove("--fixture"),
    })
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn read_text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// FNV-1a, to name files by their content so a new build is never served
/// from an old cache.
fn hash(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:08x}", h >> 32)
}

/// Every character the page shows must be in the font subsets: printable
/// ASCII. Fails on the first other character.
fn check_charset(name: &str, text: &str) -> Result<(), String> {
    for (line, content) in text.lines().enumerate() {
        if let Some(c) = content
            .chars()
            .find(|&c| !(' '..='~').contains(&c) && c != '\t')
        {
            return Err(format!(
                "{name}:{}: character U+{:04X} is not in the font subsets",
                line + 1,
                c as u32
            ));
        }
    }
    Ok(())
}

fn run(args: Vec<String>) -> Result<(), String> {
    let a = parse(args)?;
    if !a.out.is_dir() {
        return Err(format!("{} is not a directory", a.out.display()));
    }

    let bench = bench::read(&read_text(&a.benchmarks)?)?;
    let wasm_bytes = read(&a.wasm)?;
    wasm::check(&wasm_bytes).map_err(|e| format!("{}: {e}", a.wasm.display()))?;

    // site/ and id/ belong to this generator: start them empty, so no file
    // of an older build stays behind.
    for dir in ["site", "id"] {
        let path = a.out.join(dir);
        if path.is_dir() {
            fs::remove_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    let site = a.out.join("site");
    let wasm_name = format!("demo.{}.wasm", hash(&wasm_bytes));
    write(&site.join(&wasm_name), &wasm_bytes)?;

    let css = read_text(&a.assets.join("site.css"))? + &page::grid_css();
    let css_name = format!("site.{}.css", hash(css.as_bytes()));
    write(&site.join(&css_name), css.as_bytes())?;

    let js_template = read_text(&a.assets.join("site.js"))?;
    for marker in ["\"@@TEXT@@\"", "\"@@WASM@@\""] {
        if js_template.matches(marker).count() != 1 {
            return Err(format!("site.js must contain {marker} exactly once"));
        }
    }
    let table = format!(
        "{{en:{},id:{}}}",
        page::js_text(&text::EN),
        page::js_text(&text::ID)
    );
    let js = js_template
        .replace("\"@@TEXT@@\"", &table)
        .replace("\"@@WASM@@\"", &format!("\"/site/{wasm_name}\""));
    check_charset("site.js", &js)?;
    let js_name = format!("site.{}.js", hash(js.as_bytes()));
    write(&site.join(&js_name), js.as_bytes())?;

    for file in ["theme.js", "noscript.css", "favicon.svg", "og.png"] {
        write(&site.join(file), &read(&a.assets.join(file))?)?;
    }
    let fonts = a.assets.join("fonts");
    let mut font_files: Vec<_> = fs::read_dir(&fonts)
        .map_err(|e| format!("{}: {e}", fonts.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "woff2" || x == "txt"))
        .collect();
    font_files.sort();
    for f in &font_files {
        let name = f.file_name().unwrap_or_default();
        write(&site.join("fonts").join(name), &read(f)?)?;
    }
    for f in page::PRELOAD_FONTS {
        if !fonts.join(format!("{f}.woff2")).is_file() {
            return Err(format!("missing font {f}.woff2"));
        }
    }

    for t in [&text::EN, &text::ID] {
        let html = page::render(t, &bench, &css_name, &js_name);
        check_charset(&format!("{}index.html", t.path), &html)?;
        write(
            &a.out
                .join(t.path.trim_start_matches('/'))
                .join("index.html"),
            html.as_bytes(),
        )?;
    }

    write(&a.out.join("sitemap.xml"), sitemap(&a.out)?.as_bytes())?;
    let robots = format!(
        "User-agent: *\nAllow: /\n\nSitemap: {}/sitemap.xml\n",
        page::SITE
    );
    write(&a.out.join("robots.txt"), robots.as_bytes())?;

    if let Some(path) = a.fixture {
        write(&path, demo::fixture(&text::EN, &text::ID).as_bytes())?;
    }
    println!("site written to {}", a.out.display());
    Ok(())
}

/// Every page of the site: both landing pages, with their language
/// alternates, then the book's pages.
fn sitemap(out: &Path) -> Result<String, String> {
    let mut pages = Vec::new();
    collect(out, out, &mut pages)?;
    pages.sort();
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\" xmlns:xhtml=\"http://www.w3.org/1999/xhtml\">\n",
    );
    let alternates = format!(
        "<xhtml:link rel=\"alternate\" hreflang=\"en\" href=\"{0}/\"/><xhtml:link rel=\"alternate\" hreflang=\"id\" href=\"{0}/id/\"/><xhtml:link rel=\"alternate\" hreflang=\"x-default\" href=\"{0}/\"/>",
        page::SITE
    );
    for path in ["/", "/id/"] {
        xml += &format!("<url><loc>{}{path}</loc>{alternates}</url>\n", page::SITE);
    }
    for p in pages {
        xml += &format!("<url><loc>{}/{}</loc></url>\n", page::SITE, page::esc(&p));
    }
    xml += "</urlset>\n";
    Ok(xml)
}

fn collect(root: &Path, dir: &Path, pages: &mut Vec<String>) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            collect(root, &path, pages)?;
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        let name = rel.rsplit('/').next().unwrap_or("");
        if rel.ends_with(".html") && name != "index.html" && !NOT_IN_SITEMAP.contains(&name) {
            pages.push(rel);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_stable() {
        assert_eq!(hash(b""), "cbf29ce4");
        assert_ne!(hash(b"a"), hash(b"b"));
    }

    #[test]
    fn charset_allows_ascii_only() {
        assert!(check_charset("x", "plain text\n\twith tab").is_ok());
        let err = check_charset("x", "ok\nnot \u{e9} ok").unwrap_err();
        assert!(err.contains("x:2") && err.contains("U+00E9"));
    }

    #[test]
    fn options_are_required() {
        assert!(parse(vec!["--out".into()]).is_err());
        assert!(parse(vec!["--bad".into(), "x".into()]).is_err());
        let a = parse(
            [
                "--out",
                "o",
                "--assets",
                "a",
                "--wasm",
                "w",
                "--benchmarks",
                "b",
            ]
            .map(String::from)
            .to_vec(),
        )
        .unwrap();
        assert!(a.fixture.is_none());
    }

    #[test]
    fn both_pages_render_in_the_font_subsets() {
        let bench = bench::read(include_str!("../../../BENCHMARKS.md")).unwrap();
        for t in [&text::EN, &text::ID] {
            let html = page::render(t, &bench, "site.css", "site.js");
            check_charset(t.path, &html).unwrap();
            assert!(!html.contains("style=") && !html.contains("<style"));
            assert!(html.contains("<script src=\"/site/theme.js\"></script>"));
            assert!(html.matches("<script").count() == 2);
        }
    }
}
