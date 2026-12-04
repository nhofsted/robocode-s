#!/usr/bin/env python3
"""Prototype: the site's `data/v1/tags/<division>.json` (types.ts `StyleTags`) from the
behaviour tags (analyze.py) and, for bots with none of them, their code family (ancestry.py).

Usage: site_tags.py DATA_DIR OUT_JSON
"""

import json
import sys
from collections import Counter, defaultdict
from datetime import datetime, timezone

# Behaviour tags shown on the map, in legend order (most telling first), with what earns them.
TAGS = [
    ("rammer", "Rammer", "Drives into its opponent: frequent collisions while closing in."),
    ("shielder", "Bullet shielder", "Stands still and shoots the opponent's bullets out of the air in most battles."),
    ("situational-shielder", "Shields when it can",
     "Shoots the opponent's bullets out of the air against some opponents (simple guns), moves against others."),
    ("mirror", "Mirror", "Moves to the point opposite its opponent, copying its movement."),
    ("head-on-gun", "Head-on gun", "Most shots aim straight at where the opponent is."),
    ("linear-gun", "Linear gun", "Many shots lead the opponent along its current course (linear or circular aim)."),
    ("stop-and-go", "Stop and go", "Mostly still; moves when the opponent fires."),
    ("dodger", "Dodges on fire", "Changes direction right after the opponent fires, more than chance."),
    ("oscillator", "Oscillator", "Reverses direction at a regular rhythm."),
    ("wall-hugger", "Wall-hugger", "Spends most of the battle along the walls."),
    ("stationary", "Stationary", "Hardly moves."),
]
# Families need this many bots to get a tag; at most this many families.
MIN_FAMILY = 4
MAX_FAMILIES = 5


def short(bot_id):
    return bot_id.rsplit(".", 1)[-1]


def main():
    root, out = sys.argv[1], sys.argv[2]
    t = json.load(open(f"{root}/tags.json"))["tags"]
    anc = json.load(open(f"{root}/ancestry.json"))
    parent = {x: p[0] for x, p in anc["parent"].items()}
    bots = {}
    for b, ts in t.items():
        keep = [x for tid, _, _ in TAGS for x in ts if x == tid]
        if keep:
            bots[b] = keep
    # Families: the bots that share a root; named after the member most others copied from.
    roots = {}
    for x in parent:
        r, seen = x, set()
        while r in parent and r not in seen:
            seen.add(r)
            r = parent[r]
        roots[x] = r
    members = defaultdict(set)
    for x, r in roots.items():
        members[r].update({x, r})
    children = Counter(parent.values())
    families = sorted((m for m in members.values() if len(m) >= MIN_FAMILY), key=len, reverse=True)
    family_tags = []
    for m in families[:MAX_FAMILIES]:
        hub = max(sorted(m), key=lambda x: children.get(x, 0))
        fid = f"family-{short(hub).lower()}"
        # Only where no behaviour tag describes the bot better.
        untagged = [x for x in m if x not in bots]
        if len(untagged) < 2:
            continue
        family_tags.append((fid, f"{short(hub)} family",
                            f"Shares much of its code with {short(hub)} ({len(m)} related bots)."))
        for x in untagged:
            bots[x] = [fid]
    data = {
        "schema": 1,
        "division": "1v1",
        "generatedAt": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "tags": [{"id": i, "name": n, "description": d} for i, n, d in TAGS + family_tags],
        "bots": dict(sorted(bots.items())),
    }
    json.dump(data, open(out, "w"), separators=(",", ":"))
    counts = Counter(x for ts in bots.values() for x in ts)
    for i, n, _ in TAGS + family_tags:
        print(f"{n:24} {counts.get(i, 0)}")
    print(len(bots), "bots tagged", file=sys.stderr)


if __name__ == "__main__":
    main()
