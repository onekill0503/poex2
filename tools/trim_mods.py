"""Trim RePoE-fork PoE2 data to what the desecrated reveal helper needs.

Usage: python3 tools/trim_mods.py <mods.min.json> <base_items.min.json> [out_dir]
Writes mods.json and bases.json (default out_dir: data/ next to this tool's parent).
Stdlib only.
"""
import json
import os
import re
import sys

LORDS = {"kurgal_mod": "Kurgal", "amanamu_mod": "Amanamu", "ulaman_mod": "Ulaman"}
# Desecrated pools that belong to specific uniques or league mechanics, not the reveal.
OTHER_POOLS = ("heart_unique_jewel_", "kulemak_", "watcher_abyss_", "historic_abyss_", "breach_desecration")
DROP_TAGS = {"unveiled_mod", *LORDS}

MARKUP = re.compile(r"\[([^\]|]*)\|([^\]]*)\]|\[([^\]]*)\]")
NUMBER = re.compile(r"\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)|(-?\d+(?:\.\d+)?)")


def num(s):
    f = float(s)
    return int(f) if f.is_integer() else f


def template(text):
    """'(9-15)% to [Dex|Dexterity]' -> ('#% to Dexterity', [[9, 15]])."""
    text = MARKUP.sub(lambda m: m.group(2) if m.group(2) is not None else m.group(3), text)
    ranges = []

    def sub(m):
        if m.group(3) is not None:
            v = num(m.group(3))
            ranges.append([abs(v), abs(v)])
        else:
            ranges.append([num(m.group(1)), num(m.group(2))])
        return "#"

    return NUMBER.sub(sub, text), ranges


def trim_mods(mods):
    out = []
    for mid, m in mods.items():
        if m.get("domain") not in ("desecrated", "item") or m.get("generation_type") not in ("prefix", "suffix"):
            continue
        if not m.get("text") or not m.get("groups"):
            continue
        tags = m.get("implicit_tags", [])
        if any(t.startswith(OTHER_POOLS) for t in tags):
            continue
        text, ranges = template(m["text"])
        lord = next((LORDS[t] for t in tags if t in LORDS), None)
        rec = {
            "id": mid,
            "domain": m["domain"],
            "affix": m["generation_type"],
            "level": m.get("required_level", 1),
            "group": m["groups"][0],
            "tags": [t for t in tags if t not in DROP_TAGS],
            "text": text,
            "ranges": ranges,
            "weights": [[w["tag"], w["weight"]] for w in m.get("spawn_weights", [])],
        }
        if lord:
            rec["lord"] = lord
        out.append(rec)
    out.sort(key=lambda r: r["id"])
    return out


def trim_bases(bases):
    out = {}
    for b in bases.values():
        if b.get("domain") != "item" or b.get("release_state") != "released" or not b.get("name"):
            continue
        out.setdefault(b["name"], {"class": b.get("item_class", ""), "tags": b.get("tags", [])})
    return dict(sorted(out.items()))


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    out_dir = sys.argv[3] if len(sys.argv) > 3 else os.path.join(here, "data")
    with open(sys.argv[1], encoding="utf-8") as f:
        mods = trim_mods(json.load(f))
    with open(sys.argv[2], encoding="utf-8") as f:
        bases = trim_bases(json.load(f))
    os.makedirs(out_dir, exist_ok=True)
    for name, data in (("mods.json", mods), ("bases.json", bases)):
        with open(os.path.join(out_dir, name), "w", encoding="utf-8") as f:
            json.dump(data, f, separators=(",", ":"), ensure_ascii=False)
            f.write("\n")
    print(f"{len(mods)} mods, {len(bases)} bases -> {out_dir}")


if __name__ == "__main__":
    main()
