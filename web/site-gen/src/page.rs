//! The HTML of one language page.
//!
//! No inline script or style: positions on the timeline are classes from
//! `grid_css`, and the script sets the rest through the CSSOM.

use crate::demo::{self, CIRCUIT_DOWN, END, Kind, STEP};
use crate::text::{NEED_CRATES, Text, USED_IN};
use std::fmt::Write as _;

pub const SITE: &str = "https://reliakit.satyakwok.dev";
pub const REPO: &str = "https://github.com/satyakwok/reliakit";

/// The logo, from the prototype. The orange mark keeps its colour.
const LOGO: &str = r##"<svg class="logo" width="38" height="28" viewBox="294 330 702 517" aria-hidden="true" focusable="false"><path fill="currentColor" fill-rule="evenodd" d="M294 330H695C790 332 875 445 875 541H957C947 575 930 607 905 636L855 619C848 632 840 643 831 652L995 845H914L780 681L756 689L883 845H698L526 650V846H382V420ZM526 448V572H668A62 62 0 0 0 668 448Z"/><path fill="#ff8a00" d="M808 330C895 332 970 405 963 507H909C910 455 885 412 852 403Z"/></svg>"##;

/// Fonts preloaded because the first screen uses them.
pub const PRELOAD_FONTS: [&str; 4] = [
    "inter-400",
    "inter-600",
    "inter-tight-700",
    "jetbrains-mono-400",
];

/// Escapes text for an HTML text node or a double-quoted attribute.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            c => out.push(c),
        }
    }
    out
}

/// Class for a position on the timeline, `at` in ms on the 100 ms grid.
fn at(ms: u32) -> String {
    format!("at{}", ms / STEP)
}

/// Class for a width on the timeline, in ms on the 100 ms grid.
fn wd(ms: u32) -> String {
    format!("w{}", ms / STEP)
}

/// The CSS for the timeline grid: one class per call position and width.
pub fn grid_css() -> String {
    let mut css = String::new();
    let steps = END / STEP;
    for n in 0..=steps {
        let pct = f64::from(n) * 100.0 / f64::from(steps);
        let _ = writeln!(css, ".at{n}{{left:{pct:.4}%}}");
    }
    for n in 1..=steps {
        let pct = f64::from(n) * 100.0 / f64::from(steps);
        let _ = writeln!(css, ".w{n}{{width:{pct:.4}%}}");
    }
    let pct = |ms: u32| f64::from(ms) * 100.0 / f64::from(END);
    let (a, b) = CIRCUIT_DOWN;
    let _ = writeln!(
        css,
        ".down-circuit{{left:{:.4}%;width:{:.4}%}}",
        pct(a),
        pct(b - a)
    );
    let (a, b) = demo::RETRY_DOWN;
    let _ = writeln!(
        css,
        ".down-retry{{left:{:.4}%;width:{:.4}%}}",
        pct(a),
        pct(b - a)
    );
    css
}

/// One mark on the calls row.
fn mark(kind: Kind, at_ms: u32, now: u32) -> String {
    let shape = match kind {
        Kind::Ok => r#"<circle cx="12" cy="12" r="6"/>"#,
        Kind::Failed => r#"<path d="M6 6L18 18M18 6L6 18"/>"#,
        Kind::Rejected => r#"<path d="M6 12H18"/>"#,
    };
    let kind = match kind {
        Kind::Ok => "ok",
        Kind::Failed => "fail",
        Kind::Rejected => "no",
    };
    let past = if at_ms <= now { "" } else { " later" };
    format!(
        r#"<svg class="mark {kind} {}{past}" width="24" height="24" viewBox="0 0 24 24" focusable="false">{shape}</svg>"#,
        at(at_ms)
    )
}

/// A breaker-state span on the bottom row.
fn span(from: u32, to: u32, label: &str, now: u32) -> String {
    let open = label == "Open";
    let past = from <= now;
    let mut class = format!("span {} {}", at(from), wd(to - from));
    if open {
        class += " open";
    }
    if open && past {
        class += " hot";
    }
    if !past && !open {
        class += " later";
    }
    let text = if to - from <= STEP { "" } else { label };
    format!(r#"<div class="{class}">{}</div>"#, esc(text))
}

/// A group of choice buttons in the panel.
fn choices(label: &str, key: &str, values: &[String], on: &str) -> String {
    let mut out = format!(
        r#"<div class="choice" role="group" aria-label="{0}"><div class="choice-label" aria-hidden="true">{0}</div><div class="choice-row">"#,
        esc(label)
    );
    for v in values {
        let _ = write!(
            out,
            r#"<button type="button" class="pick" data-key="{key}" data-value="{0}" aria-pressed="{1}">{0}</button>"#,
            esc(v),
            v == on
        );
    }
    out + "</div></div>"
}

fn strings<T: ToString>(values: &[T]) -> Vec<String> {
    values.iter().map(ToString::to_string).collect()
}

/// The demo panel, showing the finished circuit breaker run.
fn panel(t: &Text) -> String {
    let (threshold, cooldown, now) = (3, 500, END);
    let calls = demo::circuit_calls(threshold, cooldown);
    let mut h = String::new();
    let _ = write!(
        h,
        r#"<div class="panel" id="demo" role="region" aria-label="{}">"#,
        esc(t.demo_name)
    );

    // Crate choice.
    let _ = write!(
        h,
        r#"<div class="tabs live" role="group" aria-label="{}">"#,
        esc(t.pick_demo)
    );
    for (id, label) in [
        ("circuit", "Circuit breaker"),
        ("retry", "Retry"),
        ("limit", "Rate limiter"),
        ("secret", "Secret"),
    ] {
        let _ = write!(
            h,
            r#"<button type="button" class="tab" data-tab="{id}" aria-pressed="{}">{label}</button>"#,
            id == "circuit"
        );
    }
    h += "</div>";

    // Timeline and log share one place, so switching between them keeps the
    // panel's height.
    h += r#"<div class="stack stage">"#;
    h += r#"<div class="timed" data-view="timed"><div class="rows" aria-hidden="true">"#;
    let _ = write!(
        h,
        r#"<div class="row-label" data-row="0">{}</div>"#,
        esc(t.service)
    );
    let _ = write!(
        h,
        r#"<div class="track service"><div class="down down-circuit"><span>{}</span></div><div class="levels"></div></div>"#,
        esc(t.down)
    );
    let _ = write!(
        h,
        r#"<div class="row-label" data-row="1">{}</div><div class="track calls">"#,
        esc(t.calls)
    );
    for c in &calls {
        h += &mark(c.kind, c.at, now);
    }
    let _ = write!(
        h,
        r#"</div><div class="row-label" data-row="2">{}</div><div class="track spans">"#,
        esc(t.state)
    );
    for s in demo::circuit_spans(&calls) {
        h += &span(s.from, s.to, &s.label, now);
    }
    let _ = write!(h, r#"</div><div class="now {}"></div></div>"#, at(now));
    let _ = write!(
        h,
        r#"<div class="scrub live"><input type="range" class="slider" min="0" max="{END}" step="10" value="{now}" aria-label="{}" aria-valuetext="{now} ms"></div>"#,
        esc(t.slider)
    );
    let _ = write!(
        h,
        r#"<div class="playrow"><button type="button" class="play live">{}</button><div class="clock">now = <span class="num" data-now>{now}</span> ms</div></div>"#,
        esc(t.replay)
    );
    h += "</div>";
    let _ = write!(
        h,
        r#"<div class="log" data-view="secret" data-off inert><div class="row-label">{}</div><div class="log-lines"><div>INFO  connecting to payments</div><div>DEBUG api key: <span class="leak safe">{}</span></div><div>INFO  connected</div></div></div>"#,
        esc(t.log_title),
        esc(&demo::log_line(1))
    );
    h += "</div>";

    // The story: every text it can show is laid out, hidden, in the same
    // place, so the box is as tall as the longest one.
    h += r#"<div class="stack story">"#;
    for s in demo::all_stories(t) {
        let _ = write!(h, r#"<p class="sizer" aria-hidden="true">{}</p>"#, esc(&s));
    }
    let _ = write!(
        h,
        r#"<p class="story-now" data-story>{}</p></div>"#,
        esc(&demo::circuit_story(t, threshold, &calls, now))
    );

    // The code, likewise.
    h += r#"<div class="code-box"><div class="stack">"#;
    for c in demo::all_codes() {
        let _ = write!(
            h,
            r#"<pre class="sizer" aria-hidden="true">{}<span class="hl">{}</span>{}</pre>"#,
            esc(&c[0]),
            esc(&c[1]),
            esc(&c[2])
        );
    }
    let c = demo::code("circuit", threshold, cooldown, "", "", now);
    let _ = write!(
        h,
        r#"<pre class="code-now" data-code><code>{}<span class="hl">{}</span>{}</code></pre></div></div>"#,
        esc(&c[0]),
        esc(&c[1]),
        esc(&c[2])
    );

    // The settings of all four demos, stacked; only the current one shows.
    h += r#"<div class="stack controls live">"#;
    let sets = [
        (
            "circuit",
            vec![
                choices(t.failures, "threshold", &strings(&demo::THRESHOLDS), "3"),
                choices(t.cooldown, "cooldown", &strings(&demo::COOLDOWNS), "500"),
            ],
        ),
        (
            "retry",
            vec![choices(
                t.backoff,
                "backoff",
                &strings(&demo::BACKOFFS),
                "exponential",
            )],
        ),
        (
            "limit",
            vec![
                choices(t.capacity, "capacity", &strings(&demo::CAPACITIES), "3"),
                choices(t.refill, "refill", &strings(&demo::REFILLS), "200"),
            ],
        ),
        (
            "secret",
            vec![choices(t.kind, "wrapped", &strings(&demo::KINDS), "Secret")],
        ),
    ];
    for (tab, groups) in sets {
        let off = if tab == "circuit" {
            ""
        } else {
            " data-off inert"
        };
        let _ = write!(
            h,
            r#"<div class="set" data-set="{tab}"{off}>{}</div>"#,
            groups.concat()
        );
    }
    h += "</div>";
    let _ = write!(
        h,
        r#"<div class="sr-only" aria-live="polite" data-announce></div>"#
    );
    h += "</div>";
    h
}

/// The "Used in" section: a list with one link per project, its mark in a
/// tile on the left, and its name, sentence and address on the right.
fn used_in(t: &Text) -> String {
    let mut h = format!(
        "<section class=\"used\" id=\"used\" aria-labelledby=\"used-h\"><div class=\"wrap\">\n<h2 id=\"used-h\">{}</h2>\n<ul class=\"used-list\">",
        esc(t.used)
    );
    for p in &USED_IN {
        let (text, url) = if t.lang == "id" { p.id } else { p.en };
        let logo = p.logo.replacen(
            "<svg ",
            "<svg class=\"used-mark\" aria-hidden=\"true\" focusable=\"false\" ",
            1,
        );
        let _ = write!(
            h,
            r#"<li><a class="used-card" href="{}"><span class="used-tile">{logo}</span><span class="used-body"><span class="used-name">{}</span><span class="used-text">{}</span><span class="used-address">{}</span></span></a></li>"#,
            esc(url),
            esc(p.name),
            esc(text),
            esc(p.address)
        );
    }
    h += "</ul>\n</div></section>\n";
    h
}

/// Renders one language page.
pub fn render(t: &Text, bench: &[String; 5], css: &str, js: &str) -> String {
    let url = format!("{SITE}{}", t.path);
    let other = format!("{SITE}{}", t.other_path);
    let (en_url, id_url) = if t.lang == "en" {
        (&url, &other)
    } else {
        (&other, &url)
    };
    let mut h = String::new();
    let _ = write!(
        h,
        r##"<!doctype html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; font-src 'self'; img-src 'self'; connect-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'none'">
<meta name="referrer" content="strict-origin-when-cross-origin">
<title>{title}</title>
<meta name="description" content="{desc}">
<link rel="canonical" href="{url}">
<link rel="alternate" hreflang="en" href="{en_url}">
<link rel="alternate" hreflang="id" href="{id_url}">
<link rel="alternate" hreflang="x-default" href="{en_url}">
<meta name="color-scheme" content="light dark">
<meta name="theme-color" media="(prefers-color-scheme: light)" content="#ffffff">
<meta name="theme-color" media="(prefers-color-scheme: dark)" content="#081424">
<meta property="og:type" content="website">
<meta property="og:site_name" content="Reliakit">
<meta property="og:title" content="{title}">
<meta property="og:description" content="{desc}">
<meta property="og:url" content="{url}">
<meta property="og:image" content="{SITE}/site/og.png">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="Reliakit">
<meta property="og:locale" content="{locale}">
<meta name="twitter:card" content="summary_large_image">
<link rel="icon" href="/site/favicon.svg" type="image/svg+xml">
"##,
        lang = t.lang,
        title = esc(t.title),
        desc = esc(t.description),
        locale = if t.lang == "en" { "en_US" } else { "id_ID" },
    );
    for f in PRELOAD_FONTS {
        let _ = writeln!(
            h,
            r#"<link rel="preload" href="/site/fonts/{f}.woff2" as="font" type="font/woff2" crossorigin>"#
        );
    }
    let _ = write!(
        h,
        r##"<link rel="stylesheet" href="/site/{css}">
<noscript><link rel="stylesheet" href="/site/noscript.css"></noscript>
<script src="/site/theme.js"></script>
<script type="module" src="/site/{js}"></script>
</head>
<body>
<a class="skip" href="#main">{skip}</a>
<div class="page">
<header class="top"><div class="wrap top-in">
<a class="brand" href="{path}">{LOGO}<span>Reliakit</span></a>
<div class="top-links">
<nav aria-label="{nav}"><a href="#crates">Crates</a><a href="/introduction.html">Docs</a><a href="{REPO}">GitHub</a></nav>
<div class="top-tools"><a class="lang" href="{other_path}" hreflang="{other_lang}" lang="{other_lang}" aria-label="{other_name}">{other_label}</a><button type="button" class="theme js-only" data-dark="{dark}" data-light="{light}" data-dark-name="{dark_name}" data-light-name="{light_name}" aria-label="{dark_name}">{dark}</button></div>
</div>
</div></header>
<main id="main">
<section class="wrap hero" id="top">
<div class="intro">
<h1>{h1}</h1>
<p class="lead">{lead}</p>
<div class="actions">
<div class="add"><code><span class="sizer" aria-hidden="true">cargo add <span class="nb">reliakit-ratelimit</span></span><span data-add-now>cargo add <span class="nb" data-add-crate>reliakit-circuit</span></span></code><button type="button" class="copy js-only" data-copy="{copy}" data-copied="{copied}" aria-label="{copy_name}">{copy}</button></div>
<a class="button" href="/introduction.html">{docs}</a>
</div>
</div>
"##,
        skip = esc(t.skip),
        path = t.path,
        nav = esc(t.main_nav),
        other_path = t.other_path,
        other_lang = t.other_lang,
        other_name = esc(t.other_name),
        other_label = esc(t.other_label),
        dark = esc(t.dark),
        light = esc(t.light),
        dark_name = esc(t.dark_name),
        light_name = esc(t.light_name),
        h1 = esc(t.h1),
        lead = esc(t.lead),
        copy = esc(t.copy),
        copied = esc(t.copied),
        copy_name = esc(t.copy_name),
        docs = esc(t.docs),
    );
    h += &panel(t);
    h += r#"<dl class="specs">"#;
    for (k, v) in t.specs {
        let _ = write!(h, "<div><dt>{}</dt><dd>{}</dd></div>", esc(k), esc(v));
    }
    h += "</dl>\n</section>\n";

    let _ = write!(
        h,
        r#"<section class="crates" id="crates" aria-labelledby="crates-h"><div class="wrap">
<h2 id="crates-h">{}</h2>
<ul class="needs">"#,
        esc(t.need)
    );
    for (need, krate) in t.needs.iter().zip(NEED_CRATES) {
        let _ = write!(
            h,
            r#"<li><a href="https://docs.rs/reliakit-{krate}"><span>{}</span><code>reliakit-{krate}</code></a></li>"#,
            esc(need)
        );
    }
    h += "</ul>\n</div></section>\n";

    h += &used_in(t);

    let _ = write!(
        h,
        r#"<section class="band" aria-labelledby="check-h"><div class="wrap split">
<div>
<h2 id="check-h">{check}</h2>
<p class="soft">{check_text}</p>
<pre class="term">cargo tree -p reliakit --all-features
cargo bench -p reliakit-benches</pre>
<div class="links"><a href="{REPO}/actions/workflows/ci.yml">CI</a><a href="https://codecov.io/gh/satyakwok/reliakit">Coverage</a><a href="https://scorecard.dev/viewer/?uri=github.com/satyakwok/reliakit">OpenSSF Scorecard</a></div>
</div>
<div>
<dl class="bench">"#,
        check = esc(t.check),
        check_text = esc(t.check_text),
    );
    for (k, v) in t.bench.iter().zip(bench) {
        let _ = write!(h, "<div><dt>{}</dt><dd>{}</dd></div>", esc(k), esc(v));
    }
    let _ = write!(
        h,
        r#"</dl>
<p class="note">{note}</p>
</div>
</div></section>
<section class="agents" id="agents" aria-labelledby="agents-h"><div class="wrap split">
<div>
<h2 id="agents-h">{agent}</h2>
<p class="soft">{agent_text}</p>
</div>
<div>
<pre class="term">npx skills add satyakwok/reliakit</pre>
<div class="links"><a href="/llms.txt">llms.txt</a><a href="/llms-full.txt">llms-full.txt</a><a href="/ai-agents.html">{rules}</a></div>
</div>
</div></section>
</main>
<footer class="foot"><div class="wrap foot-in">
<p>{foot}</p>
<p class="links"><a href="https://crates.io/crates/reliakit">crates.io</a><a href="https://docs.rs/reliakit">docs.rs</a><a href="{REPO}/blob/main/SECURITY.md">{security}</a></p>
</div></footer>
</div>
</body>
</html>
"#,
        note = esc(t.bench_note),
        agent = esc(t.agent),
        agent_text = esc(t.agent_text),
        rules = esc(t.rules),
        foot = esc(t.foot),
        security = esc(t.security),
    );
    h
}

/// The page script's text table for this language, as JavaScript.
pub fn js_text(t: &Text) -> String {
    use crate::demo::json_str as s;
    let pairs = [
        ("lang", t.lang),
        ("play", t.play),
        ("pause", t.pause),
        ("replay", t.replay),
        ("down", t.down),
        ("service", t.service),
        ("calls", t.calls),
        ("state", t.state),
        ("waits", t.waits),
        ("tokens", t.tokens),
        ("requests", t.requests),
        ("answer", t.answer),
        ("rejected", t.s_rejected),
        ("probeOk", t.s_probe_ok),
        ("probeFail", t.s_probe_fail),
        ("failOne", t.s_fail_one),
        ("failMany", t.s_fail_many),
        ("ok", t.s_ok),
        ("retryFail", t.s_retry_fail),
        ("retryOk", t.s_retry_ok),
        ("retryEnd", t.s_retry_end),
        ("allow", t.s_allow),
        ("deny", t.s_deny),
        ("plain", t.s_plain),
        ("secret", t.s_secret),
    ];
    let body: Vec<String> = pairs.iter().map(|(k, v)| format!("{k}:{}", s(v))).collect();
    format!("{{{}}}", body.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_markup() {
        assert_eq!(
            esc(r#"<a href="x">&</a>"#),
            "&lt;a href=&quot;x&quot;&gt;&amp;&lt;/a&gt;"
        );
    }

    #[test]
    fn the_grid_covers_every_call() {
        let css = grid_css();
        assert!(css.contains(".at0{left:0.0000%}"));
        assert!(css.contains(".at14{left:100.0000%}"));
        assert!(css.contains(".w14{width:100.0000%}"));
        assert!(css.contains(".down-circuit{left:10.7143%;width:50.0000%}"));
    }

    /// The "Used in" section of a rendered page.
    fn used_section(html: &str) -> &str {
        let start = html.find("<section class=\"used\"").expect("used section");
        let end = start + html[start..].find("</section>").expect("section end");
        &html[start..end]
    }

    #[test]
    fn the_used_in_section_links_srsendd_in_both_languages() {
        let bench: [String; 5] = Default::default();
        for (t, heading, url, text) in [
            (
                &crate::text::EN,
                "Used in",
                "https://srsendd.sentrixgroup.id/",
                "Send files straight from one device to another. Open source, still in testing.",
            ),
            (
                &crate::text::ID,
                "Dipakai di",
                "https://srsendd.sentrixgroup.id/id/",
                "Kirim file langsung antar perangkat. Open source, masih tahap uji.",
            ),
        ] {
            let html = render(t, &bench, "", "");
            let used = used_section(&html);
            assert!(used.contains(&format!(">{heading}</h2>")), "{}", t.lang);
            assert!(used.contains(r#"<ul class="used-list"><li><a class="used-card""#));
            assert_eq!(used.matches("<a ").count(), 1, "one link per project");
            assert!(used.contains(&format!(r#"href="{url}""#)), "{}", t.lang);
            assert!(used.contains(r#"<span class="used-name">srsendd</span>"#));
            assert!(used.contains(&format!(r#"<span class="used-text">{text}</span>"#)));
            assert!(used.contains(r#"<span class="used-address">srsendd.sentrixgroup.id</span>"#));
        }
    }

    #[test]
    fn the_used_in_section_has_no_crate_list_and_no_external_image() {
        let html = render(&crate::text::EN, &Default::default(), "", "");
        let used = used_section(&html);
        assert!(
            !used.contains("used-crates") && !used.contains("docs.rs") && !used.contains("<code")
        );
        assert!(!used.contains("<img") && !used.contains("<image") && !used.contains("src="));
        assert!(!used.contains("style") && !used.contains("xlink:href"));
        assert!(used.contains(
            r#"<svg class="used-mark" aria-hidden="true" focusable="false" viewBox="0 0 5 5""#
        ));
        for p in &USED_IN {
            assert!(
                p.logo.starts_with("<svg ") && p.logo.ends_with("</svg>"),
                "{}",
                p.name
            );
        }
    }
}
