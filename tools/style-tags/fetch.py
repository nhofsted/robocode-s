#!/usr/bin/env python3
"""Prototype: download a sample of 1v1 recordings per bot of a rumble's style map.

Usage: fetch.py OUT_DIR [RUMBLE] [ROUNDS_PER_OPP] [MAX_OPPS]

Writes OUT_DIR/map.json, OUT_DIR/manifest.jsonl (one line per (bot, track): bot, opp, path,
me) and the tracks under OUT_DIR/tracks/. Already downloaded tracks are skipped.
"""

import concurrent.futures as cf
import json
import os
import sys
import urllib.parse
import urllib.request

BASE = "https://rumble.planethofstede.be"
UA = {"User-Agent": "robocode-s-style-tags-prototype"}


def get(path):
    req = urllib.request.Request(BASE + urllib.parse.quote(path), headers=UA)
    with urllib.request.urlopen(req, timeout=60) as r:
        return r.read()


def pick(idx, per_opp, max_opps):
    """Up to per_opp rounds from each of up to max_opps opponents, spread over the list."""
    pairs = [p for p in idx["pairs"] if p["rounds"]]
    if len(pairs) > max_opps:
        step = len(pairs) / max_opps
        pairs = [pairs[int(i * step)] for i in range(max_opps)]
    for p in pairs:
        rounds = p["rounds"]
        if len(rounds) > per_opp:
            step = len(rounds) / per_opp
            rounds = [rounds[int(i * step)] for i in range(per_opp)]
        for r in rounds:
            yield p, r


def main():
    out = sys.argv[1]
    rumble = sys.argv[2] if len(sys.argv) > 2 else "1v1"
    per_opp = int(sys.argv[3]) if len(sys.argv) > 3 else 2
    max_opps = int(sys.argv[4]) if len(sys.argv) > 4 else 20
    os.makedirs(os.path.join(out, "tracks"), exist_ok=True)
    m = json.loads(get(f"/data/v1/map/{rumble}.json"))
    with open(os.path.join(out, "map.json"), "w") as f:
        json.dump(m, f)
    ids = [b["id"] for b in m["bots"]]

    def index(bot):
        try:
            return bot, json.loads(get(f"/data/v1/rec/1v1/{bot}.json"))
        except Exception as e:  # noqa: BLE001 - a bot without recordings has no file
            return bot, None

    jobs = {}
    lines = []
    with cf.ThreadPoolExecutor(8) as ex:
        for bot, idx in ex.map(index, ids):
            if idx is None:
                print("no index", bot, file=sys.stderr)
                continue
            me_x = f"{bot}_{idx['sha16']}"
            for p, r in pick(idx, per_opp, max_opps):
                opp_x = f"{p['opp']}_{p['oppSha16']}"
                a, b = (me_x, opp_x) if bot < p["opp"] else (opp_x, me_x)
                url = f"/rec/e{idx['engine']}/1v1/{a}/{b}/{r[0]}.track"
                rel = f"tracks/{a}__{b}/{r[0]}.track"
                jobs[rel] = url
                lines.append({"bot": bot, "opp": p["opp"], "path": rel, "me": r[4]})
    print(len(lines), "rows,", len(jobs), "tracks", file=sys.stderr)
    with open(os.path.join(out, "manifest.jsonl"), "w") as f:
        for line in lines:
            f.write(json.dumps(line) + "\n")

    def download(item):
        rel, url = item
        dst = os.path.join(out, rel)
        if os.path.exists(dst):
            return 0
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        try:
            data = get(url)
        except Exception as e:  # noqa: BLE001
            print("fail", url, e, file=sys.stderr)
            return 0
        with open(dst + ".part", "wb") as f:
            f.write(data)
        os.replace(dst + ".part", dst)
        return len(data)

    done = total = 0
    with cf.ThreadPoolExecutor(8) as ex:
        for n in ex.map(download, jobs.items()):
            done += 1
            total += n
            if done % 2000 == 0:
                print(done, "of", len(jobs), total // 1_000_000, "MB", file=sys.stderr)
    print("done", done, total // 1_000_000, "MB", file=sys.stderr)


if __name__ == "__main__":
    main()
