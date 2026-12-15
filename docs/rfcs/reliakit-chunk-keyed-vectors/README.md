# Vector generator for the keyed mode

These files regenerate `crates/reliakit-chunk/tests/keyed/reference_vectors.txt`
from the reference code of "Breaking and Fixing Content-Defined Chunking"
(Truong, Merz, Scarlata, Günther, Paterson, IACR ePrint 2025/558). They are
kept here for review only. Nothing in the workspace builds them.

Steps:

1. Clone `https://github.com/AppliedCrypto-ETHZ/secure-kcdc` and check out
   `f3d9c50dfcbf6d60f5392376edcb2e8e45a16150`.
2. In a new directory outside this repository, create `Cargo.toml` from
   `Cargo.toml.txt` and `src/main.rs` from `main.rs`.
3. Copy `prf-chunker/src/chunker.rs` to `src/chunker.rs` and apply
   `reference.patch` (it adds three read-only accessors and changes nothing
   else).
4. Run `cargo run --release > vectors.txt` on a little-endian machine.

The output, without the header comment, must be byte for byte the body of
`reference_vectors.txt`. The generator calls `update` and `eval` for each byte
only. It never calls the reference's chunk loop, so no chunk boundary comes
from the reference code.

`chunker.rs` is MIT licensed, (c) 2025 Kien Tuong Truong. The patch context
lines are taken from it.
