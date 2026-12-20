"""Essences (and Verisium alloys) from poe2db's Essence page: name, tier, what it does, and its
effect per base class.

Usage: python3 tools/trim_essences.py <poe2db Essence page .html> <data/mods.json> <data/bases.json> [out_dir]
  (the page: https://poe2db.tw/us/Essence)
Writes essences.json. Stdlib only.
"""
import html
import json
import os
import re
import sys

ONE_MELEE = ["Claw", "Dagger", "One Hand Sword", "One Hand Axe", "One Hand Mace", "Spear", "Flail"]
TWO_MELEE = ["Two Hand Sword", "Two Hand Axe", "Two Hand Mace", "Warstaff", "Talisman"]
RANGED = ["Bow", "Crossbow", "TrapTool"]
CASTER = ["Wand", "Staff"]
SHIELDS = ["Buckler", "Targe", "CrestShield", "TowerShield"]
ARMOUR = ["Body Armour", "Helmet", "Gloves", "Boots", "Focus", *SHIELDS]
JEWELLERY = ["Amulet", "Ring"]
WEAPONS = ONE_MELEE + TWO_MELEE + RANGED + CASTER + ["Sceptre"]
# poe2db target words -> base classes.
TARGETS = {
    "One Handed Melee Weapon": ONE_MELEE,
    "Two Handed Melee Weapon": TWO_MELEE,
    "Melee Weapon": ONE_MELEE + TWO_MELEE,
    "Ranged Weapon": RANGED,
    "Martial Weapon": ONE_MELEE + TWO_MELEE + RANGED,
    "Caster Weapon": CASTER,
    "Weapons": WEAPONS,
    "Armour": ARMOUR,
    "Shield": SHIELDS,
    "Jewellery": JEWELLERY,
    "Equipment": WEAPONS + ARMOUR + JEWELLERY + ["Belt", "Quiver"],
    "Mace": ["One Hand Mace", "Two Hand Mace"],
    "Quarterstaff": ["Warstaff"],
    "Trap": ["TrapTool"],
}
TIERS = ("Lesser", "Greater", "Perfect")
NUMS = re.compile(r"\(-?\d+(?:\.\d+)?\u2013-?\d+(?:\.\d+)?\)|-?\d+(?:\.\d+)?")


def text(h):
    h = h.replace('<span class="ndash">—</span>', "\u2013")
    h = re.sub(r"<br\s*/?>", "\n", h)
    return re.sub(r"\n\s*\n", "\n", html.unescape(re.sub(r"<[^>]+>", "", h))).strip()


def classes(target, known):
    out = []
    for word in re.split(r",\s*|\s+or\s+", target.strip()):
        for c in TARGETS.get(word, [word]):
            if c not in known:
                sys.exit(f"essence target {target!r}: unknown class {c!r}")
            if c not in out:
                out.append(c)
    return out


def template(s):
    return NUMS.sub("#", s).replace("+#", "#").lower()


def rollable(mods, bases):
    """Regular mod template -> classes that can roll it, to drop classes an essence can't use."""
    tags_of = {}
    for b in bases.values():
        tags_of.setdefault(b["class"], b["tags"])
    out = {}
    for m in mods:
        if m["domain"] != "item":
            continue
        key = template(m["text"].replace("#", "1"))
        for cls, tags in tags_of.items():
            w = next((w for t, w in m["weights"] if t in tags), 0)
            if w > 0:
                out.setdefault(key, set()).add(cls)
    return out


def tier(name, action):
    if "Alloy" in name:
        return "Alloy"
    first = name.split()[0]
    if first in TIERS:
        return first
    return "Special" if action.startswith("Removes") else "Essence"


def parse(page, known, can):
    s = page[page.find('id="Essence" class="tab-pane'):]
    out = []
    for col in s.split('<div class="col">')[1:]:
        m = re.search(r'alt="[^"]+" height="16" />([^<]+)</a>', col)
        if not m:
            continue
        name = html.unescape(m.group(1)).strip()
        if any(e["name"] == name for e in out):
            continue
        lines = [text(x) for x in re.findall(r'<div class="explicitMod">(.*?)</div>', col, re.S)]
        if len(lines) < 2:
            continue
        action = " ".join(lines[0].split())
        t = tier(name, action)
        fx = []
        for line in lines[1:]:
            target, _, effect = line.partition(": ")
            if not effect:
                continue
            cls = classes(target, known)
            # Regular essences add a regular mod: keep the classes that can roll it.
            if t in ("Lesser", "Essence", "Greater") and template(effect) in can:
                cls = [c for c in cls if c in can[template(effect)]] or cls
            fx.append({"classes": cls, "text": effect.split("\n")})
        if fx:
            out.append({"name": name, "tier": t, "action": action, "fx": fx})
    return out


def main():
    if len(sys.argv) < 4:
        sys.exit(__doc__)
    here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    out_dir = sys.argv[4] if len(sys.argv) > 4 else os.path.join(here, "data")
    with open(sys.argv[1], encoding="utf-8") as f:
        page = f.read()
    with open(sys.argv[2], encoding="utf-8") as f:
        mods = json.load(f)
    with open(sys.argv[3], encoding="utf-8") as f:
        bases = json.load(f)
    known = {b["class"] for b in bases.values()}
    out = parse(page, known, rollable(mods, bases))
    with open(os.path.join(out_dir, "essences.json"), "w", encoding="utf-8") as f:
        json.dump(out, f, separators=(",", ":"), ensure_ascii=False)
        f.write("\n")
    print(f"{len(out)} essences -> {out_dir}")


if __name__ == "__main__":
    main()
