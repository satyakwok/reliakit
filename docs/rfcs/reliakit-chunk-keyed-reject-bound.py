#!/usr/bin/env python3
# Exact check of the bound in section 2.7 of docs/rfcs/reliakit-chunk-keyed.md.
# Run: python3 docs/rfcs/reliakit-chunk-keyed-reject-bound.py
# Exact check of the cost of rejecting keys whose empty-window decision is 1.
# Toy RoR game: 3 windows (window 0 is the empty window), a scheme is a list of
# keys, each giving 3 decision bits. Real world: uniform key, its bits.
# Random world: 3 independent Ber(1/lam) coins (the table T makes repeats
# consistent; all 3 windows are distinct here). An adversary queries all
# windows and outputs f(bits); every deterministic f over the 8 outcomes is
# enumerated, which covers every adaptive or randomized adversary.
# Advantage in the paper's form: |Pr[b' = b] - 1/2| = 1/2 |P_real(f=0) - P_rand(f=0)|.
import itertools, random
from fractions import Fraction as Fr

def dist_real(keys):
    d = {}
    for k in keys:
        d[k] = d.get(k, 0) + Fr(1, len(keys))
    return d

def dist_rand(lam):
    p = Fr(1, lam)
    return {v: (p if v[0] else 1 - p) * (p if v[1] else 1 - p) * (p if v[2] else 1 - p)
            for v in itertools.product((0, 1), repeat=3)}

def adv(dr, dz, f):
    pr = sum(q for v, q in dr.items() if f[v] == 0)
    pz = sum(q for v, q in dz.items() if f[v] == 0)
    return abs(pr - pz) / 2

outcomes = list(itertools.product((0, 1), repeat=3))
funcs = [dict(zip(outcomes, bits)) for bits in itertools.product((0, 1), repeat=8)]
rng = random.Random(1)
worst_ratio = Fr(0)
factor_only_fails = 0
checked = 0
for trial in range(400):
    lam = rng.choice([2, 4, 8])
    n = rng.randint(lam, 4 * lam)
    keys = [tuple(int(rng.random() < 1 / lam) for _ in range(3)) for _ in range(n)]
    acc = [k for k in keys if k[0] == 0]
    if not acc or len(acc) == len(keys):
        continue
    delta = 1 - Fr(len(acc), len(keys))
    dr, dra, dz = dist_real(keys), dist_real(acc), dist_rand(lam)
    adv_all = max(adv(dr, dz, f) for f in funcs)        # best adversary, all keys
    for f in funcs:
        a, a2 = adv(dr, dz, f), adv(dra, dz, f)
        checked += 1
        # proven: Adv' <= (Adv + delta/2) / (1 - delta), per adversary
        assert a2 <= (a + delta / 2) / (1 - delta), (a, a2, delta)
        if a2 > a / (1 - delta):
            factor_only_fails += 1
    worst_ratio = max(worst_ratio, max(adv(dra, dz, f) for f in funcs) / ((adv_all + delta / 2) / (1 - delta)))

# The adversary that only looks at the empty window, against an ideal scheme
# (real decisions on each window are independent Ber(1/lam) over the key).
lam = 16
ideal = [v for v, q in dist_rand(lam).items() for _ in range(int(q * lam**3))]
acc = [k for k in ideal if k[0] == 0]
delta = 1 - Fr(len(acc), len(ideal))
f = {v: v[0] for v in outcomes}          # say "real" (0) iff empty window gives 0
print("checked adversary/scheme pairs:", checked)
print("bound (Adv + delta/2)/(1 - delta) held in all; tightest ratio:", float(worst_ratio))
print("cases where the factor-only bound Adv/(1-delta) fails:", factor_only_fails)
print("ideal scheme, lam=16: delta =", delta, " Adv(all keys) =", adv(dist_real(ideal), dist_rand(lam), f),
      " Adv(accepted keys) =", adv(dist_real(acc), dist_rand(lam), f), "= delta/2:", adv(dist_real(acc), dist_rand(lam), f) == delta / 2)
