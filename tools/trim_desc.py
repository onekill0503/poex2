"""In-game text for currency-like items, from RePoE-fork PoE2 data.

Usage: python3 tools/trim_desc.py <base_items.min.json> <augments.min.json> <skill_gems.min.json> [out_dir]
Writes descriptions.json: name -> [text] or [text, directions]. Text lines are joined with "\\n";
runes, soul cores and idols get one "Target: effect" line per slot type. Stdlib only.
"""
import json
import os
import sys

from trim_mods import MARKUP

CLASSES = {
    "StackableCurrency", "Omen", "SoulCore", "MapFragment", "Breachstone", "PinnacleKeyStackable",
    "VaultKey", "AtlasCurrency", "ExpeditionLogbook", "Expedition2Logbooks",
    "UncutSkillGemStackable", "UncutSupportGemStackable", "UncutReservationGemStackable",
}


def clean(s):
    return MARKUP.sub(lambda m: m.group(2) if m.group(2) is not None else m.group(3), s or "").strip()


def augment_lines(aug):
    out = []
    for cat in (aug or {}).get("categories", {}).values():
        target = cat.get("target")
        target = ", ".join(target) if isinstance(target, list) else target
        for t in cat.get("stat_text", []):
            out.append(f"{clean(target)}: {clean(t)}")
    return out


def build(bases, augments, gems):
    out = {}
    for mid, b in bases.items():
        name = b.get("name")
        if b.get("release_state") != "released" or b.get("item_class") not in CLASSES or not name or name in out:
            continue
        props = b.get("properties") or {}
        lines = [clean(props.get("description"))] if props.get("description") else []
        lines += augment_lines(augments.get(mid))
        text, directions = "\n".join(l for l in lines if l), clean(props.get("directions"))
        if text or directions:
            out[name] = [text, directions] if directions else [text]
    for g in gems.values():
        name = (g.get("base_item") or {}).get("display_name")
        if g.get("is_lineage") and name and g.get("support_text") and name not in out:
            out[name] = [clean(g["support_text"])]
    return dict(sorted(out.items()))


def main():
    if len(sys.argv) < 4:
        sys.exit(__doc__)
    here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    out_dir = sys.argv[4] if len(sys.argv) > 4 else os.path.join(here, "data")
    data = []
    for p in sys.argv[1:4]:
        with open(p, encoding="utf-8") as f:
            data.append(json.load(f))
    out = build(*data)
    with open(os.path.join(out_dir, "descriptions.json"), "w", encoding="utf-8") as f:
        json.dump(out, f, separators=(",", ":"), ensure_ascii=False)
        f.write("\n")
    print(f"{len(out)} items -> {out_dir}")


if __name__ == "__main__":
    main()
