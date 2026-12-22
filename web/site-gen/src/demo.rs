//! The demo's timelines, stories and code, computed by the real crates.
//!
//! `site.js` does the same with the WebAssembly build of `reliakit-site-demo`.
//! Here the native build gives the still shown without JavaScript, every text
//! the panel can show (so it can reserve their space up front), and the
//! fixture the browser tests compare the WebAssembly results with.

use crate::text::Text;
use reliakit_site_demo::{circuit, limiter, log_byte, retry_attempt};

/// Calls are `n * STEP` ms apart, `n` in `0..CALLS`.
pub const STEP: u32 = 100;
pub const CALLS: u32 = 15;
/// The end of the timeline, in ms.
pub const END: u32 = STEP * (CALLS - 1);

pub const THRESHOLDS: [u32; 3] = [1, 3, 5];
pub const COOLDOWNS: [u32; 3] = [200, 500, 800];
pub const BACKOFFS: [&str; 3] = ["constant", "fibonacci", "exponential"];
pub const CAPACITIES: [u32; 3] = [1, 3, 5];
pub const REFILLS: [u32; 2] = [200, 400];
pub const KINDS: [&str; 2] = ["String", "Secret"];

/// The service is down from 150 to 850 ms in the circuit demo, and until
/// 600 ms in the retry demo.
pub const CIRCUIT_DOWN: (u32, u32) = (150, 850);
pub const RETRY_DOWN: (u32, u32) = (0, 600);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Ok,
    Failed,
    Rejected,
}

#[derive(Clone, Copy, Debug)]
pub struct Call {
    pub at: u32,
    pub kind: Kind,
    pub probe: bool,
    /// Breaker state after the call: 0 Closed, 1 Open, 2 HalfOpen.
    pub state: u32,
}

/// The 15 calls of the circuit demo.
pub fn circuit_calls(threshold: u32, cooldown: u32) -> Vec<Call> {
    (0..CALLS)
        .map(|n| {
            let r = circuit(threshold, cooldown, n);
            Call {
                at: n * STEP,
                kind: [Kind::Ok, Kind::Failed, Kind::Rejected][(r & 3).min(2) as usize],
                probe: r & 4 != 0,
                state: r >> 4 & 3,
            }
        })
        .collect()
}

/// A stretch of the bottom row: breaker state, wait or answer.
#[derive(Debug, PartialEq, Eq)]
pub struct Span {
    pub from: u32,
    pub to: u32,
    pub label: String,
}

/// The breaker states over time, one span per stretch.
pub fn circuit_spans(calls: &[Call]) -> Vec<Span> {
    const NAMES: [&str; 3] = ["Closed", "Open", "HalfOpen"];
    let mut spans = Vec::new();
    let (mut state, mut from) = (0, 0);
    for call in calls {
        if call.state != state {
            if call.at > from {
                spans.push(Span {
                    from,
                    to: call.at,
                    label: NAMES[state as usize].into(),
                });
            }
            state = call.state;
            from = call.at;
        }
    }
    spans.push(Span {
        from,
        to: END,
        label: NAMES[state as usize].into(),
    });
    spans
}

/// Retry attempts as `(start ms, worked)`.
pub fn retry_attempts(backoff: usize) -> Vec<(u32, bool)> {
    (0..)
        .map(|i| retry_attempt(backoff as u32, i))
        .take_while(|&r| r != u32::MAX)
        .map(|r| (r & 0xFF_FFFF, r >> 24 & 1 == 1))
        .collect()
}

/// Limiter calls as `(allowed, tokens left, retry_after ms)`.
pub fn limiter_calls(capacity: u32, refill: u32) -> Vec<(bool, u32, u32)> {
    (0..CALLS)
        .map(|n| {
            let r = limiter(capacity, refill, n);
            (r & 1 == 1, r >> 1 & 127, r >> 8)
        })
        .collect()
}

/// What the log line prints for the key: 0 a plain String, 1 a Secret.
pub fn log_line(wrapped: u32) -> String {
    (0..64)
        .map(|i| log_byte(wrapped, i))
        .take_while(|&b| b != 0)
        .map(|b| char::from(b as u8))
        .collect()
}

fn fill(template: &str, n: u32, d: u32) -> String {
    template
        .replace("{n}", &n.to_string())
        .replace("{d}", &d.to_string())
}

/// The circuit story after the last call at or before `now`.
pub fn circuit_story(t: &Text, threshold: u32, calls: &[Call], now: u32) -> String {
    let last = calls.iter().rfind(|c| c.at <= now).unwrap_or(&calls[0]);
    match (last.kind, last.probe) {
        (Kind::Rejected, _) => t.s_rejected.into(),
        (Kind::Ok, true) => t.s_probe_ok.into(),
        (_, true) => t.s_probe_fail.into(),
        (Kind::Failed, false) if threshold == 1 => t.s_fail_one.into(),
        (Kind::Failed, false) => fill(t.s_fail_many, threshold, 0),
        (Kind::Ok, false) => t.s_ok.into(),
    }
}

/// The retry story after the last attempt at or before `now`.
pub fn retry_story(t: &Text, attempts: &[(u32, bool)], now: u32) -> String {
    let i = attempts.iter().rposition(|a| a.0 <= now).unwrap_or(0);
    let (start, ok) = attempts[i];
    let n = i as u32 + 1;
    match attempts.get(i + 1) {
        _ if ok => fill(t.s_retry_ok, n, 0),
        Some(next) => fill(t.s_retry_fail, n, next.0 - start),
        None => t.s_retry_end.into(),
    }
}

/// The limiter story after the last request at or before `now`.
pub fn limiter_story(t: &Text, calls: &[(bool, u32, u32)], now: u32) -> String {
    let i = (now / STEP).min(CALLS - 1) as usize;
    let (allowed, _, wait) = calls[i];
    if allowed {
        t.s_allow.into()
    } else {
        fill(t.s_deny, 0, wait)
    }
}

/// Every story the panel can show in this language.
pub fn all_stories(t: &Text) -> Vec<String> {
    let mut out = Vec::new();
    let times = || (0..=END).step_by(10);
    for threshold in THRESHOLDS {
        for cooldown in COOLDOWNS {
            let calls = circuit_calls(threshold, cooldown);
            out.extend(times().map(|now| circuit_story(t, threshold, &calls, now)));
        }
    }
    for backoff in 0..BACKOFFS.len() {
        let attempts = retry_attempts(backoff);
        out.extend(times().map(|now| retry_story(t, &attempts, now)));
    }
    for capacity in CAPACITIES {
        for refill in REFILLS {
            let calls = limiter_calls(capacity, refill);
            out.extend(times().map(|now| limiter_story(t, &calls, now)));
        }
    }
    out.push(t.s_plain.into());
    out.push(t.s_secret.into());
    out.sort();
    out.dedup();
    out
}

/// The code of each demo, split around the highlighted part.
pub fn code(tab: &str, a: u32, b: u32, backoff: &str, wrapped: &str, now: u32) -> [String; 3] {
    match tab {
        "circuit" => [
            format!("let mut cb = CircuitBreaker::new({a}, {b});\nif cb.allow("),
            now.to_string(),
            ") {\n    // make the call\n}".into(),
        ],
        "retry" => [
            "let ms = Duration::from_millis(100);\nlet policy = RetryPolicy::new(\n    5, Backoff::".into(),
            if backoff == "exponential" { "exponential(ms, 2)".into() } else { format!("{backoff}(ms)") },
            "\n);".into(),
        ],
        "limit" => [
            format!("let mut rl = RateLimiter::new({a}, 1, {b});\nif rl.try_acquire_one("),
            now.to_string(),
            ") {\n    // handle the request\n}".into(),
        ],
        _ => [
            "let api_key = ".into(),
            if wrapped == "Secret" {
                "Secret::new(\"demo-key-1234\")".into()
            } else {
                "String::from(\"demo-key-1234\")".into()
            },
            ";\nprintln!(\"api key: {api_key}\");".into(),
        ],
    }
}

/// The widest code of each kind, to reserve its space.
pub fn all_codes() -> Vec<[String; 3]> {
    let mut out = Vec::new();
    for a in THRESHOLDS {
        for b in COOLDOWNS {
            out.push(code("circuit", a, b, "", "", END));
        }
    }
    for backoff in BACKOFFS {
        out.push(code("retry", 0, 0, backoff, "", 0));
    }
    for a in CAPACITIES {
        for b in REFILLS {
            out.push(code("limit", a, b, "", "", END));
        }
    }
    for wrapped in KINDS {
        out.push(code("secret", 0, 0, "", wrapped, 0));
    }
    out
}

/// Expected results for the browser tests: every export for every input
/// the page uses, and the story at every 10 ms, from the native build.
pub fn fixture(en: &Text, id: &Text) -> String {
    let mut j = String::from("{\n");
    let list = |v: Vec<String>| v.join(",");
    j += "\"circuit\":{";
    let mut first = true;
    for t in THRESHOLDS {
        for c in COOLDOWNS {
            let v = (0..CALLS).map(|n| circuit(t, c, n).to_string()).collect();
            j += &format!("{}\"{t},{c}\":[{}]", if first { "" } else { "," }, list(v));
            first = false;
        }
    }
    j += "},\n\"limiter\":{";
    first = true;
    for c in CAPACITIES {
        for r in REFILLS {
            let v = (0..CALLS).map(|n| limiter(c, r, n).to_string()).collect();
            j += &format!("{}\"{c},{r}\":[{}]", if first { "" } else { "," }, list(v));
            first = false;
        }
    }
    j += "},\n\"retry\":[";
    j += &(0..3)
        .map(|k| {
            format!(
                "[{}]",
                list((0..8).map(|i| retry_attempt(k, i).to_string()).collect())
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    j += "],\n\"log\":[";
    j += &(0..2)
        .map(|w| json_str(&log_line(w)))
        .collect::<Vec<_>>()
        .join(",");
    j += "],\n\"stories\":{";
    for (i, t) in [en, id].iter().enumerate() {
        j += &format!("{}\"{}\":{{", if i == 0 { "" } else { "," }, t.lang);
        let mut entries = Vec::new();
        for th in THRESHOLDS {
            for c in COOLDOWNS {
                let calls = circuit_calls(th, c);
                let v = (0..=END)
                    .step_by(10)
                    .map(|now| json_str(&circuit_story(t, th, &calls, now)));
                entries.push(format!(
                    "\"circuit {th},{c}\":[{}]",
                    v.collect::<Vec<_>>().join(",")
                ));
            }
        }
        for (k, name) in BACKOFFS.iter().enumerate() {
            let attempts = retry_attempts(k);
            let v = (0..=END)
                .step_by(10)
                .map(|now| json_str(&retry_story(t, &attempts, now)));
            entries.push(format!(
                "\"retry {name}\":[{}]",
                v.collect::<Vec<_>>().join(",")
            ));
        }
        for c in CAPACITIES {
            for r in REFILLS {
                let calls = limiter_calls(c, r);
                let v = (0..=END)
                    .step_by(10)
                    .map(|now| json_str(&limiter_story(t, &calls, now)));
                entries.push(format!(
                    "\"limit {c},{r}\":[{}]",
                    v.collect::<Vec<_>>().join(",")
                ));
            }
        }
        j += &entries.join(",\n");
        j += "}";
    }
    j += "}\n}\n";
    j
}

/// A JSON string literal.
pub fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '\n' => out += "\\n",
            c if (c as u32) < 0x20 => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{EN, ID};

    #[test]
    fn circuit_spans_follow_the_state() {
        let spans = circuit_spans(&circuit_calls(3, 500));
        let got: Vec<_> = spans
            .iter()
            .map(|s| (s.from, s.to, s.label.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                (0, 400, "Closed"),
                (400, 900, "Open"),
                (900, 1400, "Closed")
            ]
        );
    }

    #[test]
    fn stories_match_the_prototype() {
        let calls = circuit_calls(3, 500);
        assert_eq!(circuit_story(&EN, 3, &calls, 620), EN.s_rejected);
        assert_eq!(circuit_story(&EN, 3, &calls, 950), EN.s_probe_ok);
        assert_eq!(
            circuit_story(&EN, 3, &calls, 250),
            "The call failed. 3 failures in a row open the breaker."
        );
        assert_eq!(
            circuit_story(&ID, 1, &circuit_calls(1, 200), 200),
            "Panggilan gagal. Setelah 1 kali gagal, breaker terbuka."
        );
        let exp = retry_attempts(2);
        assert_eq!(
            retry_story(&EN, &exp, 150),
            "Attempt 2 failed. Next try in 200 ms."
        );
        assert_eq!(retry_story(&EN, &exp, 1400), "Attempt 4 worked. Done.");
        assert_eq!(retry_story(&EN, &retry_attempts(0), 1400), EN.s_retry_end);
        let calls = limiter_calls(3, 200);
        assert_eq!(
            limiter_story(&EN, &calls, 1380),
            "Denied. retry_after says 100 ms."
        );
        assert_eq!(limiter_story(&EN, &calls, 0), EN.s_allow);
    }

    #[test]
    fn the_log_shows_the_key_or_the_redaction() {
        assert_eq!(log_line(0), "demo-key-1234");
        assert_eq!(log_line(1), "[REDACTED]");
    }

    #[test]
    fn json_strings_are_escaped() {
        assert_eq!(json_str("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
    }
}
