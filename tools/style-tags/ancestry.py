#!/usr/bin/env python3
"""Prototype: code ancestry of a rumble's bots from their jars.

Usage: ancestry.py DATA_DIR

Downloads each map bot's current jar (cached in DATA_DIR/jars), fingerprints every method of
15+ instructions by its opcode sequence plus the names of the members it calls or reads (this
survives recompiling and renaming the bot's package, not obfuscation), and links each bot to
its parent: the earlier released bot holding the largest share of its fingerprints (at least
MIN_SHARE and MIN_SHARED of them). Following parents gives a bot's archetype. Writes
DATA_DIR/ancestry.json.
"""

import concurrent.futures as cf
import hashlib
import io
import json
import os
import struct
import sys
import urllib.parse
import urllib.request
import zipfile
from collections import Counter, defaultdict

BASE = "https://rumble.planethofstede.be"
UA = {"User-Agent": "robocode-s-style-tags-prototype"}
MIN_OPS = 15
MIN_SHARE = 0.35
MIN_SHARED = 5
# Fingerprints in more than this share of bots are common idioms, not ancestry.
MAX_DF = 0.08


def get(path):
    req = urllib.request.Request(BASE + urllib.parse.quote(path), headers=UA)
    with urllib.request.urlopen(req, timeout=120) as r:
        return r.read()


# Operand bytes per opcode (tableswitch, lookupswitch and wide are handled apart).
OPERANDS = [0] * 256
for op in [0x10, 0x12, *range(0x15, 0x1A), *range(0x36, 0x3B), 0xA9, 0xBC]:
    OPERANDS[op] = 1
for op in [0x11, 0x13, 0x14, 0x84, *range(0x99, 0xA9), 0xC6, 0xC7, *range(0xB2, 0xB9),
           0xBB, 0xBD, 0xC0, 0xC1]:
    OPERANDS[op] = 2
OPERANDS[0xC5] = 3
for op in [0xB9, 0xBA, 0xC8, 0xC9]:
    OPERANDS[op] = 4
MEMBER_OPS = set(range(0xB2, 0xBA))  # get/put field, invoke*


def parse_class(data):
    """Fingerprints of a class file's methods: hashes of (opcodes, member names)."""
    pos = 8
    (count,) = struct.unpack_from(">H", data, pos)
    pos += 2
    cp = [None] * count
    i = 1
    while i < count:
        tag = data[pos]
        pos += 1
        if tag == 1:
            (n,) = struct.unpack_from(">H", data, pos)
            cp[i] = ("utf8", data[pos + 2:pos + 2 + n].decode("utf-8", "replace"))
            pos += 2 + n
        elif tag in (3, 4):
            pos += 4
        elif tag in (5, 6):
            pos += 8
            i += 1
        elif tag in (7, 8, 16, 19, 20):
            cp[i] = ("ref1", struct.unpack_from(">H", data, pos)[0])
            pos += 2
        elif tag in (9, 10, 11, 12, 17, 18):
            cp[i] = ("ref2",) + struct.unpack_from(">HH", data, pos)
            pos += 4
        elif tag == 15:
            pos += 3
        else:
            raise ValueError(f"constant tag {tag}")
        i += 1

    def utf(k):
        e = cp[k] if 0 < k < len(cp) else None
        return e[1] if e and e[0] == "utf8" else ""

    def member_name(k):
        # Field/Method/InterfaceMethod ref -> NameAndType -> name; InvokeDynamic -> NameAndType.
        e = cp[k] if 0 < k < len(cp) else None
        if not e or e[0] != "ref2":
            return ""
        nat = cp[e[2]] if 0 < e[2] < len(cp) else None
        return utf(nat[1]) if nat and nat[0] == "ref2" else ""

    pos += 6
    (n_if,) = struct.unpack_from(">H", data, pos)
    pos += 2 + 2 * n_if

    def skip_attrs(p):
        (n,) = struct.unpack_from(">H", data, p)
        p += 2
        for _ in range(n):
            (ln,) = struct.unpack_from(">I", data, p + 2)
            p += 6 + ln
        return p

    (n_fields,) = struct.unpack_from(">H", data, pos)
    pos += 2
    for _ in range(n_fields):
        pos = skip_attrs(pos + 6)
    (n_methods,) = struct.unpack_from(">H", data, pos)
    pos += 2
    prints = []
    for _ in range(n_methods):
        pos += 6
        (n_attrs,) = struct.unpack_from(">H", data, pos)
        pos += 2
        for _ in range(n_attrs):
            name_idx, ln = struct.unpack_from(">HI", data, pos)
            body = pos + 6
            if utf(name_idx) == "Code":
                (code_len,) = struct.unpack_from(">I", data, body + 4)
                code = data[body + 8:body + 8 + code_len]
                seq = []
                pc = 0
                while pc < len(code):
                    op = code[pc]
                    if op == 0xAA:  # tableswitch
                        p = pc + 1 + (-(pc + 1) % 4)
                        low, high = struct.unpack_from(">ii", code, p + 4)
                        nxt = p + 12 + 4 * (high - low + 1)
                    elif op == 0xAB:  # lookupswitch
                        p = pc + 1 + (-(pc + 1) % 4)
                        (npairs,) = struct.unpack_from(">i", code, p + 4)
                        nxt = p + 8 + 8 * npairs
                    elif op == 0xC4:  # wide
                        nxt = pc + (6 if code[pc + 1] == 0x84 else 4)
                    else:
                        nxt = pc + 1 + OPERANDS[op]
                    if op in MEMBER_OPS:
                        (k,) = struct.unpack_from(">H", code, pc + 1)
                        seq.append(f"{op}:{member_name(k)}")
                    else:
                        seq.append(str(op))
                    pc = nxt
                if len(seq) >= MIN_OPS:
                    prints.append(hashlib.blake2b(" ".join(seq).encode(), digest_size=8).hexdigest())
            pos = body + ln
    return prints


def fingerprints(jar):
    out = set()
    with zipfile.ZipFile(io.BytesIO(jar)) as z:
        for name in z.namelist():
            if name.endswith(".class"):
                try:
                    out.update(parse_class(z.read(name)))
                except Exception:  # noqa: BLE001 - a broken class adds nothing
                    pass
    return out


def main():
    root = sys.argv[1]
    m = json.load(open(f"{root}/map.json"))
    ids = [b["id"] for b in m["bots"]]
    os.makedirs(f"{root}/jars", exist_ok=True)

    def fetch(i):
        try:
            d = json.loads(get(f"/data/v1/bots/{i}.json"))
            v = d["versions"][0]
            path = f"{root}/jars/{v['sha256']}.jar"
            if not os.path.exists(path):
                data = get(f"/jars/{v['sha256']}.jar")
                with open(path + ".part", "wb") as f:
                    f.write(data)
                os.replace(path + ".part", path)
            return i, {"sha256": v["sha256"], "released": v.get("releasedAt") or v["addedAt"],
                       "author": d["author"]["name"], "codesize": v.get("codesize")}
        except Exception as e:  # noqa: BLE001
            print("fail", i, e, file=sys.stderr)
            return i, None

    meta_path = f"{root}/jars.json"
    if os.path.exists(meta_path):
        meta = json.load(open(meta_path))
    else:
        with cf.ThreadPoolExecutor(8) as ex:
            meta = {i: x for i, x in ex.map(fetch, ids) if x}
        json.dump(meta, open(meta_path, "w"))
    prints = {}
    for i, x in meta.items():
        prints[i] = fingerprints(open(f"{root}/jars/{x['sha256']}.jar", "rb").read())
    df = Counter(p for s in prints.values() for p in s)
    common = {p for p, c in df.items() if c > MAX_DF * len(prints)}
    prints = {i: s - common for i, s in prints.items()}
    print(f"{len(prints)} jars, {sum(map(len, prints.values()))} fingerprints, "
          f"{len(common)} common ones dropped", file=sys.stderr)

    holders = defaultdict(list)
    for i, s in prints.items():
        for p in s:
            holders[p].append(i)
    parent = {}
    for x, s in prints.items():
        if len(s) < MIN_SHARED:
            continue
        shared = Counter(y for p in s for y in holders[p] if y != x)
        best = None
        for y, n in shared.items():
            # Earlier release; on the same day (old bots imported at once) the smaller id.
            older = (meta[y]["released"], y) < (meta[x]["released"], x)
            share = n / len(s)
            if older and n >= MIN_SHARED and share >= MIN_SHARE and (best is None or share > best[1]):
                best = (y, share, n)
        if best:
            parent[x] = best

    def archetype(x):
        seen = []
        while x in parent and x not in seen:
            seen.append(x)
            x = parent[x][0]
        return x

    family = defaultdict(list)
    for x in parent:
        family[archetype(x)].append(x)
    print(f"{len(parent)} of {len(prints)} bots have a parent; {len(family)} families")
    for a, members in sorted(family.items(), key=lambda kv: -len(kv[1]))[:25]:
        print(f"\n{a} ({meta[a]['author']}, {meta[a]['released'][:10]}): {len(members)} descendants")
        for x in sorted(members, key=lambda x: -parent[x][1])[:12]:
            p, share, n = parent[x]
            print(f"   {x:40} <- {p:36} {share:4.0%} of {len(prints[x])}")
    json.dump({"parent": parent, "archetype": {x: archetype(x) for x in parent},
               "size": {i: len(s) for i, s in prints.items()}},
              open(f"{root}/ancestry.json", "w"))


if __name__ == "__main__":
    main()
