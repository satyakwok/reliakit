#!/usr/bin/env python3
"""Compile and run the Rust examples of the reliakit agent skill.

Every ```rust block in skills/reliakit/references/*.md becomes an example of a
throwaway crate under target/skill-examples, which depends on the workspace
crates by path. The crate has its own [workspace] table and lockfile, so the
repository's Cargo.lock is never touched, and it has no registry dependencies,
so it builds offline. Blocks that use tokio are skipped: the workspace has no
async runtime and must not gain one.

Then the skill's own checker, scripts/check_reliakit.py, runs over the
extracted examples and must report no errors. It also gets two small fixtures
so the shared-state check (E002) is known to fire.

Usage: python3 .github/scripts/skill_examples.py
"""

import os
import re
import shutil
import subprocess
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SKILL = os.path.join(ROOT, "skills", "reliakit")
REFERENCES = os.path.join(SKILL, "references")
CHECKER = os.path.join(SKILL, "scripts", "check_reliakit.py")
OUT = os.path.join(ROOT, "target", "skill-examples")
FENCE = re.compile(r"^```rust[ \t]*\n(.*?)^```[ \t]*$", re.S | re.M)


def workspace_crates():
    """(name, path) of every crate under crates/."""
    crates = []
    for entry in sorted(os.listdir(os.path.join(ROOT, "crates"))):
        manifest = os.path.join(ROOT, "crates", entry, "Cargo.toml")
        if not os.path.isfile(manifest):
            continue
        with open(manifest, encoding="utf-8") as handle:
            name = re.search(r'^name\s*=\s*"([^"]+)"', handle.read(), re.M).group(1)
        crates.append((name, os.path.join(ROOT, "crates", entry)))
    return crates


def extract():
    """Write each runnable block as an example. Returns (names, skipped)."""
    names, skipped = [], []
    os.makedirs(os.path.join(OUT, "examples"))
    for file_name in sorted(os.listdir(REFERENCES)):
        if not file_name.endswith(".md"):
            continue
        with open(os.path.join(REFERENCES, file_name), encoding="utf-8") as handle:
            blocks = FENCE.findall(handle.read())
        stem = file_name[:-3]
        for index, block in enumerate(blocks, start=1):
            name = f"{stem}_{index}"
            if re.search(r"\btokio\b", block):
                skipped.append(name)
                continue
            with open(os.path.join(OUT, "examples", name + ".rs"), "w", encoding="utf-8") as out:
                out.write(f"// From skills/reliakit/references/{file_name}, block {index}.\n")
                out.write(block)
            names.append(name)
    return names, skipped


def write_crate():
    dependencies = "\n".join(
        f'{name} = {{ path = "{path}" }}' for name, path in workspace_crates()
    )
    with open(os.path.join(OUT, "Cargo.toml"), "w", encoding="utf-8") as handle:
        handle.write(
            "[package]\n"
            'name = "skill-examples"\n'
            'version = "0.0.0"\n'
            'edition = "2024"\n'
            "publish = false\n\n"
            "# Not part of the reliakit workspace.\n"
            "[workspace]\n\n"
            f"[dependencies]\n{dependencies}\n"
        )
    os.makedirs(os.path.join(OUT, "src"))
    with open(os.path.join(OUT, "src", "lib.rs"), "w", encoding="utf-8") as handle:
        handle.write("//! Holds the skill examples.\n")


def run(command, **kwargs):
    print("+", " ".join(command), flush=True)
    return subprocess.run(command, **kwargs)


def check_examples(names):
    target_dir = os.path.join(ROOT, "target")
    manifest = os.path.join(OUT, "Cargo.toml")
    build = run(["cargo", "build", "--offline", "--examples", "--manifest-path", manifest,
                 "--target-dir", target_dir])
    if build.returncode != 0:
        return False
    ok = True
    for name in names:
        binary = os.path.join(target_dir, "debug", "examples", name)
        result = run([binary], stdout=subprocess.DEVNULL)
        if result.returncode != 0:
            print(f"error: example {name} exited with {result.returncode}")
            ok = False
    return ok


def check_checker():
    """The checker reports no error on the examples and E002 on the fixtures."""
    ok = True
    result = run([sys.executable, CHECKER, os.path.join(OUT, "examples")],
                 capture_output=True, text=True)
    print(result.stdout, end="")
    if result.returncode != 0 or " 0 error(s)" not in result.stdout:
        print("error: check_reliakit.py reported errors on the skill examples")
        ok = False

    fixtures = os.path.join(OUT, "checker-fixtures")
    os.makedirs(fixtures)
    cases = {
        "unsynchronized.rs": (
            "use std::sync::Arc;\n"
            "use reliakit_circuit::{CircuitBreaker, RollingBreaker};\n"
            "fn take(breaker: Arc<RollingBreaker<8>>) {}\n"
            "fn shared() {\n"
            "    let rolling = Arc::new(RollingBreaker::new(3, 500));\n"
            "    let turbofish = Arc::new(RollingBreaker::<8>::new(3, 500));\n"
            "    let plain = Arc::new(CircuitBreaker::new(3, 500));\n"
            "}\n",
            4,
        ),
        "synchronized.rs": (
            "use std::sync::{Arc, Mutex};\n"
            "use reliakit_circuit::{CircuitBreaker, RollingBreaker};\n"
            "fn shared() {\n"
            "    let rolling: Arc<Mutex<RollingBreaker<8>>> =\n"
            "        Arc::new(Mutex::new(RollingBreaker::new(3, 500)));\n"
            "    let plain = Arc::new(Mutex::new(CircuitBreaker::new(3, 500)));\n"
            "}\n",
            0,
        ),
    }
    for file_name, (source, expected) in cases.items():
        path = os.path.join(fixtures, file_name)
        with open(path, "w", encoding="utf-8") as handle:
            handle.write(source)
        result = run([sys.executable, CHECKER, path], capture_output=True, text=True)
        found = result.stdout.count("error[E002]")
        if found != expected:
            print(result.stdout, end="")
            print(f"error: expected {expected} E002 finding(s) in {file_name}, got {found}")
            ok = False
    return ok


def main():
    shutil.rmtree(OUT, ignore_errors=True)
    names, skipped = extract()
    write_crate()
    print(f"{len(names)} example(s), {len(skipped)} skipped for tokio: {', '.join(skipped)}")
    if not names:
        print("error: no rust blocks found")
        return 1
    ok = check_examples(names)
    ok = check_checker() and ok
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
