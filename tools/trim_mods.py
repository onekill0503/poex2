"""Trim RePoE-fork PoE2 data to what the desecrated reveal helper and the craft page need.

Usage: python3 tools/trim_mods.py <mods.min.json> <base_items.min.json> <augments.min.json> [out_dir]
Writes mods.json, bases.json and augments.json (default out_dir: data/ next to this tool's parent).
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


def domain(mid, m):
    """Craft-page domain: item, desecrated, essence (essence-only), corrupted or bloodmark."""
    d, g = m.get("domain"), m.get("generation_type")
    if d == "item" and g == "corrupted":
        return "corrupted"
    if g not in ("prefix", "suffix"):
        return None
    if d == "conquerors":
        return "bloodmark"
    if d == "item" and mid.startswith("Essence") and not any(w["weight"] for w in m.get("spawn_weights", [])):
        return "essence"
    return d if d in ("desecrated", "item") else None


def trim_mods(mods):
    out = []
    for mid, m in mods.items():
        dom = domain(mid, m)
        if not dom:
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
            "domain": dom,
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
        if m.get("name"):
            rec["name"] = m["name"]
        out.append(rec)
    out.sort(key=lambda r: r["id"])
    return out


def props(p):
    """Display properties: defences as [min, max], weapon damage, APS and crit."""
    out = {}
    for k in ("armour", "evasion", "energy_shield"):
        v = p.get(k)
        if v and v.get("max"):
            out[k] = [v["min"], v["max"]]
    if p.get("physical_damage_max"):
        out["physical"] = [p["physical_damage_min"], p["physical_damage_max"]]
    if p.get("attack_time"):
        out["aps"] = round(1000 / p["attack_time"], 2)
    if p.get("critical_strike_chance"):
        out["crit"] = p["critical_strike_chance"] / 100
    if p.get("block"):
        out["block"] = p["block"]
    return out


def trim_bases(bases, mods):
    out = {}
    for b in bases.values():
        if b.get("domain") != "item" or b.get("release_state") != "released" or not b.get("name"):
            continue
        if b.get("item_class") in ("HiddenItem", "FishingRod"):
            continue
        rec = {"class": b.get("item_class", ""), "tags": b.get("tags", []), "level": b.get("drop_level", 1)}
        req = {k[:3]: v for k, v in (b.get("requirements") or {}).items() if v and k != "level"}
        if req:
            rec["req"] = req
        p = props(b.get("properties") or {})
        if p:
            rec["props"] = p
        imp = [plain(mods[i]["text"])
               for i in b.get("implicits", []) if mods.get(i, {}).get("text")]
        if imp:
            rec["implicits"] = imp
        out.setdefault(b["name"], rec)
    return dict(sorted(out.items()))


def plain(t):
    return MARKUP.sub(lambda m: m.group(2) if m.group(2) is not None else m.group(3), t)


WEAPONS = ["Claw", "Dagger", "One Hand Sword", "One Hand Axe", "One Hand Mace", "Spear", "Flail", "Talisman", "Bow", "Crossbow",
           "Warstaff", "Two Hand Sword", "Two Hand Axe", "Two Hand Mace", "TrapTool"]
CASTER = ["Wand", "Staff"]
SHIELDS = ["Buckler", "Targe", "CrestShield", "TowerShield"]
ARMOUR = ["Body Armour", "Helmet", "Gloves", "Boots", "Focus", *SHIELDS]
JEWELLERY = ["Amulet", "Ring", "Belt", "Quiver"]
# Augment category -> base classes it applies to.
CATEGORIES = {
    "All": WEAPONS + CASTER + ["Sceptre"] + ARMOUR + JEWELLERY,
    "Martial Weapon": WEAPONS,
    "Caster Weapon": CASTER,
    "Wand or Staff": CASTER,
    "Martial Or Caster Weapon": WEAPONS + CASTER,
    "Martial Weapon Wand or Staff": WEAPONS + CASTER,
    "Armour": ARMOUR,
    "Shield": SHIELDS,
    "Non-parrying Shields": ["CrestShield", "TowerShield"],
    "Buckler or Targe": ["Buckler", "Targe"],
    "Quarterstaff": ["Warstaff"],
    "One Hand Mace or Quarterstaff": ["One Hand Mace", "Warstaff"],
    "Crossbow Bow or Spear": ["Crossbow", "Bow", "Spear"],
    "Maces or Talisman": ["One Hand Mace", "Two Hand Mace", "Talisman"],
    "Quarterstaff or Spear": ["Warstaff", "Spear"],
    "Sword": ["One Hand Sword", "Two Hand Sword"],
    "Trap": ["TrapTool"],
}
KINDS = {"Rune": "Rune", "SoulCore": "Soul Core", "Idol": "Idol", "AbyssalEye": "Abyssal Eye", "CongealedMist": "Congealed Mist"}


def trim_augments(augments, bases, classes):
    out = []
    for key, a in augments.items():
        b = bases.get(key, {})
        if b.get("release_state") != "released" or not b.get("name"):
            continue
        fx = []
        for cat, d in a.get("categories", {}).items():
            cls = CATEGORIES.get(cat, [cat])
            unknown = [c for c in cls if c not in classes]
            if unknown:
                sys.exit(f"augment category {cat!r}: unknown classes {unknown}")
            e = {"classes": cls, "text": [plain(t) for t in d.get("stat_text", [])]}
            if d.get("bonded_stat_text"):
                e["bonded"] = [plain(t) for t in d["bonded_stat_text"]]
            fx.append(e)
        if fx:
            rec = {"name": b["name"], "kind": KINDS.get(a.get("type_id"), plain(a.get("type_name", ""))), "fx": fx}
            if a.get("required_level"):
                rec["level"] = a["required_level"]
            out.append(rec)
    out.sort(key=lambda r: (r["kind"], r.get("level", 0), r["name"]))
    return out


def main():
    if len(sys.argv) < 4:
        sys.exit(__doc__)
    here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    out_dir = sys.argv[4] if len(sys.argv) > 4 else os.path.join(here, "data")
    with open(sys.argv[1], encoding="utf-8") as f:
        raw = json.load(f)
    mods = trim_mods(raw)
    with open(sys.argv[2], encoding="utf-8") as f:
        raw_bases = json.load(f)
    bases = trim_bases(raw_bases, raw)
    with open(sys.argv[3], encoding="utf-8") as f:
        augments = trim_augments(json.load(f), raw_bases, {b["class"] for b in bases.values()})
    os.makedirs(out_dir, exist_ok=True)
    for name, data in (("mods.json", mods), ("bases.json", bases), ("augments.json", augments)):
        with open(os.path.join(out_dir, name), "w", encoding="utf-8") as f:
            json.dump(data, f, separators=(",", ":"), ensure_ascii=False)
            f.write("\n")
    print(f"{len(mods)} mods, {len(bases)} bases, {len(augments)} augments -> {out_dir}")


if __name__ == "__main__":
    main()
