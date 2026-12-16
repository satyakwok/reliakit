#!/bin/bash -eu
# Builds every target in fuzz/fuzz_targets and copies it to $OUT.
cd "$SRC/reliakit"
cargo fuzz build -O --debug-assertions
for target in fuzz/fuzz_targets/*.rs; do
  name="$(basename "$target" .rs)"
  cp "fuzz/target/x86_64-unknown-linux-gnu/release/$name" "$OUT/"
done
