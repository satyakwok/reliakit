# RFC: reliakit-chunk keyed mode

Status: Accepted. Implemented for `reliakit-chunk` 0.2.0 (not yet released).

## Summary

A second chunking mode for `reliakit-chunk`, for data whose chunk lengths are
visible to someone the user does not trust. It implements the keyed
content-defined chunking construction **Chk-PHTE** ("Poly-hashing-then-Encrypt")
of Truong, Merz, Scarlata, Günther and Paterson (paper A, section 4.2, Fig. 4):
a keyed polynomial hash over a window of the last `w` bytes, a block cipher used
as a pseudorandom function (PRF) on that hash after every byte, and a cut when
the low `ℓ` bits of the cipher output are zero.

reliakit implements the window and the polynomial hash modulo
`p = 2^64 - 2^32 + 1`. The caller supplies the block cipher (AES-128 from an
audited crate) through a trait, and derives both keys. reliakit contains no
cipher and no key derivation.

The FastCDC 2020 mode, `GearTable::with_seed` and the stability contract of the
first RFC (`docs/rfcs/reliakit-chunk.md`, section 6) do not change, and all of
its tests stay byte-identical.

This ships as `0.2.0`. The earlier plan was `0.2` for speed and `0.3` for
security; security comes first now.

## Sources

| | |
|---|---|
| Paper A | Kien Tuong Truong, Simon-Philipp Merz, Matteo Scarlata, Felix Günther, Kenneth G. Paterson, "Breaking and Fixing Content-Defined Chunking", IACR ePrint 2025/558, <https://eprint.iacr.org/2025/558>. The PDF read is 18 pages in ACM format (typeset with `acmart`), sections 1 to 6 and appendices A to D, SHA-256 `ae06434990410740a4c51cf5c3c0f9954e99feb9ccdc4949387cd6e9f701c027`, downloaded from ePrint on 2026-12-15. Also at ACM CCS 2025, <https://doi.org/10.1145/3719027.3744870>. |
| Paper B | Boris Alexeev, Colin Percival, Yan X Zhang, "Chunking Attacks on File Backup Services using Content-Defined Chunking", IACR ePrint 2025/532, <https://eprint.iacr.org/2025/532>, read as arXiv:2504.02095v1 (HTML). |
| Reference code | `github.com/AppliedCrypto-ETHZ/secure-kcdc`, commit `f3d9c50dfcbf6d60f5392376edcb2e8e45a16150` (2025-07-29), directory `prf-chunker`, MIT, Copyright (c) 2025 Kien Tuong Truong. Its README calls it the implementation of the Poly-Hashing-then-Encrypt chunker "as described in the paper". |
| Field code used by the reference | `risc0-core` 1.1.3, `src/field/goldilocks.rs` |
| Paper artifact link | Paper A, footnote 2: <https://figshare.com/s/6afabccf228ccf79cb5f>. Not retrievable on 2026-12-15 (the page answers with a challenge, the API with 404), so it could not be compared with secure-kcdc. |

Paper A is the source of truth. Where the reference code differs from it,
section 2.4 lists the difference and this RFC follows the paper unless it says
otherwise and why.

The authors published **no test vectors**. The reference code's only test chunks
an empty input (it fills a `Vec` created with `with_capacity` and no elements,
`chunkmaker.rs`, `test_chunkify`).

The PDF's text was extracted with a small script; mathematical symbols in italic
fonts came out garbled (for example `i` as `8`). Formulas below were read with
that in mind and cross-checked against each other (Fig. 4, Fig. 7, Lemma 4.4,
Theorem 4.5) and against the reference code.

## 1. Purpose and users

Encrypted backup and storage where the server, or anyone on the network, sees
the length of each stored chunk. With an unkeyed chunker the sequence of chunk
lengths is a public function of the content, so whoever has a copy of a file can
check whether it was stored (fingerprinting, paper A section 1). Paper A section
3 recovers the chunking key of the keyed schemes in Borg, Bupstash, Duplicacy,
Restic and Tarsnap from known or chosen data; paper B section 3 extracts the
parameters of Tarsnap, Borg and Restic. `GearTable::with_seed` is the same kind
of design: one `u64` XORed into a public table, of which only 48 bits matter
(first RFC, section 2.1 and section 7).

Not a fit when:

- nobody untrusted sees chunk lengths (use the FastCDC mode, which is much
  faster),
- deduplication across users with different keys is wanted (paper A section 1:
  a key "limits the benefits of deduplication ... to the set of parties with
  access to the key"),
- the leaks listed in section 7 matter and are not handled elsewhere.

## 2. Construction

### 2.1 The paper's definitions

**Chunking scheme** (paper A, section 2.2, Definition 2.2). A tuple
`(KGen, Init, Update, Eval)`: `KGen` samples a key, `Init(K)` gives an initial
state, `Update(K, σ, b)` ingests one byte, `Eval(K, σ)` returns the cut bit for
the current position.

**Canonical chunking** (section 2.2, Fig. 1), `f_Chk(data, minL, maxL, K)`:

```text
1  i <- 0; j <- minL
2  c <- []
3  While j < |data|:
4    σ <- Chk.Init(K)
5    While j < |data| and j < maxL and Chk.Eval(K, σ) = 0:
6      σ <- Chk.Update(K, σ, data[j])
7      j <- j + 1
8    c.append(data[i : j])
9    i <- j; j <- j + minL
10 If i < |data|:
11   c.append(data[i : j])
12 Return c
```

Line 5 reads `j < maxL` with `j` an absolute offset. Taken literally, every
chunk after `maxL` bytes of input would be exactly `minL` long. Theorem 4.3
(below) states chunk lengths `min(minL + X_i, maxL)`, which is what line 5
gives when the condition is the chunk length, `j - i < maxL`. This RFC reads it
that way.

Consequences of Fig. 1 that matter for an implementation:

- The first `minL` bytes of each chunk are skipped: never passed to `Update`.
- `Eval` runs **before** each `Update`, starting on the `Init` state. So the
  first decision of each chunk, at length `minL`, is made on the empty window.
- A decision of 1 at length `n` ends the chunk after its `n`-th byte.
- `Eval` is only called while a byte remains (`j < |data|`). At the end of the
  data the rest is the last chunk either way, so this does not change any
  boundary.

**Window locality and FSW schemes** (section 4.1, Definitions 4.1 and 4.2). A
scheme has `w`-locality if `Eval` after any data depends only on the last `w`
bytes. A `w`-FSWC scheme is a chunking scheme with `w`-locality.
`WindowEval(K, W)` for `|W| = w` is `Init`, `Update*` with `W`, then `Eval`.

**Security notions** (section 4.1, Fig. 2 and Fig. 3).

- FSWC-FtG (find-then-guess): after querying cut decisions for windows of its
  choice, the adversary must tell whether the decision for a new window is real
  or a coin from `Ber(λ^-1)`.
- FSWC-RoR (real-or-random): an oracle answers `WindowEval(K, W)` (real) or a
  coin from `Ber(λ^-1)` (random) for any window; a repeated window gets the same
  answer as before (the table `T` in Fig. 3, "code in gray prevents trivial
  wins").
- Advantage is `|Pr[game] - 1/2|`. Appendix B: RoR tightly implies FtG
  (Theorem B.1); FtG implies RoR with a loss of a factor `q`, the number of
  queries (Theorem B.2). The paper works with FSWC-RoR.
- `λ` "corresponds to the expected chunk length of the scheme".

**Chunk lengths** (Theorem 4.3). For an FSWC-RoR-secure `w`-FSWC scheme, no
efficient adversary choosing the data can distinguish the lengths of the chunks
from `f_Chk` (all but the last) from `L_i = min(minL + X_i, maxL)` with
`X_i ~ Geom(λ^-1)`. Proof sketch only: the reduction "skips the first `minL`
bytes and then starts requesting chunking decisions for every window in the
data".

How to read Theorem 4.3 here. The proof sketch treats each `Eval` call in the
random world as a fresh coin. The FSWC-RoR oracle gives a repeated window the
same coin. So the lengths are geometric and independent only while every window
the chunker evaluates is distinct. Two cases where they are not:

1. **Repeated content.** Paper A section 5 says so itself: like deterministic
   encryption, the notion gives "indistinguishable from random" guarantees "as
   long as the adversary chooses distinct messages", and identical chunks are
   always revealed.
2. **The empty window.** Fig. 1 evaluates the `Init` state, which under Fig. 4
   is the hash of `w` zero bytes, at the start of **every** chunk. That is one
   shared decision per key. With probability `2^-ℓ` over the key it is 1, and
   then every chunk is exactly `minL` bytes, for any data. The same holds,
   with smaller effect, for the windows of the first `w - 1` positions after
   `minL`, which hold fewer than `w` real bytes.

This is an observation about the paper, not a statement from it. This crate
rejects keys whose empty-window decision is 1 (section 2.7).

**Scope** (section 4.1 "Scope of security guarantees" and section 5). The notion
covers the cut decisions only. The theorem "explicitly does not capture the
leakage given by the length of the last chunk"; total length, duplicated chunks,
compression, padding and packing are outside it (section 5, "Interpreting our
security notion").

### 2.2 Chk-PHTE

**Parameters** (section 4.2). A finite field `F` of size `q`; `λ = 2^ℓ` (a power
of two, footnote 1: "other values of `λ` are also possible"); a window length
`w`; a "PRF-secure block cipher" `E` with block length `n`, where `n > log2 q`
and `n > log2 λ`, and key length `k`; injective encodings
`btof: {0,1}^8 -> F` (byte to field element) and `ftob: F -> {0,1}^n`
(field element to block).

**Algorithms** (Fig. 4):

```text
KGen():      K_poly <-$ F;  K_E <-$ {0,1}^k;  return (K_poly, K_E)
Init(K):     σ <- (0 ∈ F, [])
Update(K, b):
  (u, W) <- σ
  if |W| = w:  b_old <- W[0];  W <- W[1:]
  else:        b_old <- 0
  u <- u - btof(b_old) * K_poly^(w-1)
  u <- u * K_poly + btof(b)
  W.append(b)
Eval(K, σ):
  c <- E(K_E, ftob(u))
  return 1 if c mod λ = 0 else 0
WindowEval(K, (b_0, ..., b_(w-1))):
  u <- sum over i = 0 .. w-1 of btof(b_i) * K_poly^(w-1-i)
  c <- E(K_E, ftob(u));  return 1 if c mod λ = 0 else 0
```

The prose says `Eval` checks "whether the output has more than `ℓ` trailing 0s";
Fig. 4 says `c mod λ = 0`, which is at least `ℓ` trailing zeros. Fig. 4 and the
reference code agree on "at least `ℓ`"; this RFC follows Fig. 4.

**Lemma 4.4.** `H_k(v_0, ..., v_(w-1)) = sum v_i * k^(w-1-i)` is a
`(w-1)/|F|`-universal hash function family for `k ∈ F` (Schwartz-Zippel).

**Theorem 4.5.** For every adversary `A` against FSWC-RoR with parameter `λ`
making at most `q` queries, there is an adversary `B` running in about the same
time, making at most `q` PRF queries, with

```text
Adv^{FSWC-RoR}_{Chk}(A) <= Adv^{PRF}_E(B) + q^2 (w - 1) / (2 |F|) * 1/λ
```

The proof (section 4.2 and Fig. 7 in appendix C) replaces `E` with a random
function (game 1), then the function's output with `ℓ` random bits (game 2'),
which equals a `Ber(λ^-1)` coin (game 2); games 1 and 2 differ only when two
distinct windows collide under the hash and get different decisions.

**Assumptions**, as the paper states them: `E` is a PRF ("assuming PRF security
of the block cipher `E`"); `K_poly` is uniform in `F` and `K_E` uniform, both
secret (`KGen`); `btof` and `ftob` injective; `n > log2 q`, `n > log2 λ`. The
paper instantiates `E` with "a truncated block cipher", AES, but does not name a
field, window length or encodings for its own implementation; those come from
the reference code.

Section 4.3: "the only requirement we need from the polynomial hashing is that
it is universal", so any rolling UHF works in its place (appendix D shows
Restic's hash is `2^-44`-universal).

**Cost** (section 4.3, Fig. 5): one block cipher call per byte. On an Intel Core
i7-1260P, single thread, the authors' Chk-PHTE ran 57% to 104% slower with AES
than without, and their patched Restic 53% to 165% slower than Restic.

### 2.3 What `reliakit-chunk` implements

The instantiation:

| Paper | This crate |
|---|---|
| `F` | `F_p`, `p = 2^64 - 2^32 + 1` (as the reference code) |
| `w` | 64 (as the reference code; equals the smallest allowed `min`) |
| `E` | caller's block cipher with 16-byte blocks, through `ChunkPrf`; documented for AES-128 |
| `n` | 128, so `n > log2 p ≈ 64` and `n > ℓ` for every allowed `ℓ` |
| `btof(b)` | the integer value of `b`, so `btof(0) = 0` (as the reference code) |
| `ftob(u)` | 16 bytes: `u` (canonical, `0 <= u < p`) as 8 bytes little-endian, then 8 zero bytes |
| `c mod λ` | `c` read as a big-endian 128-bit integer; cut when its low `ℓ` bits are 0, that is the low `ℓ` bits of bytes 15, 14, 13 and so on |
| `K_poly` | from the caller, see 3.3 |
| `K_E` | from the caller, inside the `ChunkPrf` value |
| chunking | Fig. 1, with `j - i < maxL` (decision D2) |
| `KGen` | conditioned on `K_poly != 0` and `Eval(Init) = 0` (section 2.7) |

**Per-byte rule.** Let `t` be the number of bytes in the current chunk so far:

1. While `t < min`, bytes are taken without hashing.
2. When `t` reaches `min`, the state is `Init`: `u = 0`, window empty.
3. Before taking the next byte, if `t < max`, compute `Eval` on the state. A
   result of 1 ends the chunk at length `t`. If `t = max`, the chunk ends at
   length `max`.
4. Otherwise take the byte with `Update` (Fig. 4) and continue at 3.
5. After a cut the next chunk starts at 1.
6. At the end of the input the rest is the last chunk, of any length from 1.

Every evaluated position needs one PRF call, so the evaluation in step 3 can be
done right after the byte that makes the chunk `t` long; the result is the same,
since a cut at the end of input coincides with the end. That keeps the cut at or
behind the consumed position, like `0.1.0` (section 3.4). The evaluation at
`t = min` is on the `Init` state, which every accepted key answers with 0
(section 2.7), so the implementation does not repeat it per chunk.

**Rolling update.** Fig. 4 computes `u <- (u - btof(b_old) K^(w-1)) K + btof(b)`.
The implementation computes `u <- u K + (btof(b) - btof(b_old) K^w)`, the same
field element, which takes the subtraction off the dependency chain from one
state to the next. The vectors (section 10) check the result at every position.

**Byte layout.** `ftob` and the reading of `c` are fixed by the table above on
every platform. The reference code differs on big-endian machines (section
2.4, items 4 and 5).

### 2.4 The paper compared with the reference code

Every difference found between paper A and secure-kcdc at `f3d9c50`
(`prf-chunker/src/chunker.rs`, `PHTEChunker`, and `chunkmaker.rs`,
`ChunkMaker::chunkify`):

1. **Where hashing starts.** Fig. 1 skips `minL` bytes and starts from `Init`,
   evaluating first on the empty window. The reference code sets
   `min_chunk = MIN_CHUNK_SIZE - window_size()`, skips that many bytes, feeds
   the next 63 bytes to `update` without evaluating, and then evaluates after
   every `update`. Its first decision is at chunk length `min`, on a full window
   of real data. (Restic does the same with `minL = 512 KiB - w`, paper A
   section 3.4.) Lengths still start at `min` in both; the windows evaluated
   differ. This crate follows Fig. 1 (decision D2).
2. **Order of `Eval` and `Update`.** Fig. 1 evaluates before each update; the
   reference code updates, then evaluates. With item 1 this is the same
   sequence of windows shifted by one, except for the empty window.
3. **A buffer bug in the reference loop.** When a read crosses the
   `min_chunk` point, `chunkify` copies `remaining + 63` bytes into the chunk,
   moves the rest of the buffer down by `remaining + 63`, but shrinks the buffer
   length by `remaining` only (`buf.copy_within(remaining + C::window_size() -
   1..size, 0); size -= remaining;`), so the last 63 bytes it then scans are
   stale. It also indexes past the read data if fewer than `remaining + 63`
   bytes were read. This crate does not copy the loop, and no vector is taken
   from its chunk boundaries (section 10). This is from reading the code; the
   loop was not run, since nothing here depends on it.
4. **`ftob` depends on the platform.** `eval` takes `to_u32_words()` (low word
   first), casts to bytes with `bytemuck` in native byte order, and pads with 8
   zero bytes. On little-endian machines that is `u.to_le_bytes() ++ [0; 8]`,
   this crate's layout; on big-endian machines each word is big-endian. The
   paper only requires `ftob` to be injective, which both are. This crate fixes
   the little-endian layout so cut points are the same everywhere (section 6).
5. **Reading `c`.** The reference code reads the AES output with
   `u128::from_be_bytes` and tests `result & mask == 0`, independent of the
   platform. Same as this crate.
6. **Key generation.** `KGen` samples `K_poly` uniformly from `F` and `K_E`
   uniformly. The reference code derives both from a 32-byte master key with
   HKDF-SHA256, no salt, info `"chunker-aes-key"` (16 bytes) and
   `"chunker-poly-key"` (8 bytes). The 8 bytes are read big-endian and reduced
   mod `p` (`GoldilocksElem::new`), which is not exactly uniform: values below
   `2^32 - 1` are twice as likely, a statistical distance of about `2^-32` from
   uniform. This crate takes 16 bytes and reduces mod `p` (distance below
   `2^-64`), decision D3, and leaves derivation to the caller.
7. **Parameters.** The paper is generic. The reference code fixes `w = 64`,
   `ℓ = 20`, `MIN_CHUNK_SIZE = 512 KiB`, `MAX_CHUNK_SIZE = 8 MiB`, AES-128. This
   crate takes `w = 64` and AES-128 (documented), and lets the caller choose
   `min`, `max` and `ℓ`.
8. **Window state.** Fig. 4's `Update` uses `b_old <- 0` while the window is
   filling. The reference code uses the field element zero
   (`to_remove = Elem::ZERO`). Same result because `btof(0) = 0`.
9. **"More than `ℓ` trailing zeros"** in the prose of section 4.2 versus
   `c mod λ = 0` in Fig. 4: the reference code implements Fig. 4.
10. **Rolling update.** `state = (state - to_remove * k^63) * k + byte` in the
    reference code is Fig. 4's `Update`, lines 7 and 8, with `w = 64`. No
    difference. (This crate rearranges it to the same value, section 2.3.)
11. **Extra variants.** The reference code also has `PHTEChunkerNoAES` (the
    paper's "without AES" baseline, which makes no claim) and
    `PHTEChunkerAESCrypto` (the same construction with the `aes_crypto` crate).
    Not used.

### 2.5 Normalization

The FastCDC mode uses two masks around `avg`. Paper A's notion has one `λ` and
Theorem 4.3 gives one geometric distribution; a position-dependent predicate is
not Chk-PHTE and the proof does not cover it. **The keyed mode ships without
normalization**, and the docs say so.

### 2.6 What Theorem 4.5 gives with this field

The second term of the bound, `q^2 (w - 1) / (2 p λ)` with `w = 64` and
`p ≈ 2^64`, grows with the square of the number of distinct windows `q`
evaluated under one key (about one per byte chunked after the first `min` of
each chunk):

| `λ` | term `<= 2^-32` | term `<= 2^-20` | term `<= 2^-10` | term `= 1` |
|---|---|---|---|---|
| `2^12` | `2^19.5` windows (0.7 MiB) | `2^25.5` (46 MiB) | `2^30.5` (1.4 GiB) | `2^35.5` (46 GiB) |
| `2^14` | `2^20.5` (1.4 MiB) | `2^26.5` (91 MiB) | `2^31.5` (2.9 GiB) | `2^36.5` (91 GiB) |
| `2^16` | `2^21.5` (2.8 MiB) | `2^27.5` (182 MiB) | `2^32.5` (5.7 GiB) | `2^37.5` (182 GiB) |
| `2^20` | `2^23.5` (11 MiB) | `2^29.5` (730 MiB) | `2^34.5` (23 GiB) | `2^39.5` (730 GiB) |

Above a few GiB of distinct data per key the proven bound becomes weak, and
above roughly 100 GiB (for `λ = 2^14`) it says nothing. That is a limit of the
proof with a 64-bit field, not a known attack. The docs state it, with this
table, and recommend a separate key per bounded data set where that matters.
A wider hash (decision D7) would move these limits by many orders of magnitude,
but it is not the construction the reference code implements.

The `Adv^{PRF}_E` term is about AES. Treating AES (a permutation) as a PRF
costs the usual switching term of about `q^2 / 2^129`, which the paper does not
mention and which is far smaller than the term above.

### 2.7 Deviation: keys that cut on the empty window are rejected

`ChunkKey::new` evaluates the `Init` state, `E(K_E, ftob(0))`, and rejects the
key with `ChunkKeyError::EmptyWindowCuts` if that is a cut. It also rejects
`K_poly = 0` (decision D5). The paper's `KGen` has neither step, so what ships
is Chk-PHTE with `KGen` conditioned on acceptance. The reason: with such a key
every chunk is exactly `min` bytes for any data (section 2.1). The caller
derives another key; the AES example does so with a counter in the KDF input.

**Cost in the bound.** Let `δ` be the probability, under the paper's `KGen`, that
a key is rejected. For an adversary `A`, let `p_r` be the probability that `A`
outputs 1 in the real FSWC-RoR game with the paper's key distribution, `p_r'`
and `p_r''` the same probability conditioned on acceptance and on rejection, and
`p_$` the probability in the random game, which does not use the key. Then
`p_r = (1 - δ) p_r' + δ p_r''`, so

```text
p_r' - p_$ = ((p_r - p_$) - δ (p_r'' - p_$)) / (1 - δ)
|p_r' - p_$| <= (|p_r - p_$| + δ) / (1 - δ)
```

The paper's advantage is `|Pr[b' = b] - 1/2| = |p_r - p_$| / 2`, so for the
conditioned scheme

```text
Adv'(A) <= (Adv(A) + δ/2) / (1 - δ)
```

with `Adv(A)` bounded by Theorem 4.5. Here `δ <= 2^-ℓ + 1/p + ε`, where `ε` is
the gap between `Pr[Eval(Init) = 1]` with `E` and with a random function, which
a one-query PRF distinguisher sees; the `1/p` is the zero key.

A factor `1 / (1 - δ)` alone is **not** enough, as was conjectured in review.
Counterexample: replace `E` by a random function, so that the adversary below
has advantage 0 against the unconditioned scheme. The adversary queries only
the empty window and says "real" on 0. Against the conditioned scheme the real
oracle always answers 0 and the random one answers 1 with probability `2^-ℓ`,
so its advantage is exactly `δ/2 = 2^-(ℓ+1)`. The additive term is therefore
tight. For chunk lengths it is the public fact that, under an accepted key, no
chunk is ever exactly `min` bytes long, where the ideal lengths of Theorem 4.3
would give length `min` with one shared coin of probability `2^-ℓ`.

**Checked numerically.** `docs/rfcs/reliakit-chunk-keyed-reject-bound.py`
enumerates toy schemes (three windows, the first being the empty window,
`λ` in {2, 4, 8}, random key tables) and every deterministic adversary over the
three answers (which covers adaptive and randomized ones), in exact rational
arithmetic: 90,112 scheme and adversary pairs. The bound held in all of them
(the tightest case reached 0.955 of it), the factor-only bound failed in
43,678, and the counterexample gives exactly `δ/2` (`λ = 16`: `δ = 1/16`,
advantage `1/32`).

For the parameters allowed here, `δ/2` is at most `2^-9` (`ℓ = 8`) and
`2^-15` at `ℓ = 14`, and `1 / (1 - δ)` is below 1.004.

## 3. Public API

New items only. Everything in `0.1.0` stays.

### 3.1 `KeyedConfig`

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyedConfig { /* private: min, max, bits */ }

impl KeyedConfig {
    pub const fn new(min: u32, max: u32, bits: u32) -> Result<Self, KeyedConfigError>;
    pub const fn min(&self) -> u32;
    pub const fn max(&self) -> u32;
    pub const fn bits(&self) -> u32;   // ℓ; λ = 2^bits
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeyedConfigError { MinOutOfRange, MaxOutOfRange, BitsOutOfRange, MinAboveMax }
```

- `min` 64 to 1 MiB, `max` 1 KiB to 16 MiB, `min <= max`, `bits` 8 to 22: the
  `0.1.0` size ranges, and the `ℓ` range those sizes allow. `min >= 64` keeps
  the window inside the chunk. No parity rule; nothing is scanned in pairs.
- The paper's parameter is `λ`, so the config takes `bits` directly (decision
  D4). On random data the mean length before `max` truncates is
  `min + 2^bits - 1` (geometric from 0, Theorem 4.3).
- No presets: sizes become permanent once chosen (section 6), and there is no
  installed base to match.
- `Display` and `core::error::Error` for the error, as in `0.1.0`.

### 3.2 The PRF trait

```rust
/// A block cipher used as a PRF on one 16-byte block, supplied by the caller.
pub trait ChunkPrf {
    /// Encrypts one block: E(K_E, block).
    fn eval(&self, block: &[u8; 16]) -> [u8; 16];

    /// Encrypts every block in place. The default calls `eval` on each.
    /// Override it when the cipher handles several independent blocks at once.
    fn eval_blocks(&self, blocks: &mut [[u8; 16]]) {
        for block in blocks {
            *block = self.eval(block);
        }
    }
}

impl<P: ChunkPrf + ?Sized> ChunkPrf for &P { /* forwards */ }
#[cfg(feature = "std")] impl<P: ChunkPrf + ?Sized> ChunkPrf for Box<P> { /* forwards */ }
#[cfg(feature = "std")] impl<P: ChunkPrf + ?Sized> ChunkPrf for std::sync::Arc<P> { /* forwards */ }
#[cfg(feature = "std")] impl<P: ChunkPrf + ?Sized> ChunkPrf for std::rc::Rc<P> { /* forwards */ }
```

Each window's hash depends only on the bytes, never on an earlier cipher output,
so the chunker hashes up to 16 positions ahead and encrypts them in one
`eval_blocks` call. Blocks past a cut are thrown away (at most 15 per chunk), so
work stays linear and the cut points are the same as one `eval` per byte; tests
check both.

### 3.3 `ChunkKey`

```rust
pub struct ChunkKey<P> { /* private: k, k^w, config, prf: P */ }

impl<P: ChunkPrf> ChunkKey<P> {
    /// `poly_key` is read as a big-endian 128-bit integer and reduced mod p.
    pub fn new(config: &KeyedConfig, poly_key: [u8; 16], prf: P) -> Result<Self, ChunkKeyError>;
}

impl<P> ChunkKey<P> {
    pub const fn config(&self) -> &KeyedConfig;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChunkKeyError {
    /// The polynomial key is 0 mod p.
    ZeroPolyKey,
    /// The cipher cuts on the empty window for this configuration (section 2.7).
    EmptyWindowCuts,
}
```

The key is checked for one configuration, because the empty-window test
depends on `bits`. So the key holds its `KeyedConfig` and the chunkers take only
the key (a change from the draft, where they took the configuration too).

- **Polynomial key.** 16 bytes reduced mod `p` (decision D3). The reduction is
  the same constant-time code as the hash (section 4).
- **Zero key rejected** (decision D5). `KGen` may return 0 with probability
  `1/p`; then the hash is just the last byte. Rejecting it changes the key
  distribution by less than `2^-63` and catches an unset key buffer.
- **Borrowed or owned.** The heavy part is the PRF (an AES key schedule is at
  least 176 bytes). The blanket impls in 3.2 cover both without a type
  parameter: `ChunkKey::new(&config, k, &aes)` borrows a cipher,
  `ChunkKey::new(&config, k, aes)` owns it, `ChunkKey::new(&config, k,
  Arc::new(aes))` shares it. `k` and `k^64` (16 bytes) live in each
  `ChunkKey`.
- **No leaking through formatting.** `Debug` prints
  `ChunkKey { config: .., .. }`, the sizes only, and needs no bound on `P`. No
  `Display`, no `PartialEq`, `Clone` only when `P: Clone`. `Debug` of chunkers
  prints the configuration and position only.
- **Erase on drop: not promised.** `reliakit-secret` is a `reliakit-*` crate,
  so it is allowed, but it "does not claim memory zeroization" (its crate docs)
  and only redacts formatting, which `ChunkKey` already does. Without `unsafe`
  there is no volatile write. So it is not used. The AES key is owned by the
  caller's cipher crate (the `aes` crate has an optional `zeroize` feature).
- **Key derivation is the caller's.** The example (section 3.6) gets both keys
  from one secret with the RustCrypto `hkdf` and `sha2` crates, HKDF-SHA256
  with no salt, info `"reliakit-chunk aes" || counter` (16 bytes) and
  `"reliakit-chunk poly" || counter` (16 bytes), `counter` a big-endian `u32`
  that goes up after a rejected key. The reference code's 8-byte polynomial
  key cannot be used as is (item 6 of section 2.4).

### 3.4 One-shot and streaming

```rust
pub fn keyed_chunks<'a, P: ChunkPrf>(
    data: &'a [u8], key: &'a ChunkKey<P>,
) -> KeyedChunks<'a, P>;          // Iterator<Item = Chunk> + FusedIterator

pub struct KeyedChunker<'k, P> { /* private */ }
impl<'k, P: ChunkPrf> KeyedChunker<'k, P> {
    pub fn new(key: &'k ChunkKey<P>) -> Self;
    #[must_use] pub fn push(&mut self, input: &[u8]) -> Push;
    #[must_use] pub fn finish(self) -> Option<u64>;
}
```

`Chunk` and `Push` are the `0.1.0` types. A cut `c` reported by `push` always
equals `e`, the offset just past the last consumed byte, which is within the
`0.1.0` contract (`s - 1 <= c <= e`, `e - c <= 2`), so caller loops written for
`Chunker` work unchanged.

State: the window (64 bytes, a ring buffer), `u`, the chunk length and the
stream position; the batch buffer (16 blocks, 256 bytes) is on the stack of each
`push`. No allocation. `KeyedChunker` borrows the `ChunkKey` (decision D6).

### 3.5 `std::io::Read` adapter

```rust
pub struct KeyedReadChunker<'k, R, P> { /* private */ }
impl<'k, R: std::io::Read, P: ChunkPrf> KeyedReadChunker<'k, R, P> {
    pub fn new(reader: R, key: &'k ChunkKey<P>) -> Self;
    pub fn next_chunk(&mut self) -> std::io::Result<Option<ChunkData<'_>>>;
    pub fn into_inner(self) -> R;
}
```

As `ReadChunker`: one `max`-byte buffer allocated at construction, a slice lent
per chunk, `Interrupted` retried. `max` bytes suffice; a cut never needs a byte
after the chunk.

### 3.6 AES example, outside the published crate

`examples/chunk-keyed-aes/` is a `publish = false` crate with its own
`[workspace]`, listed in the root `exclude`, with exact pins (`aes` 0.8.4,
`hkdf` 0.12.4, `sha2` 0.10.9) and a committed `Cargo.lock`, so `aes` never
enters reliakit's dependency tree. Its `src/main.rs` implements `ChunkPrf` for
AES-128 (one block, and up to 16 blocks through `encrypt_blocks`), derives the
keys as in 3.3, and chunks some data. The `reliakit-chunk` README shows that
file in a block fenced as `rs`, which rustdoc does not run (decision D8). A CI
job builds, lints, tests and runs the crate on every pull request; its tests
check that the README block equals `src/main.rs` byte for byte, replay the
reference vectors with real HKDF-SHA256 and AES-128, and check the
empty-window rejection with a real AES key.

The `aes` crate's documentation says its implementations run in constant time
(AES-NI and ARMv8 instructions, or a bitsliced software fallback). That is the
cipher crate's claim, not this crate's.

## 4. Constant time

**Requirement.** The polynomial hash, the rolling update, the reduction mod `p`,
the key reduction and the `ftob` encoding have no branch, no table lookup and no
early exit that depends on the key or the data.

**How it is written.**

- Field elements are `u64` in `0..p`. Multiplication takes the 128-bit product
  and reduces with `2^64 ≡ 2^32 - 1` and `2^96 ≡ -1 (mod p)`: split the high
  word into 32-bit halves, subtract and add with `overflowing_sub` and
  `overflowing_add`, and turn each carry or borrow into an all-ones or all-zeros
  mask (`0u64.wrapping_sub(flag as u64)`) that adds or removes `2^32 - 1`. A
  final masked subtraction of `p` makes the result canonical. Addition and
  subtraction work the same way. No `if`, `match`, `?`, loop or early `return`
  in these functions.
- `btof` is the byte value; there are no tables anywhere in the keyed mode.
- The window is a ring buffer indexed by the byte count, which does not depend
  on the data or the key.
- `k^64` is computed at key construction with a fixed sequence of 63
  multiplications (no square-and-multiply over the exponent bits, although the
  exponent is public anyway).

**What is not constant time, by design.** Whether a position is a cut is the
output, so the chunking loop branches on it and returns at a cut. The PRF is the
caller's crate.

**How it is checked.**

1. A unit test (`src/keyed/ct.rs`) reads the source of the field module, the
   rolling update and `ftob` (`include_str!`) and fails if they contain `if`,
   `else`, `match`, `while`, `for`, `loop`, `return`, `?`, `&&`, `||`, or any
   indexing other than the ring buffer slot. Crude, but it stops a well-meant
   edit.
2. The CI job `constant-time` compiles the crate in release mode with
   `--cfg reliakit_ct_check -C relocation-model=static`. The cfg marks the
   field functions, the rolling update and `ftob` `#[inline(never)]` (in normal
   builds they are `#[inline]`) and exports hidden wrappers so they are
   compiled; the static relocation model makes their calls direct. It emits
   assembly (`--emit asm`, stable rustc, no extra tools) for
   `x86_64-unknown-linux-gnu` and `aarch64-unknown-none`, and
   `.github/scripts/ct_check.py` fails if those functions contain a
   conditional branch (`j<cc>` and `loop*` on x86-64, `jmp` allowed;
   `b.<cond>`, `cbz`, `cbnz`, `tbz`, `tbnz` on AArch64) or call anything
   outside the checked set. The script has a self-test that runs first. The
   custom cfg is declared in the workspace `check-cfg`.
3. Field results are checked against a plain `u128 % p` model (section 10).

**Limits.** The assembly check covers two targets, the current stable compiler,
and the functions as compiled on their own. Inlined copies in the chunk loop are
not checked one by one, and a future compiler may turn masks into branches.
Rust has no stable optimization barrier for this without `unsafe` or inline
assembly. Timing measurements (dudect style) are not run: they are noisy in CI
and would need a third-party crate. So the docs say "written and checked to be
branch-free on these targets", not "constant time guaranteed".

## 5. Repository rules

Unchanged: zero third-party dependencies (dev and build included), checked with
`cargo tree -p reliakit-chunk` and `cargo package -p reliakit-chunk --list`;
`#![forbid(unsafe_code)]`; `core` only except the `Read` adapter and the
`Box`/`Arc`/`Rc` impls behind `std`; MSRV 1.85; no floating point.

## 6. Stability contract

The FastCDC mode's contract is unchanged; its cut points stay byte-identical.

The keyed mode's contract: for a given `KeyedConfig`, polynomial key, PRF and
input, the cut points are permanent once `0.2.0` is released, on every platform.
That covers `p`, `w`, `btof`, `ftob`, the reading of `c`, the reduction of the
16-byte key, and the Fig. 1 driver. Changing any of them is a major version.

## 7. Security notes

**What may be claimed, and when.** The crate may say that its keyed mode
implements Chk-PHTE of paper A (section 4.2, Fig. 4) with the parameters of
section 2.3, and that paper A proves Theorem 4.5 for that construction under its
assumptions (a PRF-secure block cipher, uniform secret keys), with the bound
quoted exactly. It may say so only after the implementation matches the vectors
of section 10. It does not call the crate, or its use in any product, secure or
provably secure.

**Conditions on the caller.** The cipher must be a good PRF (AES-128 from an
audited crate), both keys secret and uniformly random, and the polynomial key
independent of the cipher key. With a weak cipher or predictable keys nothing is
claimed.

**What it does not hide** (paper A sections 4.1 and 5, paper B section 5.2):

- the total length of the data and the number of chunks,
- the length of the last chunk (excluded from Theorem 4.3),
- repeated content: equal windows give equal decisions, equal chunks are
  visible through deduplication, and low-entropy data shows patterns (paper B
  section 5.2),
- the empty window: such keys are rejected (section 2.7), so no chunk is ever
  exactly `min` bytes long, which is public and content-independent,
- what happens after chunking: compression, padding, packing (section 5),
- timing beyond section 4,
- large volumes under one key: the bound of section 2.6.

**Same key, same boundaries.** Deterministic by design; this is what makes
deduplication work within one key.

**Hostile input.** Chunks stay within `min` and `max`, no panic, linear work.

**Other tools.** No claim that this fixes Borg, Restic or any other tool. About
`fastcdc` the only statement made is that its seed is a `u64` XORed into the
gear table.

### Changes to the first RFC

- Section 7, "Seed": add "For chunk lengths that someone untrusted can see, use
  the keyed mode (`docs/rfcs/reliakit-chunk-keyed.md`). `with_seed` is not a
  security feature."
- Section 9: keep "deriving gear tables from keys" as a non-goal and add that
  keyed chunking is offered by the keyed mode instead.

### README

Near the top:

> Use the keyed mode (`ChunkKey`, `keyed_chunks`) if chunk sizes are visible to
> someone you do not trust. `GearTable::with_seed` is not a security feature: a
> seed is one `u64` XORed into a public table. See Kien Tuong Truong,
> Simon-Philipp Merz, Matteo Scarlata, Felix Günther, Kenneth G. Paterson,
> "Breaking and Fixing Content-Defined Chunking", IACR ePrint 2025/558, and
> Boris Alexeev, Colin Percival, Yan X Zhang, "Chunking Attacks on File Backup
> Services using Content-Defined Chunking", IACR ePrint 2025/532.

## 8. Comparison

No published Rust CDC crate found offers a PRF-based keyed mode; `fastcdc` 5.0.0
has the seed only. secure-kcdc's `prf-chunker` is a research binary (`clap`,
`anyhow`, `hkdf`, `risc0-core` and others), not a library.

## 9. Non-goals

A cipher, a KDF or any cryptographic primitive other than the polynomial hash
mod `p`. Normalization in the keyed mode. Hiding total length or chunk count.
Encryption, padding or compression of chunks. Async adapters.

## 10. Test plan

**Vectors from the reference code, per byte only.** The authors published none.
A generator outside the repository builds `prf-chunker/src/chunker.rs` at
`f3d9c50` with a small recorded patch that exposes the state `u` and the
AES-128 output of `eval` (the reference `eval` returns only the bit, with
`ℓ = 20` fixed), and drives `update`/`eval` byte by byte. It never uses
`chunkify` or its chunk boundaries. It runs on x86-64 (little-endian, so the
reference `ftob` equals this crate's); the dependency versions resolved at
generation time, the toolchain and the commit are written next to the
hardcoded vectors, as for the `0.1.0` fastcdc vectors. Recorded:

- for three master keys, the HKDF-derived AES key and `K_poly`,
- for several inputs (random, all zeros, all `0xFF`, shorter than `w`,
  exactly `w`, longer), at every position: `u`, the 16-byte PRF input, the
  16-byte AES output, and the bit for `ℓ = 20`.

As generated: three master keys (all zeros, bytes 1 to 32, and pseudo-random),
four inputs (100 pseudo-random bytes, 70 zeros, 70 `0xFF`, the bytes 0 to 255),
1,488 positions in all. The file is
`crates/reliakit-chunk/tests/keyed/reference_vectors.txt`; its header records
the commit, the patch hash, the dependency versions (the reference's minimum
versions; the newest compatible ones gave identical output) and the toolchain.
The generator itself is kept for review in
`docs/rfcs/reliakit-chunk-keyed-vectors/`; nothing builds it.

Checked in two places:

1. In the crate, in CI, with no cipher: a test-only PRF replays the recorded AES
   outputs for the recorded blocks and records the blocks it is asked for, so
   the hash and `ftob` are checked at every position, and the cut decision and
   where the first chunk ends are checked at `ℓ = 20` and `ℓ = 8`.
2. In `examples/chunk-keyed-aes/tests/`, in CI, with the real `aes`, `hkdf` and
   `sha2` crates: the HKDF derivation of both keys, every AES output, both the
   one-block and the batched path, and the chunker's blocks and first cut at
   `ℓ = 20` and `ℓ = 8`. The `bench/chunk-keyed` tests check the same AES
   outputs for the benchmark's wrappers.

**Chunk boundaries** are tested against a direct transcription of Fig. 1 and
Fig. 4 in the test code (a slow model that keeps the window and calls
`WindowEval`), with a test PRF, over random inputs and configurations.

**Field arithmetic** against `u128 % p`: random pairs, the edge values 0, 1,
`2^32 - 1`, `2^32`, `p - 1`, `2^64 - 1`, and the 16-byte key reduction against
`u128 % p` as well.

**Properties**, with the crate's hand-written PRNG and a test PRF (a mixing
function in tests only, never exported, documented as not a PRF):

- streaming equals one-shot for every split point of each test input, including
  one byte per push and empty pushes,
- `eval_blocks` batching equals one `eval` per byte,
- chunks concatenate to the input, all but the last are at least `min`, all are
  at most `max`, on random and hostile input, including a PRF that always cuts
  (every chunk `min`), one that never cuts (every chunk `max`), and all-equal
  bytes,
- the empty-window case: a PRF whose output on `ftob(0)` is a cut is rejected
  with `EmptyWindowCuts`, at that `bits` and not at a larger one; the rate is
  about `2^-bits` over many test keys; a real AES-128 key that triggers it is
  pinned in the example crate; a PRF that cuts everywhere except on `ftob(0)`
  gives every chunk `min + 1` bytes,
- same key and input give the same cut points across runs and on
  `i686-unknown-linux-gnu` (pinned ends); the vectors pin the PRF input bytes
  for known states,
- different polynomial keys or PRF keys give different cut points on random data,
- the PRF is called at most once per byte plus at most 15 per chunk (counted by
  a test PRF),
- borrowed, owned, `Box`, `Arc` and cloned keys give the same cut points,
- `ChunkKey` and chunker `Debug` output contains no key bytes,
- `ZeroPolyKey` for keys equal to 0 mod `p` (all zeros, and `p` itself).

**FastCDC mode untouched.** Every `0.1.0` test and vector passes unchanged.

**Constant time.** The source scan test and the assembly CI job of section 4.

**Builds.** `--no-default-features`, the four CI `no_std` targets, MSRV 1.85.
Coverage target and `cargo mutants` as for `0.1.0`.

## 11. README

The crate README has a "Keyed mode" section: when to use it, both papers cited,
the AES example (section 3.6), what the paper proves and what it does not hide,
the two differences from the paper, the constant-time wording "checked
branch-free on x86_64 and aarch64", the volume table of section 2.6 with "one key
per bounded data set" and "a limit of the proof, not a known attack", and the
benchmark with the slowdown stated plainly. The intro says to use the keyed
mode when chunk sizes are visible to someone untrusted, and that
`GearTable::with_seed` is not a security feature.

## 12. Performance

A benchmark crate `bench/chunk-keyed/`, set up like `bench/partial-json-compare/`:
`publish = false`, its own `[workspace]`, exact version pins, a committed
`Cargo.lock`, listed in the root `exclude`, not built by CI. Its tests check its
AES wrappers against the vectors and that both FastCDC implementations cut
alike. The AES example lives in `examples/chunk-keyed-aes` instead (3.6).

It reports MB/s over the same random inputs for:

- the keyed mode with `aes`, one block per call and with `eval_blocks`,
- the FastCDC mode with the default table,
- `fastcdc` 5.0.0 `v2020` with a seed,

for `ℓ` 14 and 20 with matching sizes, with CPU, OS, toolchain and whether the
CPU has AES instructions. The keyed mode does two field multiplications and one
AES call per byte where FastCDC does a shift, an add and a table lookup, so it
is expected to be several times slower; the paper reports 57% to 104% over its
own implementation without AES. Every measured number is shown.

## 13. Decisions

All decided in review:

- **D1. Who implements what.** Option (a): reliakit implements only the keyed
  polynomial hash modulo `p = 2^64 - 2^32 + 1` (and the window and chunking
  around it); the caller brings AES-128 through `ChunkPrf` and derives both
  keys. No cipher or KDF code here. Constant time as in section 4. Explicit,
  platform-independent byte layout (section 2.3). The reference `chunkify` loop
  is not copied and no vector comes from its boundaries. No normalization
  (section 2.5).
- **D2. The chunking driver.** Fig. 1 exactly, with keys whose empty-window
  decision is 1 rejected (section 2.7), recorded as a deviation from the paper
  with its cost in the bound.
- **D3. Polynomial key input.** 16 bytes, big-endian, reduced mod `p`.
- **D4. Size parameter.** `bits` (`ℓ`) directly.
- **D5. Zero polynomial key.** Rejected.
- **D6. Owned keys in chunkers.** Borrow only in `0.2.0`.
- **D7. Hash width.** One hash in `F_p`; section 2.6 documents the limit, in the
  README too.
- **D8. README example.** No `ignore` block. The AES example is the
  `examples/chunk-keyed-aes` crate, built, tested and run in CI, and the
  README's copy is checked against it byte for byte (section 3.6).
- **D9. Batch size.** 16, private. It does not affect cut points.
- **Constant-time wording.** "Checked branch-free on these targets", not
  "constant time guaranteed".

## Verification done for this RFC

- Paper A read in full: sections 1 to 6, the references, appendices A to D.
  The construction (section 4.2, Fig. 4), the notions (section 4.1, Figs. 2 and
  3), Theorems 4.3 and 4.5, Lemma 4.4, Theorems B.1 and B.2 and the games of
  Fig. 7 were cross-checked against each other.
- Paper B read in the arXiv HTML version: sections 1.1, 2.4, 3.5 and 5.
- secure-kcdc at `f3d9c50` read in full (`chunker.rs`, `chunkmaker.rs`,
  `main.rs`, READMEs); risc0-core 1.1.3 checked for the modulus, canonical
  representation and `to_u32_words`. Item 3 of section 2.4 is from reading the
  code.
- Phase 2: the reference `update` and `eval` were run byte by byte to make the
  vectors (section 10); this crate matches them at all 1,488 positions, with a
  stand-in cipher in its own tests and with real AES-128 in the example crate.
- The bound of section 2.7 was derived and checked by exhaustive exact
  computation on toy schemes.
- The bound table in section 2.6 was computed from Theorem 4.5 with `w = 64`
  and `|F| = p`.
