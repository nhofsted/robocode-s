#!/usr/bin/env python3
"""Prototype: compact page data (position, tags, key features, 5 style neighbours) per bot.

Usage: export.py DATA_DIR OUT_JSON
"""

import json
import sys

KEYS = ["rams", "approach", "mirror_vel", "copy_vel", "opp_bb", "shield_rounds", "wall",
        "corner", "still", "turn_rate", "power"]


def main():
    root, out = sys.argv[1], sys.argv[2]
    m = json.load(open(f"{root}/map.json"))
    t = json.load(open(f"{root}/tags.json"))
    bots = []
    for b in m["bots"]:
        f = t["features"].get(b["id"], {})
        bots.append([
            b["id"], round(b["x"], 4), round(b["y"], 4), t["tags"].get(b["id"], []),
            [round(f.get(k, 0), 2) for k in KEYS], f.get("n", 0),
            [j for j, _ in b["near"][:5]],
        ])
    with open(out, "w") as fh:
        json.dump({"generated": m["generatedAt"], "keys": KEYS, "bots": bots}, fh,
                  separators=(",", ":"))


if __name__ == "__main__":
    main()
