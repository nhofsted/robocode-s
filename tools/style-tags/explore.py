#!/usr/bin/env python3
"""Prototype: communities of the style map's neighbour graph, described by behaviour features
and by the words of the bots' own descriptions.

Usage: explore.py DATA_DIR [RESOLUTION]  (needs numpy, networkx; fetches bots/<id>.json once)
Writes DATA_DIR/clusters.json.
"""

import concurrent.futures as cf
import json
import math
import os
import re
import sys
import urllib.parse
import urllib.request
from collections import Counter

import networkx as nx
import numpy as np

BASE = "https://rumble.planethofstede.be"
STOP = set("""a an the and or of to in on for with is it this that by from at as be are was my
his its not no but if so than then very more most just only also can will all one two bot
robot robocode version v uses use using new fixed fix some first""".split())


def details(root, ids):
    path = f"{root}/bots.json"
    if os.path.exists(path):
        return json.load(open(path))

    def get(i):
        url = BASE + urllib.parse.quote(f"/data/v1/bots/{i}.json")
        req = urllib.request.Request(url, headers={"User-Agent": "robocode-s-style-tags-prototype"})
        try:
            with urllib.request.urlopen(req, timeout=60) as r:
                d = json.loads(r.read())
            v = d["versions"][0] if d.get("versions") else {}
            return i, {"description": d.get("description") or "", "author": d["author"]["name"],
                       "homepage": d.get("homepage"), "codesize": v.get("codesize")}
        except Exception:  # noqa: BLE001
            return i, {"description": "", "author": "", "homepage": None, "codesize": None}

    with cf.ThreadPoolExecutor(8) as ex:
        out = dict(ex.map(get, ids))
    json.dump(out, open(path, "w"))
    return out


def words(text):
    return {w for w in re.findall(r"[a-z][a-z0-9/-]+", text.lower()) if w not in STOP and len(w) > 2}


def main():
    root = sys.argv[1]
    res = float(sys.argv[2]) if len(sys.argv) > 2 else 1.0
    m = json.load(open(f"{root}/map.json"))
    t = json.load(open(f"{root}/tags.json"))
    ids = [b["id"] for b in m["bots"]]
    info = details(root, ids)
    g = nx.Graph()
    g.add_nodes_from(range(len(ids)))
    for i, b in enumerate(m["bots"]):
        for j, d in b["near"]:
            w = 1.0 / max(d, 0.5)
            g.add_edge(i, j, weight=g.get_edge_data(i, j, {"weight": 0})["weight"] + w)
    comms = nx.community.louvain_communities(g, weight="weight", resolution=res, seed=1)
    comms = sorted(comms, key=len, reverse=True)
    feats = t["features"]
    keys = [k for k in next(iter(feats.values())) if k not in ("n", "turns")]
    allf = np.array([[feats[i][k] for k in keys] for i in ids])
    mu, sd = allf.mean(0), allf.std(0) + 1e-9
    docs = {i: words(info[i]["description"]) for i in ids}
    df = Counter(w for ws in docs.values() for w in ws)
    out = []
    for c, members in enumerate(comms):
        mem = sorted(members)
        names = [ids[i] for i in mem]
        z = (allf[mem].mean(0) - mu) / sd
        top = sorted(zip(keys, z), key=lambda kv: -abs(kv[1]))[:5]
        tags = Counter(tg for n in names for tg in t["tags"].get(n, []))
        cdf = Counter(w for n in names for w in docs[n])
        # Words over-represented in the cluster's descriptions (at least 3 bots).
        lift = sorted(((cdf[w] / len(names)) / (df[w] / len(ids)), w, cdf[w])
                      for w in cdf if cdf[w] >= 3)[::-1][:10]
        cx = np.mean([m["bots"][i]["x"] for i in mem])
        cy = np.mean([m["bots"][i]["y"] for i in mem])
        sizes = [info[n]["codesize"] for n in names if info[n]["codesize"]]
        print(f"\n## cluster {c}: {len(names)} bots at ({cx:+.2f},{cy:+.2f}), "
              f"median codesize {int(np.median(sizes)) if sizes else '?'}")
        print("   features:", ", ".join(f"{k} {v:+.1f}σ" for k, v in top))
        print("   tags:", dict(tags.most_common(4)))
        print("   words:", ", ".join(f"{w}({n})" for _, w, n in lift))
        print("   bots:", ", ".join(names[:25]), "..." if len(names) > 25 else "")
        out.append({"members": names, "center": [cx, cy], "z": dict(zip(keys, z.round(2).tolist()))})
    json.dump(out, open(f"{root}/clusters.json", "w"))


if __name__ == "__main__":
    main()
