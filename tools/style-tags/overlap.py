#!/usr/bin/env python3
"""Prototype: how far behaviour similarity agrees with the style map's results similarity.

Usage: overlap.py DATA_DIR  (needs numpy; reads map.json and tags.json from analyze.py)

For each bot, the share of its 10 nearest neighbours by standardised behaviour features that are
also among its 10 true nearest style neighbours (by results); chance is 10 / bots.
"""

import json
import sys

import numpy as np

FEATURES = ["rams", "approach", "close", "dist", "lateral", "speed", "still", "wall", "corner",
            "mirror_vel", "copy_vel", "turn_rate", "fire_rate", "power", "hit_rate", "opp_bb",
            "shield_rounds", "gun_hot", "gun_lin", "gun_circ", "dist_cv", "rev_rate", "rev_cv",
            "fire_react", "speed_on_fire", "wave_react", "simple_hit", "shadow_lift"]


def main():
    root = sys.argv[1]
    m = json.load(open(f"{root}/map.json"))
    f = json.load(open(f"{root}/tags.json"))["features"]
    ids = [b["id"] for b in m["bots"]]
    cols = [c for c in FEATURES if c in f[ids[0]]]
    x = np.array([[f[i].get(c, 0.0) for c in cols] for i in ids], dtype=float)
    # Undefined values (-1) get the column median; rank-transform so outliers don't dominate.
    for j in range(x.shape[1]):
        col = x[:, j]
        bad = col < -0.99 if cols[j] not in ("approach",) else np.zeros_like(col, dtype=bool)
        col[bad] = np.median(col[~bad]) if (~bad).any() else 0.0
        x[:, j] = col.argsort().argsort() / (len(col) - 1)
    d = ((x[:, None, :] - x[None, :, :]) ** 2).sum(-1)
    np.fill_diagonal(d, np.inf)
    near_b = np.argsort(d, axis=1)[:, :10]
    shares = [len(set(near_b[i]) & {j for j, _ in m["bots"][i]["near"]}) / 10 for i in range(len(ids))]
    print(f"{len(cols)} features; behaviour neighbours that are also style neighbours: "
          f"{np.mean(shares):.1%} (chance {10 / len(ids):.1%})")


if __name__ == "__main__":
    main()
