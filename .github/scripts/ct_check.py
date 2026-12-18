#!/usr/bin/env python3
"""Fail if the keyed-mode arithmetic of reliakit-chunk has conditional branches.

Reads assembly emitted with `--cfg reliakit_ct_check` (which keeps the checked
functions out of line), finds the field functions, the rolling window update
and the block encoding, and rejects:

- conditional branches (x86_64: any `j<cc>`, `jmp` excepted, and `loop*`;
  aarch64: `b.<cond>`, `cbz`, `cbnz`, `tbz`, `tbnz`);
- calls to anything that is not itself a checked function (for example a
  panic handler).

Usage: ct_check.py <x86_64|aarch64> <file.s>
       ct_check.py self-test
"""

import re
import sys

CHECKED = re.compile(r"5keyed(5field|6window)")

X86_BRANCH = re.compile(r"^\s*(j(?!mpq?\b)[a-z]+|loop[a-z]*)\s")
ARM_BRANCH = re.compile(r"^\s*(b\.[a-z]+|cbn?z|tbn?z)\s")
X86_CALL = re.compile(r"^\s*call[a-z]*\s+(\S+)")
ARM_CALL = re.compile(r"^\s*bl\s+(\S+)")


def functions(lines):
    """Yields (name, body lines) for each function label in the file."""
    name, body = None, []
    for line in lines:
        label = re.match(r"^([A-Za-z_$][\w$.]*):\s*$", line)
        if label and not label.group(1).startswith((".L", "L", "$")):
            if name:
                yield name, body
            name, body = label.group(1), []
        elif name:
            if re.match(r"^\s*\.(size|cfi_endproc)\b", line):
                yield name, body
                name, body = None, []
            else:
                body.append(line)
    if name:
        yield name, body


SELF_TEST = {
    "x86_64": ("\tcmpq\t%rsi, %rdi\n\tjae\t.LBB0_2\n", "\tcallq\tcore::panicking::panic\n", "\tjmp\t.LBB0_1\n"),
    "aarch64": ("\tcmp\tx0, x1\n\tb.hs\t.LBB0_2\n", "\tbl\tcore::panicking::panic\n", "\tb\t.LBB0_1\n"),
}


def self_test():
    """The check must reject a branch and an outside call, and accept the rest."""
    import tempfile

    names = ["5field3add", "5field3sub", "5field3mul", "5field6reduce", "6window5block", "6Window6update"]
    for arch, (bad_branch, bad_call, fine) in SELF_TEST.items():
        for extra, want in ((bad_branch, 1), (bad_call, 1), (fine, 0)):
            text = "".join(
                f"_R5keyed6window{n}:\n\tnop\n{extra if n == names[0] else ''}\t.cfi_endproc\n" for n in names
            )
            with tempfile.TemporaryDirectory() as folder:
                path = f"{folder}/sample.s"
                with open(path, "w", encoding="utf-8") as handle:
                    handle.write(text)
                got = check(arch, path)
            if got != want:
                print(f"ct_check self-test failed: {arch} {extra.strip()!r} gave {got}, wanted {want}")
                return 1
    print("ct_check self-test: ok")
    return 0


def main():
    if sys.argv[1:] == ["self-test"]:
        return self_test()
    return check(sys.argv[1], sys.argv[2])


def check(arch, path):
    branch, call = (X86_BRANCH, X86_CALL) if arch == "x86_64" else (ARM_BRANCH, ARM_CALL)
    with open(path, encoding="utf-8") as handle:
        lines = handle.read().splitlines()
    checked = {}
    for name, body in functions(lines):
        if CHECKED.search(name):
            checked[name] = body
    expected = ["5field3add", "5field3sub", "5field3mul", "5field6reduce", "6window5block", "6Window6update"]
    missing = [e for e in expected if not any(e in name for name in checked)]
    if missing:
        print(f"ct_check: functions not found in {path}: {missing}")
        return 1
    failures = []
    for name, body in checked.items():
        for line in body:
            if branch.match(line):
                failures.append(f"{name}: conditional branch: {line.strip()}")
            target = call.match(line)
            if target and not CHECKED.search(target.group(1)):
                failures.append(f"{name}: call outside the checked code: {line.strip()}")
    for failure in failures:
        print(failure)
    print(f"ct_check: {arch}: {len(checked)} functions checked, {len(failures)} problems")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
