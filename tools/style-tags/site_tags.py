#!/usr/bin/env python3
"""Prototype: the site's `data/v1/tags/<division>.json` (types.ts `StyleTags`) from the
behaviour tags (analyze.py). Code families (ancestry.py) were tried and left out: they cluster
weakly on the map and cover few bots (owner, 2026-12-04).

Usage: site_tags.py DATA_DIR OUT_JSON
"""

import json
import sys
from collections import Counter
from datetime import datetime, timezone

# Behaviour tags shown on the map, in legend order (most telling first), with what earns them.
TAGS = [
    ("rammer", "Rammer", "Drives into its opponent: frequent collisions while closing in."),
    ("shielder", "Bullet shielder", "Stands still and shoots the opponent's bullets out of the air in most battles."),
    ("situational-shielder", "Shields when it can",
     "Shoots the opponent's bullets out of the air against some opponents (simple guns), moves against others."),
    ("surfer", "Wave surfer",
     "Reacts to each enemy bullet's wave as it passes, and simple aim rarely hits it."),
    ("shadower", "Bullet shadows", "Moves into the gaps its own bullets cut in the enemy's waves."),
    ("mirror", "Mirror", "Moves to the point opposite its opponent, copying its movement."),
    ("head-on-gun", "Head-on gun", "Most shots aim straight at where the opponent is."),
    ("linear-gun", "Linear gun", "Many shots lead the opponent along its current course (linear or circular aim)."),
    ("stop-and-go", "Stop and go", "Mostly still; moves when the opponent fires."),
    ("dodger", "Dodges on fire", "Changes direction right after the opponent fires, more than chance."),
    ("oscillator", "Oscillator", "Reverses direction at a regular rhythm."),
    ("wall-hugger", "Wall-hugger", "Spends most of the battle along the walls."),
    ("stationary", "Stationary", "Hardly moves."),
]


def main():
    root, out = sys.argv[1], sys.argv[2]
    t = json.load(open(f"{root}/tags.json"))["tags"]
    bots = {}
    for b, ts in t.items():
        keep = [x for tid, _, _ in TAGS for x in ts if x == tid]
        if keep:
            bots[b] = keep
    data = {
        "schema": 1,
        "division": "1v1",
        "generatedAt": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "tags": [{"id": i, "name": n, "description": d} for i, n, d in TAGS],
        "bots": dict(sorted(bots.items())),
    }
    json.dump(data, open(out, "w"), separators=(",", ":"))
    counts = Counter(x for ts in bots.values() for x in ts)
    for i, n, _ in TAGS:
        print(f"{n:24} {counts.get(i, 0)}")
    print(len(bots), "bots tagged", file=sys.stderr)


if __name__ == "__main__":
    main()
