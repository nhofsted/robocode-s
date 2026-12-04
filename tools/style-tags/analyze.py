#!/usr/bin/env python3
"""Prototype: per-bot behaviour features and style tags from style_features output.

Usage: analyze.py DATA_DIR  (reads map.json, manifest.jsonl, features.tsv; writes tags.json)
"""

import csv
import json
import math
import statistics as st
import sys
from collections import defaultdict

REFERENCE = [
    "sample.RamFire", "supersample.SuperRamFire", "radnor.RamRod", "wiki.WaveRammer",
    "stelo.RamTrackSurfer", "stelo.Mirror", "stelo.MirrorMicro", "suh.nano.MirrorH",
    "suh.nano.AngularMirrorC", "wiki.BasicBulletShielder", "dsekercioglu.shield.ColdBreath",
    "sample.Walls", "supersample.SuperWalls", "sample.Corners", "sample.SpinBot",
    "sample.Crazy", "sample.Tracker", "sample.SittingDuck", "sample.Fire", "jk.mega.DrussGT",
    "kawigi.sbf.FloodMicro", "kawigi.sbf.Barracuda", "kawigi.micro.Shiz", "nz.jdc.nano.NeophyteSRAL",
    "kc.nano.Splinter", "TCMI.Enyo", "robar.nano.Mosquito", "kawigi.sbf.FloodHT",
    "pez.micro.Aristocles", "jam.mini.Raiko", "wiki.BasicGFSurfer", "voidious.Diamond",
    "voidious.Dookious", "And.BasicSurfer", "kc.serpent.WaveSerpent", "abc.Shadow",
    "pe.SandboxDT", "cx.mini.Cigaret", "pez.rumble.CassiusClay", "jk.melee.Neuromancer",
    "kc.mega.BeepBoop", "rsalesc.roborio.Roborio", "jk.precise.Wintermute",
]

# Tag rules on per-bot feature means. Each: (tag, feature, op, threshold, colour).
RULES = {
    "rammer": lambda f: f["rams"] > 8 and f["approach"] > 1.5,
    "mirror": lambda f: f["mirror_vel"] > 0.6,
    "copycat": lambda f: f["copy_vel"] > 0.6 and f["approach"] < 1,
    # Shielding rounds: stands still and answers each shot, or stops shots with tiny bullets.
    "shielder": lambda f: f["shield_rounds"] >= 0.6 and f["opp_bb"] > 0.3,
    "situational-shielder": lambda f: 0.2 <= f["shield_rounds"] < 0.6 and f["opp_bb"] > 0.3,
    "wall-hugger": lambda f: f["wall"] > 0.7 and f["corner"] < 0.5,
    "corner": lambda f: f["corner"] > 0.5 and f["speed"] < 3,
    "stationary": lambda f: f["still"] > 0.7,
    "spinner": lambda f: f["turn_rate"] > 6,
    # Guns: shots that a model explains (within 2 degrees, clearly better than the others).
    "head-on-gun": lambda f: f["gun_hot"] > 0.6 and f["shield_rounds"] < 0.2,
    "linear-gun": lambda f: max(f["gun_lin"], f["gun_circ"]) > 0.3 and f["gun_hot"] < 0.3,
    # Fires a lot, but no simple model explains the shots: guess factor, pattern matching, KNN.
    "learning-gun": lambda f: f["fire_rate"] > 4 and f["gun_hot"] < 0.35 and f["gun_lin"] < 0.2
    and f["gun_circ"] < 0.2 and f["shield_rounds"] < 0.2,
    "random-orbiter": lambda f: f["lateral"] > 5.2 and 0 <= f["dist_cv"] < 0.25 and f["rev_cv"] > 0.7,
    # Wave surfing: reverses as enemy waves pass, and simple aim rarely hits it.
    "surfer": lambda f: 0 <= f["simple_hit"] <= 0.12 and f["wave_react"] >= 1.3 and f["still"] < 0.3
    and f["rams"] < 8,
    # Seeks the shadows its own bullets cast on enemy waves.
    "shadower": lambda f: f["shadow_lift"] >= 2.6 and f["shadow_in"] >= 0.1 and f["dist"] > 330
    and 0 <= f["simple_hit"] <= 0.15 and f["rams"] < 8,
    # Bullet power: always the same, or harder shots close by.
    "constant-power": lambda f: 0 <= f["power_sd"] < 0.1 and f["fire_rate"] > 1,
    "power-by-distance": lambda f: f["power_sd"] >= 0.1 and -1.0 <= f["power_dist"] <= -0.6,
    # Movement that answers the opponent's shots.
    "dodger": lambda f: f["fire_react"] > 1.7 and f["rams"] < 8,
    "stop-and-go": lambda f: f["speed_on_fire"] > 2 and f["still"] > 0.2 and f["shield_rounds"] < 0.2,
    "oscillator": lambda f: 0 <= f["rev_cv"] < 0.35 and f["rev_rate"] > 1.5,
}


def main():
    root = sys.argv[1]
    m = json.load(open(f"{root}/map.json"))
    feats = {}
    with open(f"{root}/features.tsv") as f:
        for row in csv.DictReader(f, delimiter="\t"):
            key = (row.pop("path"), int(row.pop("me")))
            feats[key] = {k: float(v) for k, v in row.items()}
    per = defaultdict(list)
    for line in open(f"{root}/manifest.jsonl"):
        r = json.loads(line)
        x = feats.get((r["path"], r["me"]))
        if x:
            per[r["bot"]].append(x)
    cols = [c for c in next(iter(feats.values())) if c != "won"]
    bots = {}
    for b, rows in per.items():
        # Weight rounds by length so short deaths don't dominate.
        w = [max(r["turns"], 1) for r in rows]
        bots[b] = {}
        for c in cols:
            # -1 (-2 for a correlation) marks a value a round can't give (too few shots...).
            pairs = [(r[c], wi) for r, wi in zip(rows, w)
                     if c == "approach" or (r[c] > -1.5 if c == "power_dist" else r[c] >= 0)]
            bots[b][c] = (sum(v * wi for v, wi in pairs) / sum(wi for _, wi in pairs)
                          if pairs else -1.0)
        bots[b]["n"] = len(rows)
        # Shadows only from rounds without shielding (a shielder's bullets meet the waves anyway).
        moving = [r for r in rows if r["still"] < 0.5 and r["opp_bb"] < 0.4 and r["shadow_ctrl"] >= 0]
        si = sum(r["shadow_in"] for r in moving)
        sc = sum(r["shadow_ctrl"] for r in moving)
        bots[b]["shadow_lift"] = si / sc if sc > 0 and len(moving) >= 10 else -1.0
        bots[b]["shield_rounds"] = sum(
            (r["still"] > 0.85 and r["shield_react"] > 0.9) or (r["opp_bb"] > 0.4 and r["power"] < 0.3)
            for r in rows) / len(rows)
    print(f"{len(bots)} bots with features, of {len(m['bots'])} on the map")

    def q(c, p):
        vals = sorted(v[c] for v in bots.values())
        return vals[min(len(vals) - 1, int(p * len(vals)))]

    show = ["power", "power_sd", "power_dist", "fire_rate", "dist", "hit_rate"] if "--power" in sys.argv else ["wave_react", "simple_hit", "shadow_in", "shadow_ctrl", "shadow_lift", "fire_react",
            "rev_rate", "hit_rate", "dist"] if "--wave" in sys.argv else ["gun_hot", "gun_lin", "gun_circ", "dist_cv", "rev_rate", "rev_cv", "fire_react",
            "speed_on_fire", "hit_rate", "dist"] if "--gun" in sys.argv else ["shield_rounds", "rams", "approach", "close", "mirror_vel", "copy_vel", "my_bb", "opp_bb",
            "shield_react", "wall", "corner", "still", "speed", "lateral", "turn_rate",
            "fire_rate", "power", "mirror_pos"]
    print("\n%-32s" % "percentile" + "".join(f"{c[:9]:>10}" for c in show))
    for p in (0.5, 0.9, 0.97, 0.99):
        print("%-32s" % f"p{int(p*100)}" + "".join(f"{q(c, p):10.2f}" for c in show))
    print()
    for b in REFERENCE:
        if b in bots:
            print("%-32s" % b[:32] + "".join(f"{bots[b][c]:10.2f}" for c in show))
        else:
            print("%-32s (no data)" % b)

    tags = {b: [t for t, rule in RULES.items() if rule(f)] for b, f in bots.items()}
    print()
    for t in RULES:
        names = sorted(b for b, ts in tags.items() if t in ts)
        print(f"{t}: {len(names)}  {', '.join(names[:40])}{' ...' if len(names) > 40 else ''}")

    # Do tags cluster on the map? Share of each tagged bot's 10 true style neighbours with the
    # same tag, against the tag's base rate.
    idx = [b["id"] for b in m["bots"]]
    print("\ntag clustering (share of 10 nearest style neighbours with the same tag):")
    for t in RULES:
        members = [i for i, b in enumerate(m["bots"]) if t in tags.get(b["id"], [])]
        if len(members) < 3:
            continue
        base = len(members) / len(m["bots"])
        same = st.mean(
            sum(t in tags.get(idx[j], []) for j, _ in m["bots"][i]["near"]) / len(m["bots"][i]["near"])
            for i in members
        )
        xs = [m["bots"][i]["x"] for i in members]
        ys = [m["bots"][i]["y"] for i in members]
        spread = math.sqrt(st.pvariance(xs) + st.pvariance(ys))
        print(f"  {t:12} n={len(members):4}  same-tag neighbours {same:5.1%}  base rate {base:5.1%}"
              f"  map spread {spread:.2f}")
    json.dump({"tags": tags, "features": bots}, open(f"{root}/tags.json", "w"))


if __name__ == "__main__":
    main()
