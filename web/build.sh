#!/bin/sh
# Builds the landing page into the mdBook output, after `mdbook build` in
# docs/book. Extra arguments go to site-gen (for example --fixture <file>).
set -eu
cd "$(dirname "$0")/.."
out=docs/book/book/html
test -f "$out/introduction.html" || { echo "build the book first: (cd docs/book && mdbook build)" >&2; exit 1; }
cargo build --manifest-path web/Cargo.toml --locked --release \
  --target wasm32-unknown-unknown -p reliakit-site-demo
cargo run --manifest-path web/Cargo.toml --locked --release -p reliakit-site-gen -- \
  --out "$out" --assets web/assets --benchmarks BENCHMARKS.md \
  --wasm web/target/wasm32-unknown-unknown/release/reliakit_site_demo.wasm "$@"
