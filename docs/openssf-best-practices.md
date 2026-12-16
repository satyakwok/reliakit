# OpenSSF Best Practices: passing level

Answers for the [OpenSSF Best Practices](https://www.bestpractices.dev) form,
"passing" level, project https://github.com/satyakwok/reliakit. Each criterion
lists a status, the evidence in this repository, and a short answer to paste
into the form.

The criteria come from the badge app's `criteria/criteria.yml` (level 0,
obsolete and future criteria left out). This file lives in the repository
only; it is not part of any published crate.

Last checked: 2026-12-16.

Summary: 67 criteria. 59 Met, 6 N/A, 2 Unmet (`know_secure_design` and
`know_common_errors`, which need the maintainer's own confirmation).

## Basics

### Basic project website content

#### `description_good` (MUST)

- Status: Met
- Evidence: `README.md` (first paragraph and "Start here" table), homepage
  https://satyakwok.dev/projects/reliakit
- Answer: The README opens with what reliakit is: small, zero-dependency Rust
  crates for validated input, redacted secrets, bounded inputs, deterministic
  data and runtime-agnostic resilience. https://github.com/satyakwok/reliakit#readme

#### `interact` (MUST)

- Status: Met
- Evidence: `README.md` (install section, crates.io links), `CONTRIBUTING.md`,
  issue templates in `.github/ISSUE_TEMPLATE/`
- Answer: Obtain: crates.io, install line in the README. Feedback: GitHub issues
  with bug and feature templates. Contribute: CONTRIBUTING.md.
  https://github.com/satyakwok/reliakit/blob/main/CONTRIBUTING.md

#### `contribution` (MUST, URL required)

- Status: Met
- Evidence: `CONTRIBUTING.md` ("Where to start", "Before submitting", "Commit
  and pull request style")
- Answer: Contributions are GitHub pull requests; non-trivial changes start with
  an issue. https://github.com/satyakwok/reliakit/blob/main/CONTRIBUTING.md

#### `contribution_requirements` (SHOULD, URL required)

- Status: Met
- Evidence: `CONTRIBUTING.md` ("Project principles", "Before submitting",
  "Guidelines": fmt, clippy `-D warnings`, tests, docs, signed commits)
- Answer: CONTRIBUTING.md lists the required checks (cargo fmt, clippy with
  `-D warnings`, tests, docs), the project principles, and signed commits.
  https://github.com/satyakwok/reliakit/blob/main/CONTRIBUTING.md#before-submitting

### FLOSS license

#### `floss_license` (MUST)

- Status: Met
- Evidence: `LICENSE` (MIT), `license = "MIT"` in `Cargo.toml`
- Answer: MIT license.

#### `floss_license_osi` (SUGGESTED)

- Status: Met
- Evidence: `LICENSE`
- Answer: MIT is OSI approved.

#### `license_location` (MUST, URL required)

- Status: Met
- Evidence: `LICENSE` at the repository root
- Answer: https://github.com/satyakwok/reliakit/blob/main/LICENSE

### Documentation

#### `documentation_basics` (MUST)

- Status: Met
- Evidence: `README.md`, one README per crate in `crates/*/README.md`,
  `docs/cookbook/`, the book in `docs/book/` published at
  https://reliakit.satyakwok.dev/
- Answer: The README, each crate's README, a cookbook of recipes and a book at
  https://reliakit.satyakwok.dev/ cover installation and use.

#### `documentation_interface` (MUST)

- Status: Met
- Evidence: every public item has a doc comment (CONTRIBUTING.md "Guidelines");
  API reference on docs.rs, e.g. https://docs.rs/reliakit
- Answer: The API reference is generated from doc comments and published on
  docs.rs: https://docs.rs/reliakit and one page per crate.

### Other

#### `sites_https` (MUST)

- Status: Met
- Evidence: homepage https://satyakwok.dev/projects/reliakit, book
  https://reliakit.satyakwok.dev/ (HTTP redirects to HTTPS), repository on
  GitHub, downloads from crates.io, all HTTPS
- Answer: The homepage, book, repository (GitHub) and downloads (crates.io) all
  use HTTPS.

#### `discussion` (MUST)

- Status: Met
- Evidence: GitHub issues, pull requests and GitHub Discussions are enabled
- Answer: GitHub issues, pull requests and Discussions: searchable, linkable,
  open to anyone, no proprietary client needed.
  https://github.com/satyakwok/reliakit/issues

#### `english` (SHOULD)

- Status: Met
- Evidence: all code, docs and issue templates are in English (`README.id.md`
  is an additional Indonesian translation)
- Answer: Documentation is in English and reports in English are accepted.

#### `maintained` (MUST)

- Status: Met
- Evidence: commit history and releases in December 2026; Scorecard
  "Maintained" check scores 10/10
- Answer: Actively maintained; regular commits and releases.

## Change Control

### Public version-controlled source repository

#### `repo_public` (MUST)

- Status: Met
- Evidence: https://github.com/satyakwok/reliakit
- Answer: https://github.com/satyakwok/reliakit

#### `repo_track` (MUST)

- Status: Met
- Evidence: git history; commits are signed (`verified-commits.yml`)
- Answer: git records every change, its author and date; commits are signed.

#### `repo_interim` (MUST)

- Status: Met
- Evidence: every change lands on `main` through a pull request between releases
- Answer: All work happens in public pull requests merged to main between
  releases.

#### `repo_distributed` (SUGGESTED)

- Status: Met
- Evidence: git
- Answer: git.

### Unique version numbering

#### `version_unique` (MUST)

- Status: Met
- Evidence: each crate's `Cargo.toml` version, crates.io refuses to reuse a
  version
- Answer: Every release has a unique version per crate, published on crates.io.

#### `version_semver` (SUGGESTED)

- Status: Met
- Evidence: crate versions in `Cargo.toml` and `CHANGELOG.md` follow
  MAJOR.MINOR.PATCH
- Answer: Semantic Versioning, as Cargo requires.

#### `version_tags` (SUGGESTED)

- Status: Met
- Evidence: signed git tags `<crate>-v<version>`, see `RELEASING.md`
- Answer: Each release has a signed git tag, e.g. `reliakit-v1.3.0`.
  https://github.com/satyakwok/reliakit/tags

### Release notes

#### `release_notes` (MUST, URL required)

- Status: Met
- Evidence: `CHANGELOG.md` with a dated section per crate release; GitHub
  releases created by `release.yml`
- Answer: https://github.com/satyakwok/reliakit/blob/main/CHANGELOG.md, also
  shown on https://github.com/satyakwok/reliakit/releases

#### `release_notes_vulns` (MUST, N/A allowed)

- Status: N/A
- Evidence: no CVE or advisory has been published for any reliakit crate
  (Scorecard "Vulnerabilities" 0, no GitHub security advisories)
- Answer: N/A: there have been no publicly known vulnerabilities in reliakit.

## Reporting

### Bug-reporting process

#### `report_process` (MUST, URL required)

- Status: Met
- Evidence: `.github/ISSUE_TEMPLATE/bug_report.yml`, CONTRIBUTING.md "Reporting
  bugs"
- Answer: https://github.com/satyakwok/reliakit/issues

#### `report_tracker` (SHOULD)

- Status: Met
- Evidence: GitHub issues
- Answer: GitHub issues.

#### `report_responses` (MUST)

- Status: Met, with a caveat
- Evidence: all issues in the repository were opened by the maintainer; no bug
  reports from other people were received in the last 2 to 12 months
- Answer: No bug reports from external users were received in this period;
  every issue so far has been handled by the maintainer.
- Caveat: this is met because there was nothing to answer. If the form
  reviewer wants a response track record, there is none yet.

#### `enhancement_responses` (SHOULD)

- Status: Met, with the same caveat as `report_responses`
- Evidence: no enhancement requests from other people in the period
- Answer: No external enhancement requests were received in this period.

#### `report_archive` (MUST, URL required)

- Status: Met
- Evidence: GitHub issues are public and searchable
- Answer: https://github.com/satyakwok/reliakit/issues?q=is%3Aissue

### Vulnerability report process

#### `vulnerability_report_process` (MUST, URL required)

- Status: Met
- Evidence: `SECURITY.md`
- Answer: https://github.com/satyakwok/reliakit/blob/main/SECURITY.md

#### `vulnerability_report_private` (MUST, URL required)

- Status: Met
- Evidence: `SECURITY.md` points to GitHub private vulnerability reporting,
  which is enabled for the repository
- Answer: Private reports go through GitHub's "Report a vulnerability" button:
  https://github.com/satyakwok/reliakit/security/advisories/new

#### `vulnerability_report_response` (MUST, N/A allowed)

- Status: N/A
- Evidence: no vulnerability reports were received in the last 6 months
- Answer: N/A: no vulnerability reports were received in the last 6 months.

## Quality

### Working build system

#### `build` (MUST)

- Status: Met
- Evidence: Cargo workspace (`Cargo.toml`), `cargo build --workspace`
- Answer: Cargo builds every crate from source.

#### `build_common_tools` (SUGGESTED)

- Status: Met
- Evidence: Cargo
- Answer: Cargo, the standard Rust build tool.

#### `build_floss_tools` (SHOULD)

- Status: Met
- Evidence: rustc and Cargo (MIT/Apache-2.0)
- Answer: Builds with rustc and Cargo only, both FLOSS.

### Automated test suite

#### `test` (MUST)

- Status: Met
- Evidence: tests in `crates/*/tests/` and unit tests; `.github/workflows/ci.yml`;
  CONTRIBUTING.md "Development setup"
- Answer: `cargo test --workspace --all-features`, run in CI on Linux, macOS and
  Windows. https://github.com/satyakwok/reliakit/blob/main/.github/workflows/ci.yml

#### `test_invocation` (SHOULD)

- Status: Met
- Evidence: `cargo test`
- Answer: `cargo test`, the standard Rust invocation.

#### `test_most` (SUGGESTED)

- Status: Met
- Evidence: `coverage.yml`, `codecov.yml` (90% target per crate), Codecov badge
  in the README; `mutants.yml` runs cargo-mutants
- Answer: Coverage is measured on every pull request and push to main with a 90% target per crate and
  reported on Codecov; mutation testing runs with cargo-mutants.

#### `test_continuous_integration` (SUGGESTED)

- Status: Met
- Evidence: `.github/workflows/ci.yml` runs on every push and pull request
- Answer: GitHub Actions runs the full test suite on every push and pull request.

### New functionality testing

#### `test_policy` (MUST)

- Status: Met
- Evidence: CONTRIBUTING.md "Guidelines": "Add tests for any new public
  behavior"
- Answer: CONTRIBUTING.md requires tests for any new public behavior.

#### `tests_are_added` (MUST)

- Status: Met
- Evidence: recent feature pull requests added tests, e.g. #264 (formula
  escaping, `crates/reliakit-csv/tests/formula.rs`) and #261 (keyed chunking,
  property tests in `crates/reliakit-chunk/tests/`)
- Answer: Recent features came with tests, for example
  https://github.com/satyakwok/reliakit/pull/264 and
  https://github.com/satyakwok/reliakit/pull/261

#### `tests_documented_added` (SUGGESTED)

- Status: Met
- Evidence: CONTRIBUTING.md "Guidelines"
- Answer: The test policy is part of CONTRIBUTING.md.

### Warning flags

#### `warnings` (MUST)

- Status: Met
- Evidence: `ci.yml` runs `cargo clippy ... -- -D warnings`; workspace lints in
  `Cargo.toml` (`unsafe_code = "forbid"`)
- Answer: Clippy runs in CI with `-D warnings`, and unsafe code is forbidden by
  a workspace lint.

#### `warnings_fixed` (MUST)

- Status: Met
- Evidence: CI fails on any compiler or clippy warning
- Answer: Warnings fail CI, so they are fixed before merge.

#### `warnings_strict` (SUGGESTED)

- Status: Met
- Evidence: every warning is an error in CI, on all targets and feature sets;
  clippy's default lint groups are used (the `pedantic` group is not enabled)
- Answer: All rustc and clippy warnings are errors in CI, for all targets and
  feature combinations.

## Security

### Secure development knowledge

#### `know_secure_design` (MUST)

- Status: Unmet until you confirm it
- Evidence: none in the repository can prove a person's knowledge. The design
  does show some of the principles (`#![forbid(unsafe_code)]`, zero third-party
  dependencies, validation at construction, bounded inputs, redacted secrets),
  but the criterion is about the developer.
- Answer (only if true): The maintainer knows the secure design principles
  (Saltzer and Schroeder) and applies them: small surface, fail-safe defaults
  (invalid input is rejected at construction), no unsafe code, no third-party
  dependencies.

#### `know_common_errors` (MUST)

- Status: Unmet until you confirm it
- Evidence: as above. Related work in the repository: bounded parsing limits
  (`CsvLimits`, JSON limits), CSV formula injection protection (OWASP),
  constant-time comparison in `reliakit-secret`, documented keyed chunking
  attacks in `crates/reliakit-chunk/README.md`.
- Answer (only if true): The maintainer knows the common error classes for
  parsing libraries (resource exhaustion, panics on malformed input, injection
  into downstream tools, timing leaks) and mitigates them with input limits,
  fuzz tests, opt-in formula escaping and constant-time comparison.

### Use basic good cryptographic practices

reliakit is not a cryptography library. The only crypto-related parts are:
the keyed mode of `reliakit-chunk`, which calls a block cipher the caller
supplies through the `ChunkPrf` trait (the crate contains no cipher code), and
`Secret::ct_eq` in `reliakit-secret`, a constant-time byte comparison.

#### `crypto_published` (MUST, N/A allowed)

- Status: Met
- Evidence: `crates/reliakit-chunk/README.md` "Keyed mode": Chk-PHTE from IACR
  ePrint 2025/558, with AES-128 supplied by the caller
- Answer: The keyed chunking mode implements a published, peer-reviewed design
  (IACR ePrint 2025/558) on top of AES-128 from an audited crate.

#### `crypto_call` (SHOULD, N/A allowed)

- Status: Met
- Evidence: `ChunkPrf` trait in `crates/reliakit-chunk/src/keyed/key.rs`
- Answer: reliakit does not implement ciphers; the keyed mode takes the block
  cipher from a dedicated crypto library through a trait.

#### `crypto_floss` (MUST, N/A allowed)

- Status: Met
- Evidence: the README example and CI job "Keyed chunking AES example" use the
  FLOSS `aes` crate
- Answer: All crypto-dependent functionality works with FLOSS libraries, for
  example the `aes` crate.

#### `crypto_keylength` (MUST, N/A allowed)

- Status: Met
- Evidence: `ChunkPrf` works on 128-bit blocks; the documented cipher is
  AES-128 (128-bit key, above the NIST 2030 minimum of 112 bits). The crate has
  no key-length setting of its own.
- Answer: The keyed mode is documented for AES-128; reliakit offers no option
  for shorter keys.

#### `crypto_working` (MUST, N/A allowed)

- Status: Met
- Evidence: no MD4, MD5, DES, RC4 or Dual_EC_DRBG anywhere in the workspace
- Answer: No broken algorithms are used.

#### `crypto_weaknesses` (SHOULD, N/A allowed)

- Status: Met
- Evidence: no SHA-1 or weak modes
- Answer: No algorithms with known serious weaknesses are used.

#### `crypto_pfs` (SHOULD, N/A allowed)

- Status: N/A
- Evidence: reliakit implements no key agreement protocol
- Answer: N/A: no key agreement.

#### `crypto_password_storage` (MUST, N/A allowed)

- Status: N/A
- Evidence: reliakit does not store passwords
- Answer: N/A: reliakit does not store passwords.

#### `crypto_random` (MUST, N/A allowed)

- Status: N/A
- Evidence: no crate generates keys or nonces; the keyed mode takes a key from
  the caller, and `reliakit-backoff` jitter takes a caller-supplied random value
- Answer: N/A: reliakit generates no keys or nonces; callers supply them.

### Secured delivery against man-in-the-middle (MITM) attacks

#### `delivery_mitm` (MUST)

- Status: Met
- Evidence: crates are distributed by crates.io over HTTPS; publishing uses
  crates.io Trusted Publishing from `publish.yml`
- Answer: Crates are delivered from crates.io over HTTPS; Cargo verifies each
  crate's checksum from the index.

#### `delivery_unsigned` (MUST)

- Status: Met
- Evidence: Cargo fetches checksums from the crates.io index over HTTPS
- Answer: No hashes are fetched over plain HTTP.

### Publicly known vulnerabilities fixed

#### `vulnerabilities_fixed_60_days` (MUST)

- Status: Met
- Evidence: no known vulnerabilities (Scorecard "Vulnerabilities" 10/10, no
  advisories); `audit.yml` runs cargo-audit and cargo-deny
- Answer: There are no known unpatched vulnerabilities.

#### `vulnerabilities_critical_fixed` (SHOULD)

- Status: Met
- Evidence: none have been reported
- Answer: No critical vulnerabilities have been reported; SECURITY.md describes
  how they are handled.

### Other security issues

#### `no_leaked_credentials` (MUST)

- Status: Met
- Evidence: GitHub secret scanning and push protection are enabled with no
  alerts; `.env.example` holds only a placeholder; publishing uses OIDC Trusted
  Publishing instead of a stored token
- Answer: No valid credentials are in the repository; secret scanning and push
  protection are enabled.

## Analysis

### Static code analysis

#### `static_analysis` (MUST, justification required)

- Status: Met
- Evidence: Clippy on every push and pull request (`ci.yml`); CodeQL for Rust
  and GitHub Actions (`.github/workflows/codeql.yml`, added with this file)
- Answer: Clippy and CodeQL run on every push and pull request, so every
  release is analyzed. https://github.com/satyakwok/reliakit/blob/main/.github/workflows/codeql.yml

#### `static_analysis_common_vulnerabilities` (SUGGESTED)

- Status: Met
- Evidence: CodeQL's security queries for Rust (`codeql.yml`)
- Answer: CodeQL's Rust security queries look for common vulnerability
  patterns.

#### `static_analysis_fixed` (MUST, N/A allowed)

- Status: Met
- Evidence: no open code scanning alerts for the code; CI blocks merges on
  clippy findings
- Answer: Findings are fixed before merge; there are no open medium or higher
  findings.

#### `static_analysis_often` (SUGGESTED)

- Status: Met
- Evidence: `ci.yml` and `codeql.yml` run on every push and pull request
- Answer: Static analysis runs on every commit.

### Dynamic code analysis

#### `dynamic_analysis` (SUGGESTED)

- Status: Met
- Evidence: dependency-free in-test fuzzers that vary inputs, e.g.
  `crates/reliakit-csv/tests/fuzz.rs`, `crates/reliakit-codec/tests/fuzz_decode.rs`,
  property tests in `crates/reliakit-chunk/tests/`; they run in CI on every
  commit
- Answer: Hand-written fuzz and property tests with random inputs run in CI on
  every commit, so every release is covered.

#### `dynamic_analysis_unsafe` (SUGGESTED, N/A allowed)

- Status: N/A
- Evidence: Rust with `unsafe_code = "forbid"` in the workspace lints
- Answer: N/A: the code is memory-safe Rust and unsafe code is forbidden.

#### `dynamic_analysis_enable_assertions` (SUGGESTED)

- Status: Met
- Evidence: CI runs the tests in debug builds (debug assertions and overflow
  checks on) and again in release (`ci.yml` "Test (release)")
- Answer: Tests and fuzzers run in debug builds with assertions and overflow
  checks enabled.

#### `dynamic_analysis_fixed` (MUST, N/A allowed)

- Status: Met
- Evidence: CHANGELOG notes for the fuzzers; any finding is fixed as a failing
  test before merge
- Answer: Problems found by fuzz or property tests fail CI and are fixed before
  merge.
