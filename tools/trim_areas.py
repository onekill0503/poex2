"""Areas and the campaign's permanent rewards, for the zone pill and the leveling guide.

Usage: python3 tools/trim_areas.py <world_areas.min.json> [out_dir]
Writes areas.json (area id -> name, act, area level, town / waypoint / map flags) from RePoE-fork
PoE2 data, and leveling.json (per act: zones in area-level order and permanent rewards) from the
PoE2 wiki (www.poe2wiki.net): Quest item "Permanent character bonuses" and the Book of
Specialisation items. A reward whose area the wiki doesn't name gets "area": null. Stdlib only.
"""
import html
import json
import os
import re
import sys
import urllib.parse
import urllib.request

WIKI = "https://www.poe2wiki.net/w/api.php"
UA = {"User-Agent": "poex2-data/1.0"}
LINK = re.compile(r"\[\[([^\]|]+)(?:\|([^\]]*))?\]\]")
TEMPLATE = re.compile(r"\{\{(?:il|Ql|ql|c\|mod)\|(?:page=)?([^}|]+)(?:\|[^}]*)?\}\}")


def wiki(**params):
    q = urllib.parse.urlencode({**params, "format": "json"})
    with urllib.request.urlopen(urllib.request.Request(f"{WIKI}?{q}", headers=UA), timeout=30) as r:
        return json.load(r)


def plain(s):
    s = TEMPLATE.sub(lambda m: m.group(1), s)
    s = LINK.sub(lambda m: m.group(2) or m.group(1), s)
    s = re.sub(r";?\s*<br\s*/?>", "; ", s)
    s = re.sub(r"<[^>]+>", "", html.unescape(s))
    return re.sub(r"\s+", " ", s).strip(" ;")


def areas(world):
    out = {}
    for k, v in world.items():
        name = v.get("name", "")
        if not name or name == "NULL" or "[DNT" in name or k.endswith("_WorldMap"):
            continue
        a = {"name": name, "act": v["act"], "level": v["area_level"]}
        for flag, on in (("town", v["is_town"]), ("waypoint", v["has_waypoint"]), ("map", "map" in v["tags"]), ("hideout", k.startswith("Hideout") or k == "PersonalHideout")):
            if on:
                a[flag] = True
        out[k] = a
    return out


def zones(area, world):
    """Campaign zones per act in area-level order; a town goes right after the earliest zone of
    its act it connects with (its own level is the act's highest)."""
    links = {}
    for k, v in world.items():
        for c in v.get("connections", []):
            links.setdefault(k, set()).add(c)
            links.setdefault(c, set()).add(k)

    def order(k):
        a = area[k]
        if a.get("town"):
            near = [area[c]["level"] for c in links.get(k, ()) if c in area and area[c]["act"] == a["act"] and not area[c].get("town")]
            return (min(near, default=a["level"]) + 0.5, k)
        return (a["level"], k)

    acts = {}
    seen = set()
    for k in sorted(area, key=order):
        a = area[k]
        if not re.match(r"^G\d+_", k) or (a["act"], a["name"]) in seen:
            continue
        seen.add((a["act"], a["name"]))
        acts.setdefault(a["act"], []).append(k)
    return acts


def location(page, names, cache={}):
    """Area of the reward's act a wiki page puts its subject in: its location field, else the
    first such area it links."""
    if page in names:
        return page
    if page not in cache:
        try:
            t = wiki(action="parse", page=page, prop="wikitext", redirects=1)["parse"]["wikitext"]["*"]
        except Exception:
            t = ""
        m = re.search(r"\|\s*location\w*\s*=\s*([^\n|]+)", t)
        found = [plain(m.group(1))] if m else []
        # An NPC page names everywhere the NPC appears, not where the reward is.
        if not re.search(r"\{\{\s*NPC\b", t):
            found += [l.group(1) for l in LINK.finditer(t[:3000])]
        cache[page] = found
    return next((f for f in cache[page] if f in names), None)


def kind(bonus):
    kinds = {kind1(b) for b in bonus}
    return kinds.pop() if len(kinds) == 1 else "choice"


def kind1(b):
    b = b.lower()
    for k, words in (("passive", ("passive skill",)), ("spirit", ("spirit",)), ("resistance", ("resistance",)), ("life", ("life",)), ("mana", ("mana",)), ("attribute", ("strength", "dexterity", "intelligence"))):
        if any(w in b for w in words):
            return k
    return "other"


def permanent(names):
    t = wiki(action="parse", page="Quest_item", prop="wikitext", section=6)["parse"]["wikitext"]["*"]
    rows, act = [], None
    for row in t.split("\n|-")[1:]:
        cells = [c.strip() for c in re.split(r"\n\||\|\|", "\n" + row.strip().lstrip("|"))]
        cells = [c for c in cells if c and not c.startswith("}")]
        if cells and cells[0].startswith("rowspan"):
            act = plain(cells[0].split("|", 1)[1])
            cells = cells[1:]
        if len(cells) < 2 or not (act or "").startswith("Act"):
            continue
        source, bonus = cells[0], cells[1].split("|}")[0]
        links = [m.group(1) for m in LINK.finditer(source)]
        act_names = names[int(act.split()[1])]
        area = next((a for a in (location(l, act_names) for l in links) if a), None)
        options = [plain(o) for o in re.findall(r"^\*\s*(.+)$", bonus, re.M)]
        rows.append({
            "act": int(act.split()[1]),
            "area": area,
            "source": plain(source),
            "bonus": options or [plain(bonus)],
            "choice": bool(options),
        })
    return rows


def books(names):
    q = wiki(
        action="cargoquery", tables="items", limit=100,
        fields="items.name,items.description,items.drop_text,items.metadata_id",
        where='items.class_id="QuestItem" AND (items.name="Book of Specialisation" OR items.description LIKE "%Weapon Set Passive%" OR items.help_text LIKE "%Weapon Set Passive%") AND items.is_in_game=true AND items.name!="Olroth\'s Boon"',
    )
    rows, seen = [], set()
    for r in q["cargoquery"]:
        t = r["title"]
        m = re.search(r"/Act(\d+)/", t["metadata id"])
        if not m or t["metadata id"] in seen:
            continue
        seen.add(t["metadata id"])
        drop = html.unescape(t.get("drop text") or "")
        links = [l.group(1) for l in LINK.finditer(drop)]
        area = next((a for a in (location(l, names[int(m.group(1))]) for l in links) if a), None)
        if t["name"] == "Sacrificial Heart":
            area, bonus = "Aggorat", "+2 Weapon Set Passive Skill Points (sacrifice the heart at the altar in Aggorat)"
        else:
            bonus = plain(t["description"]).replace("Grants two", "+2")
        rows.append({"act": int(m.group(1)), "area": area, "source": f"{html.unescape(t['name'])} - {plain(drop)}", "bonus": [bonus], "choice": False})
    return rows


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    out = sys.argv[2] if len(sys.argv) > 2 else os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "data")
    with open(sys.argv[1], encoding="utf-8") as f:
        world = json.load(f)
    area = areas(world)
    acts = zones(area, world)
    by_name = {}
    for k in sorted(area, key=lambda k: (not re.match(r"^G\d+_", k), k)):
        by_name.setdefault(area[k]["name"], k)
    names = {}
    for k, a in area.items():
        if re.match(r"^G\d+_", k):
            names.setdefault(a["act"], set()).add(a["name"])
    rewards = permanent(names) + books(names)
    guide = []
    for act in sorted(acts):
        rs = [{**r, "area": by_name.get(r["area"]), "kind": kind(r["bonus"])} for r in rewards if r["act"] == act]
        for r in rs:
            del r["act"]
        guide.append({"act": act, "zones": acts[act], "rewards": rs})
    missing = [r["source"] for g in guide for r in g["rewards"] if not r["area"]]
    for name, data in (("areas.json", area), ("leveling.json", guide)):
        with open(os.path.join(out, name), "w", encoding="utf-8") as f:
            json.dump(data, f, ensure_ascii=False, separators=(",", ":"))
    print(f"{len(area)} areas, {sum(len(g['rewards']) for g in guide)} rewards; no area for: {missing}")


if __name__ == "__main__":
    main()
