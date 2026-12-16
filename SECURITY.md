# Security Policy

## Supported Versions

Security fixes target the **latest published release of each crate**: the
latest `1.x` for `1.x` crates, or the latest `0.x` minor release for `0.x`
crates. Please upgrade to the newest version before reporting.

Older versions may receive fixes when the issue is severe and the fix can be
backported safely.

## Reporting a Vulnerability

Please do not open a public issue for security vulnerabilities.

Report security issues privately with GitHub's **Report a vulnerability**
button on the repository's Security tab, or go straight to the form:

https://github.com/satyakwok/reliakit/security/advisories/new

The report is visible only to you and the maintainer. It opens a draft security
advisory where the issue and the fix can be discussed in private.

Include:

- affected crate and version,
- a minimal reproduction if possible,
- expected behavior,
- actual behavior,
- impact and exploitability notes,
- any suggested fix.

## Scope

Security reports are most useful when they involve:

- validation bypasses that can cause unsafe downstream assumptions,
- panic paths reachable through safe public APIs,
- incorrect parsing that accepts malformed input as valid,
- feature flag combinations that break documented safety or `no_std` behavior,
- accidental secret exposure in future crates.

This repository does not operate a hosted service and does not collect user data.
