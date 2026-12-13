#!/usr/bin/env python3
"""Flag common reliakit misuse in Rust source files.

Usage:
    python3 check_reliakit.py <file-or-dir> [more paths] [--cargo]

Heuristic, line-based checks. Errors are almost always real bugs; warnings
need a look. With --cargo, also runs `cargo check` in every directory given
that contains a Cargo.toml.

Exit code: 1 if any error was found (or cargo check failed), else 0.
"""

import os
import re
import subprocess
import sys

TIME_CRATES = re.compile(
    r"reliakit_(circuit|ratelimit|timeout)\b|reliakit::(circuit|ratelimit|timeout)\b"
)
TICK_METHODS = re.compile(
    r"(?:\b(?:CircuitBreaker|RollingBreaker|RateLimiter|Timeout)(?:::<[^>]*>)?::new"
    r"|\.(?:allow|on_failure|trip|try_acquire|try_acquire_one|retry_after|available"
    r"|start|check|clamp|remaining))\s*\("
)
WRONG_TIME = re.compile(r"Instant::now\(\)|Duration::|\.elapsed\(\)\s*$|\.elapsed\(\)\s*[,)]")
UNSYNC_ARC = re.compile(
    r"Arc\s*<\s*(CircuitBreaker|RollingBreaker|RateLimiter|Bulkhead|BoundedVec|BoundedMap"
    r"|BoundedSet|BoundedOrdMap|BoundedOrdSet|RingBuffer)\b"
    r"|Arc::new\(\s*(CircuitBreaker|RollingBreaker|RateLimiter|Bulkhead)(::<[^>]*>)?::new"
)
LOG_MACRO = re.compile(
    r"\b(println|print|eprintln|eprint|format|format_args|write|writeln|panic|info|debug|warn"
    r"|error|trace|log|event)!"
)
RETRY_FN = re.compile(r"\bretry_(with_sleep|async)(_observed)?\b")
RETRY_ALL = re.compile(r"\|\s*_\w*\s*(:\s*&[^|]*)?\|\s*true\b")
UNBOUNDED = [
    (re.compile(r"reliakit_json\b|reliakit::json\b"),
     re.compile(r"(?<![\w.])(parse|parse_str)\s*\("),
     "reliakit-json parse/parse_str uses default limits; for untrusted input use "
     "parse_with_limits(input, JsonLimits::conservative())"),
    (re.compile(r"reliakit_csv\b|reliakit::csv\b"),
     re.compile(r"(?<![\w.])(read_str|from_csv_str|from_csv_str_headerless)\s*(::<[^>]*>)?\s*\("),
     "for untrusted CSV use the _with_limits variant with CsvLimits"),
    (re.compile(r"reliakit_codec\b|reliakit::codec\b"),
     re.compile(r"(?<![\w.])(decode_from_slice|decode_from_slice_exact)\s*(::<[^>]*>)?\s*\("),
     "for untrusted bytes use decode_from_slice_with_limits / "
     "decode_from_slice_exact_with_limits"),
]


def call_args(line, open_index):
    """Return the text inside the parentheses that open at open_index."""
    depth = 0
    for i in range(open_index, len(line)):
        ch = line[i]
        if ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
            if depth == 0:
                return line[open_index + 1:i]
    return line[open_index + 1:]


def strip_comment(line):
    in_str = False
    i = 0
    while i < len(line) - 1:
        ch = line[i]
        if ch == '"' and (i == 0 or line[i - 1] != "\\"):
            in_str = not in_str
        if not in_str and line[i:i + 2] == "//":
            return line[:i]
        i += 1
    return line


def check_file(path):
    findings = []
    try:
        with open(path, encoding="utf-8") as handle:
            raw = handle.read()
    except (OSError, UnicodeDecodeError) as exc:
        return [(path, 0, "warning", "W000", f"could not read file: {exc}")]

    if "reliakit" not in raw:
        return findings

    lines = [strip_comment(line) for line in raw.splitlines()]
    text = "\n".join(lines)
    uses_time_crates = bool(TIME_CRATES.search(text))

    def add(lineno, level, code, message):
        findings.append((path, lineno, level, code, message))

    for number, line in enumerate(lines, start=1):
        if uses_time_crates:
            for match in TICK_METHODS.finditer(line):
                args = call_args(line, match.end() - 1)
                if WRONG_TIME.search(args + ")"):
                    add(number, "error", "E001",
                        "circuit/ratelimit/timeout take a u64 tick, not Instant or Duration; "
                        "pass e.g. start.elapsed().as_millis() as u64")

        if UNSYNC_ARC.search(line) and not re.search(r"\b(Mutex|RwLock)\b", line):
            add(number, "error", "E002",
                "reliakit breakers, limiters, bulkheads and collections are not internally "
                "synchronized; use Arc<Mutex<...>> or one instance per worker")

        if "expose_secret" in line and LOG_MACRO.search(line):
            add(number, "error", "E003",
                "secret value passed to a formatting or logging macro; keep expose_secret() "
                "out of logs, errors and format! output")

        if RETRY_FN.search(text) and RETRY_ALL.search(line):
            add(number, "warning", "W001",
                "closure returns true for every error; retry only transient errors "
                "(timeouts, 5xx), never 4xx or non-idempotent writes")

        for crate_pattern, call_pattern, message in UNBOUNDED:
            if crate_pattern.search(text) and call_pattern.search(line):
                add(number, "warning", "W002", message)

    if re.search(r"\bBulkhead\b", text) and re.search(r"\.try_acquire", text) \
            and not re.search(r"\.release\s*\(", text):
        add(0, "warning", "W003",
            "bulkhead permits are acquired but never released in this file; release on "
            "every path or permits leak")

    if re.search(r"\bCircuitBreaker\b", text) and re.search(r"\.allow\s*\(", text) \
            and not re.search(r"\.on_failure\s*\(", text):
        add(0, "warning", "W004",
            "breaker.allow() is used but on_failure() is never called here; the breaker "
            "cannot trip unless outcomes are reported")

    return findings


def rust_files(path):
    if os.path.isfile(path):
        if path.endswith(".rs"):
            yield path
        return
    for root, dirs, files in os.walk(path):
        dirs[:] = [d for d in dirs if d not in ("target", ".git", "node_modules")]
        for name in files:
            if name.endswith(".rs"):
                yield os.path.join(root, name)


def run_cargo(paths):
    ok = True
    for path in paths:
        if os.path.isdir(path) and os.path.isfile(os.path.join(path, "Cargo.toml")):
            print(f"running cargo check in {path}")
            result = subprocess.run(["cargo", "check", "--all-targets"], cwd=path)
            ok = ok and result.returncode == 0
    return ok


def main(argv):
    run_cargo_check = "--cargo" in argv
    paths = [arg for arg in argv if arg != "--cargo"] or ["."]

    findings = []
    for path in paths:
        for file_path in rust_files(path):
            findings.extend(check_file(file_path))

    errors = 0
    for path, line, level, code, message in findings:
        location = f"{path}:{line}" if line else path
        print(f"{location}: {level}[{code}]: {message}")
        errors += level == "error"

    warnings = len(findings) - errors
    print(f"reliakit check: {errors} error(s), {warnings} warning(s)")

    cargo_ok = run_cargo(paths) if run_cargo_check else True
    return 1 if errors or not cargo_ok else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
