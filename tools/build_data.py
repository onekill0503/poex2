"""Regenerate parser/data/items.ndjson and stats.ndjson from public sources.

Usage: python3 -I tools/build_data.py [--out DIR] [--previous DIR] [--cache DIR] [--refresh] [--expect FILE] [--ninja-league NAME]

Sources: GGG trade API (/api/trade2/data/items, stats, static) for current names, trade stat ids,
pseudo stats and currency icons; RePoE-fork PoE2 export (base_items, item_classes and
stat_translations) for item classes, sizes and the in-game wording of stats; entries the
current export ships without English text fall back to a pinned older export (REPOE_TEXT).
Unique icon URLs come from poe.ninja (first league with data, then older leagues for gaps) and
--previous (default: parser/data), which is also compared against. --expect checks names from an item filter news post (raw page text).
Stdlib only.
"""
import argparse
import collections
import json
import os
import re
import sys
import tempfile
import time
import urllib.parse
import urllib.request

TRADE = "https://www.pathofexile.com/api/trade2/data/"
REPOE = "https://repoe-fork.github.io/poe2/"
# Last export (0.5.5.10) whose stat_translations carry English text; 1.0.0.2.4 ships them empty.
REPOE_TEXT = "https://raw.githubusercontent.com/repoe-fork/poe2/4eb0262760c83dde068921479bfa689bb9d576cd/data/stat_translations/"
UA = "poex2-data/1.0"
MAX_AGE = 12 * 3600
NINJA = "https://poe.ninja/poe2/api/economy/"
NINJA_TYPES = ["UniqueWeapons", "UniqueArmours", "UniqueAccessories", "UniqueFlasks",
               "UniqueCharms", "UniqueJewels", "UniqueSanctumRelics", "UniqueTablets"]
# poe.ninja only lists current leagues; these older ones still serve their unique prices.
NINJA_OLD_LEAGUES = ["Runes of Aldur", "Forbidden Rites", "Fate of the Vaal"]
ICON_HOST = "https://web.poecdn.com"

TRANSLATIONS = [
    "stat_descriptions", "map_stat_descriptions", "endgame_map_stat_descriptions",
    "tablet_stat_descriptions", "sanctum_relic_stat_descriptions", "atlas_stat_descriptions",
    "expedition_relic_stat_descriptions", "utility_flask_buff_stat_descriptions",
    "passive_skill_stat_descriptions", "advanced_mod_stat_descriptions",
]
SOURCES = {
    "trade_items.json": TRADE + "items",
    "trade_stats.json": TRADE + "stats",
    "trade_static.json": TRADE + "static",
    "base_items.json": REPOE + "base_items.min.json",
    "item_classes.json": REPOE + "item_classes.min.json",
    **{f"{t}.json": f"{REPOE}stat_translations/{t}.min.json" for t in TRANSLATIONS},
}
# Shown on the base item itself, never searchable on trade.
BUILTIN_SKILLS = ["Parry", "Raise Shield", "Spear Throw"]
GEM_CLASSES = {"Active Skill Gem", "Support Skill Gem", "Meta Skill Gem"}
# Handlers that turn the value into a name, so "#" in the text is not a number.
LOOKUP = {
    "passive_hash", "mages_legacy_index", "passive_keystone_index", "display_indexable_support",
    "specific_skill", "affliction_reward_type", "mod_value_to_item_class", "tree_expansion_jewel_passive",
    "ultimatum_wager_type_hash", "canonical_stat",
}
DECIMAL = re.compile(r"per_minute_to_per_second(?!_0dp)|divide_by_(?!.*_0dp)|milliseconds_to_seconds(?!_0dp)|deciseconds_to_seconds")
MARKUP = re.compile(r"\[([^\]|]*)\|([^\]]*)\]|\[([^\]]*)\]")
PLACEHOLDER = re.compile(r"\{(\d*)(?::[^}]*)?\}")
SUFFIX = re.compile(r" \([A-Z][A-Za-z ]*\)$")
KEY_ORDER = ["explicit", "implicit", "fractured", "crafted", "enchant", "rune", "desecrated", "sanctum", "skill", "pseudo"]


def fetch(cache, refresh):
    os.makedirs(cache, exist_ok=True)
    for name, url in SOURCES.items():
        path = os.path.join(cache, name)
        if not refresh and os.path.exists(path) and time.time() - os.path.getmtime(path) < MAX_AGE:
            continue
        req = urllib.request.Request(url, headers={"User-Agent": UA})
        with urllib.request.urlopen(req, timeout=60) as r:
            body = r.read()
        json.loads(body)
        with open(path + ".tmp", "wb") as f:
            f.write(body)
        os.replace(path + ".tmp", path)
        print(f"fetched {url} ({len(body)} bytes)", file=sys.stderr)
        if url.startswith(TRADE):
            time.sleep(2)


def cached_json(cache, name, url, refresh, max_age=MAX_AGE):
    path = os.path.join(cache, name)
    if not refresh and os.path.exists(path) and time.time() - os.path.getmtime(path) < max_age:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    time.sleep(2)
    req = urllib.request.Request(url, headers={"User-Agent": UA})
    with urllib.request.urlopen(req, timeout=60) as r:
        body = r.read()
    data = json.loads(body)
    with open(path + ".tmp", "wb") as f:
        f.write(body)
    os.replace(path + ".tmp", path)
    print(f"fetched {url} ({len(body)} bytes)", file=sys.stderr)
    return data


def ninja_icon(icon):
    if not icon:
        return None
    if icon.startswith("/"):
        icon = ICON_HOST + icon
    icon = re.sub(r"^(https://web\.poecdn\.com)/+", r"\1/", icon)
    return icon if icon.startswith(ICON_HOST + "/") else None


def fetch_ninja(cache, refresh, league=None):
    """[(league, {(name, base): icon})] for the first league with unique data, then older ones."""
    try:
        listed = cached_json(cache, "ninja_leagues.json", NINJA + "leagues", refresh)
        current = [l["name"] for l in listed if not re.match(r"(HC |Hardcore|Standard)", l["name"])]
    except OSError as e:
        print(f"poe.ninja leagues: {e}", file=sys.stderr)
        current = []
    candidates = list(dict.fromkeys(([league] if league else []) + current + NINJA_OLD_LEAGUES))
    out = []
    for name in candidates:
        icons = {}
        for t in NINJA_TYPES:
            q = urllib.parse.urlencode({"league": name, "type": t})
            fname = "ninja_" + re.sub(r"\W+", "_", name) + f"_{t}.json"
            try:
                data = cached_json(cache, fname, NINJA + "stash/current/item/overview?" + q, refresh)
            except OSError as e:
                print(f"poe.ninja {name}/{t}: {e}", file=sys.stderr)
                continue
            for line in data.get("lines", []):
                icon = ninja_icon(line.get("icon"))
                if icon and line.get("name"):
                    icons.setdefault((line["name"], line.get("baseType")), icon)
        print(f"poe.ninja {name}: {len(icons)} unique icons", file=sys.stderr)
        if icons:
            out.append((name, icons))
    return out


def restore_translations(src, cache, refresh):
    """Entries with no English text take it (and trade_stats) from REPOE_TEXT; stats gone since stay out."""
    for t in TRANSLATIONS:
        cur = src[f"{t}.json"]
        empty = [e for e in cur if not e.get("English")]
        if not empty:
            continue
        old = cached_json(cache, f"text_{t}.json", f"{REPOE_TEXT}{t}.json", refresh, float("inf"))
        by_ids = {tuple(e["ids"]): e for e in old if e.get("English")}
        restored = 0
        for e in empty:
            o = by_ids.get(tuple(e["ids"]))
            if o:
                e["English"], e["trade_stats"] = o["English"], o.get("trade_stats") or []
                restored += 1
        print(f"{t}: {len(empty)}/{len(cur)} entries without English, {restored} restored", file=sys.stderr)


def load(cache, name):
    with open(os.path.join(cache, name), encoding="utf-8") as f:
        return json.load(f)


def clean(s):
    return MARKUP.sub(lambda m: m.group(2) if m.group(2) is not None else m.group(3), s)


def lines(s):
    """Copied item text has its lines right-trimmed."""
    return re.sub(r" +\n", "\n", s).strip()


def trade_norm(text):
    """Trade text as a matcher: "+#% to X (Local)" -> "#% to X"."""
    return lines(SUFFIX.sub("", text).replace("+#", "#"))


# ---------------------------------------------------------------- items


def last_word_classes(bases):
    by_word = collections.defaultdict(set)
    for b in bases.values():
        by_word[b["name"].rsplit(" ", 1)[-1]].add(b["item_class"])
    return {w: next(iter(c)) for w, c in by_word.items() if len(c) == 1}


def build_items(src, prev, ninja=()):
    classes = src["item_classes.json"]
    category = lambda cls: classes.get(cls, {}).get("category_id") or cls
    repoe = {}
    for key in sorted(src["base_items.json"]):
        b = src["base_items.json"][key]
        if b["release_state"] != "unreleased":
            repoe.setdefault(b["name"], b)
    trade_types, uniques = {}, set()
    for group in src["trade_items.json"]["result"]:
        for e in group["entries"]:
            if e.get("flags", {}).get("unique"):
                uniques.add((e["name"], e["type"]))
            else:
                trade_types.setdefault(e["type"], group["id"])
    static = {}
    for group in src["trade_static.json"]["result"]:
        for e in group["entries"]:
            static.setdefault(e["text"], e)
    prev_icon = {(p["namespace"], p.get("name"), (p.get("unique") or {}).get("base")): p["icon"]
                 for p in prev if p.get("icon", "").startswith("https://")}
    prev_icon_by_name = {(ns, n): i for (ns, n, _), i in prev_icon.items()}
    words = last_word_classes(repoe)
    # Current poe.ninja league wins, then the previous data, then older leagues for the rest.
    ninja_icon_for = [{}, {}]
    for n, (_, icons) in enumerate(ninja):
        for (name, base), icon in icons.items():
            ninja_icon_for[n > 0].setdefault((name, base), icon)
            ninja_icon_for[n > 0].setdefault((name, None), icon)

    out = []

    def add(ns, name, cls=None, base=None):
        rec = {"name": name, "namespace": ns}
        icon = prev_icon.get((ns, name, base)) or prev_icon_by_name.get((ns, name))
        if ns == "UNIQUE":
            icon = (ninja_icon_for[0].get((name, base)) or icon
                    or ninja_icon_for[1].get((name, base)) or ninja_icon_for[1].get((name, None)))
        st = static.get(name) if ns == "ITEM" else None
        if st and st.get("image"):
            icon = "https://web.poecdn.com" + st["image"]
        if icon:
            rec["icon"] = icon
        if cls:
            rec["craftable"] = {"category": category(cls)}
        if base:
            rec["unique"] = {"base": base}
        if st:
            rec["tradeTag"] = st["id"]
        b = repoe.get(base or name)
        if b:
            rec["w"], rec["h"] = b["inventory_width"], b["inventory_height"]
        out.append(rec)

    names = {n for n, g in trade_types.items() if g != "gem"} | set(static)
    gear_classes = {repoe[n]["item_class"] for n in names if n in repoe}
    # Gear bases the trade site no longer (or not yet) lists, plus flasks and runes it lags on.
    names |= {n for n, b in repoe.items() if b["item_class"] in gear_classes
              and (b["domain"] in ("item", "flask") or b["item_class"] == "SoulCore")}
    hidden = lambda n: not n or n.startswith("[") or "{" in n
    for name in sorted(n for n in names if not hidden(n)):
        b = repoe.get(name)
        if b and b["item_class"] in GEM_CLASSES:
            continue
        cls = b["item_class"] if b else "Currency" if name in static else words.get(name.rsplit(" ", 1)[-1], trade_types.get(name))
        add("ITEM", name, cls)
    gems = {n for n, g in trade_types.items() if g == "gem"} | {n for n, b in repoe.items() if b["item_class"] in GEM_CLASSES}
    for name in sorted(n for n in gems if not hidden(n)):
        b = repoe.get(name) or repoe.get(re.sub(r" I{1,3}$", "", name))
        add("GEM", name, b["item_class"] if b and b["item_class"] in GEM_CLASSES else None)
    for name, base in sorted(uniques):
        add("UNIQUE", name, base=base)
    # Bases dropped from both sources can still be on Standard items; keep their previous record.
    have = {r["name"] for r in out}
    out += [p for p in prev if p["namespace"] == "ITEM" and p.get("name") and p["name"] not in have]
    return out


# ---------------------------------------------------------------- stats


class Translation:
    """One stat_translations entry rendered to matcher strings."""

    def __init__(self, t, order):
        self.ids = t["ids"]
        self.order = order
        self.hashes = {x["id"].split(".", 1)[1].split("|")[0] for x in t.get("trade_stats", [])}
        self.matchers = []
        self.texts = [lines(PLACEHOLDER.sub("#", clean(v["string"]))) for v in t["English"]]
        self.dp = False
        self.count = False
        multi = len(t["English"]) > 1
        for v, text in zip(t["English"], self.texts):
            handlers = [h for hs in v["index_handlers"] for h in hs]
            shown = [int(m.group(1) or 0) for m in PLACEHOLDER.finditer(v["string"])]
            if "mages_legacy_index" in handlers:
                self.count = True
            if any(h in LOOKUP for i in shown for h in v["index_handlers"][i]):
                continue
            if any(DECIMAL.match(h) for i in shown for h in v["index_handlers"][i]):
                self.dp = True
            m = {"string": text}
            if any(h.startswith("negate") for i in shown for h in v["index_handlers"][i]):
                m["negate"] = True
            cond = v["condition"][0] if v["condition"] else {}
            if multi and v["format"] and v["format"][0] == "ignore" and not shown:
                value = cond.get("min", cond.get("max"))
                if value is not None and not cond.get("negated"):
                    m["value"] = value
            if all(x["string"] != m["string"] for x in self.matchers):
                self.matchers.append(m)


def option_ref(texts):
    """"Allocates A", "Allocates B" -> "Allocates #", cut on whole words."""
    if len(texts) == 1:
        return texts[0]
    pre = os.path.commonprefix(texts)
    pre = pre[: pre.rfind(" ") + 1]
    suf = os.path.commonprefix([t[::-1] for t in texts])[::-1]
    suf = suf[suf.find(" "):] if " " in suf else ""
    return f"{pre}#{suf}"


def build_stats(src):
    translations = []
    for n, name in enumerate(TRANSLATIONS):
        for i, t in enumerate(src[f"{name}.json"]):
            translations.append(Translation(t, (n, i)))
    by_hash = collections.defaultdict(list)
    by_text = collections.defaultdict(list)
    by_stat = collections.defaultdict(list)
    for tr in translations:
        by_stat[tr.ids[0]].append(tr)
        for h in tr.hashes:
            by_hash[h].append(tr)
        for text in {m["string"] for m in tr.matchers} | set(tr.texts):
            by_text[text].append(tr)

    # Trade stats grouped by hash: kind -> ids, plus option texts.
    trade = collections.OrderedDict()
    pseudo = []
    for group in src["trade_stats.json"]["result"]:
        for e in group["entries"]:
            kind, rest = e["id"].split(".", 1)
            if kind == "pseudo":
                pseudo.append(e)
                continue
            h, _, opt = rest.partition("|")
            g = trade.setdefault(h, {"ids": collections.defaultdict(set), "texts": [], "options": {}})
            g["ids"][kind].add(f"{kind}.{h}")
            if opt:
                g["options"].setdefault(int(opt), e["text"])
            elif e["text"] not in g["texts"]:
                g["texts"].append(e["text"])

    records = {}

    def record(ref):
        return records.setdefault(ref, {"ref": ref, "matchers": [], "ids": collections.defaultdict(set),
                                        "trs": [], "alt": [], "option": False, "inverted": False})

    def add_matcher(rec, m):
        if all(x["string"] != m["string"] for x in rec["matchers"]):
            rec["matchers"].append(dict(m))

    for h, g in trade.items():
        linked = list(by_hash.get(h, []))
        texts = [trade_norm(t) for t in g["texts"]]
        if not linked:
            for t in texts:
                linked += [tr for tr in by_text.get(t, []) if tr not in linked]
        if g["options"]:
            opts = sorted(g["options"].items())
            ref = trade_norm(option_ref([t for _, t in opts]))
            linked = linked or list(by_text.get(ref, []))
            rec = record(ref)
            rec["option"] = True
            for value, text in opts:
                add_matcher(rec, {"string": trade_norm(text), "value": value})
        else:
            known = {m["string"]: m for tr in linked for m in tr.matchers}
            ref = texts[0]
            rec = record(ref)
            rec["inverted"] |= known.get(ref, {}).get("negate", False)
            for t in texts:
                add_matcher(rec, known.get(t, {"string": t}))
            if not linked:
                for t in texts:
                    flip = re.sub(r"#% (increased|more) ", lambda m: "#% " + ("reduced" if m.group(1) == "increased" else "less") + " ", t, count=1)
                    if flip != t:
                        add_matcher(rec, {"string": flip, "negate": True})
        for kind, ids in g["ids"].items():
            rec["ids"][kind] |= ids
        rec["trs"] += [t for t in linked if t not in rec["trs"]]
        # The same stat worded for other contexts ("in your Maps"), unless tied to another trade stat.
        rec["alt"] += [t for tr in linked for t in by_stat[tr.ids[0]] if not t.hashes - {h} and t not in linked]

    for skill in BUILTIN_SKILLS:
        add_matcher(record(f"Grants Skill: {skill}"), {"string": f"Grants Skill: {skill}"})

    for e in pseudo:
        ref = re.sub(r"^\+#%", "#%", SUFFIX.sub("", e["text"]))
        rec = record(ref)
        if not rec["matchers"]:
            add_matcher(rec, {"string": ref + " "})
        rec["ids"]["pseudo"].add(e["id"])

    def merge(rec, into):
        del records[rec["ref"]]
        for m in rec["matchers"]:
            add_matcher(into, m)
        for kind, ids in rec["ids"].items():
            into["ids"][kind] |= ids
        into["trs"] += [t for t in rec["trs"] if t not in into["trs"]]
        into["alt"] += rec["alt"]
        into["inverted"] |= rec["inverted"]

    ranked = lambda: sorted(records.values(), key=lambda r: (-len(r["ids"]), r["ref"]))
    # Trade stats rendered from the same translation are one stat (e.g. "an additional Abyss").
    owner = {}
    for rec in [r for r in ranked() if not r["option"]]:
        other = next((owner[id(t)] for t in rec["trs"] if id(t) in owner), None)
        if other is None:
            owner.update((id(t), rec) for t in rec["trs"])
        else:
            merge(rec, other)
    # Waystone mods may read without "in Map"; one equal to an item stat joins it (as EE2 did).
    for rec in [r for r in ranked() if " in Map" in r["ref"] and not r["option"]]:
        for tr in rec["trs"] + rec["alt"]:
            for m in tr.matchers:
                add_matcher(rec, m)
        for m in list(rec["matchers"]):
            add_matcher(rec, {**m, "string": m["string"].replace(" in Map", "", 1)})
        plain = rec["ref"].replace(" in Map", "", 1)
        if plain in records and not records[plain]["option"]:
            merge(rec, records[plain])

    # Each matcher string belongs to one stat, searchable stats first; a stat keeps a shared
    # string only when it has no other.
    claimed = {}
    for rec in ranked():
        for tr in sorted(rec["trs"], key=lambda t: t.order) + sorted(rec["alt"], key=lambda t: t.order):
            for m in tr.matchers:
                add_matcher(rec, m)
        own = [m for m in rec["matchers"] if claimed.setdefault(m["string"], rec["ref"]) == rec["ref"]]
        rec["matchers"] = own or rec["matchers"]

    out = []
    for rec in sorted(records.values(), key=lambda r: r["ref"]):
        if not rec["matchers"]:
            continue
        hashes = {i.split(".", 1)[1] for ids in rec["ids"].values() for i in ids}
        trs = sorted(rec["trs"], key=lambda t: (not t.hashes & hashes, t.order))
        stat = {"ref": rec["ref"], "better": 1}
        if any(t.dp for t in trs):
            stat["dp"] = True
        stat["matchers"] = rec["matchers"]
        ids = {k: sorted(rec["ids"][k]) for k in sorted(rec["ids"], key=lambda k: (KEY_ORDER.index(k) if k in KEY_ORDER else 99, k))}
        stat["trade"] = {"ids": ids}
        for flag in ("inverted", "option"):
            if rec[flag]:
                stat["trade"][flag] = True
        if rec["option"] and any(t.count for t in trs):
            stat["trade"]["count"] = True
        if trs:
            stat["id"] = trs[0].ids[0]
        out.append(stat)
    return out


# ---------------------------------------------------------------- reports


def read_ndjson(path):
    try:
        with open(path, encoding="utf-8") as f:
            return [json.loads(l) for l in f if l.strip()]
    except FileNotFoundError:
        return []


def compare(old_items, new_items, old_stats, new_stats):
    def names(items):
        out = collections.defaultdict(set)
        for i in items:
            if i.get("name"):
                out[i["namespace"]].add(i["name"])
        return out

    on, nn = names(old_items), names(new_items)
    print("items per namespace (previous -> new):")
    for ns in sorted(set(on) | set(nn)):
        lost, gained = sorted(on[ns] - nn[ns]), sorted(nn[ns] - on[ns])
        print(f"  {ns}: {len(on[ns])} -> {len(nn[ns])}  lost {len(lost)}  gained {len(gained)}")
        print(f"    lost: {lost}")
        print(f"    gained: {gained}")

    def trade_ids(stats):
        return {i.split("|")[0] for s in stats for ids in (s["trade"].get("ids") or {}).values() for i in ids}

    def strings(stats):
        return {m["string"] for s in stats for m in s["matchers"]}

    ot, nt = trade_ids(old_stats), trade_ids(new_stats)
    os_, ns_ = strings(old_stats), strings(new_stats)
    print(f"stats: {len(old_stats)} -> {len(new_stats)} records")
    print(f"trade ids: {len(ot)} -> {len(nt)}  lost {len(ot - nt)}  gained {len(nt - ot)}")
    print(f"  lost: {sorted(ot - nt)}")
    print(f"matcher strings: {len(os_)} -> {len(ns_)}  lost {len(os_ - ns_)}  gained {len(ns_ - os_)}")
    # A line the previous data matched, with "#" as 10, that no new matcher reaches.
    unmatched = sorted(s for s in os_ - ns_ if not matches(s.strip().replace("#", "10"), ns_))
    print(f"  previously matched lines no longer matched: {len(unmatched)}: {unmatched}")
    old_refs = {s["ref"] for s in old_stats}
    print(f"refs lost: {sorted(old_refs - {s['ref'] for s in new_stats})}")


def matches(line, strings):
    """The parser's lookup: numbers become "#", trying every literal/generic mix."""
    nums = list(re.finditer(r"(?<![\d)])[+-]?\d+(?:\.\d+)?", line))
    if len(nums) > 4:
        return line in strings
    for mask in range(1 << len(nums)):
        out, at = [], 0
        for i, n in enumerate(nums):
            out += [line[at:n.start()], n.group() if mask >> i & 1 else "#"]
            at = n.end()
        if "".join(out) + line[at:] in strings:
            return True
    return line in strings


def parse_expect(path):
    """New, renamed and removed names from the item filter news post."""
    new, renamed, removed = [], [], []
    section = None
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            if line.startswith("Posted by"):
                break
            if re.match(r"item class:", line, re.I):
                section = "new"
            elif line == "Renamed Items":
                section = "renamed"
            elif line == "Removed Items":
                section = "removed"
            elif section == "new" and line != "New Items":
                new.append(line)
            elif section == "renamed":
                m = re.match(r'"(.+)" renamed to "(.+)"$', line)
                if m:
                    renamed.append(m.groups())
            elif section == "removed":
                removed.append(line)
    return new, renamed, removed


def check_expect(path, items):
    have = {i["name"] for i in items if i.get("name")}
    new, renamed, removed = parse_expect(path)
    missing = [n for n in new if n not in have]
    print(f"expect: {len(new)} new/reclassified names, missing {len(missing)}: {missing}")
    missing = [b for _, b in renamed if b not in have]
    print(f"expect: {len(renamed)} renames, new name missing {len(missing)}: {missing}")
    stale = [a for a, _ in renamed if a in have]
    print(f"expect: old names of renames still present {len(stale)}: {stale}")
    stale = [n for n in removed if n in have]
    print(f"expect: {len(removed)} removed, still present {len(stale)}: {stale}")


def write_ndjson(path, rows):
    with open(path + ".tmp", "w", encoding="utf-8", newline="\n") as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    os.replace(path + ".tmp", path)


def main():
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    data = os.path.join(root, "parser", "data")
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--out", default=data)
    ap.add_argument("--previous", default=data)
    ap.add_argument("--cache", default=os.path.join(tempfile.gettempdir(), "poex2-data-cache"))
    ap.add_argument("--refresh", action="store_true")
    ap.add_argument("--expect")
    ap.add_argument("--ninja-league")
    args = ap.parse_args()

    fetch(args.cache, args.refresh)
    src = {name: load(args.cache, name) for name in SOURCES}
    restore_translations(src, args.cache, args.refresh)
    old_items = read_ndjson(os.path.join(args.previous, "items.ndjson"))
    old_stats = read_ndjson(os.path.join(args.previous, "stats.ndjson"))
    ninja = fetch_ninja(args.cache, args.refresh, args.ninja_league)
    items = build_items(src, old_items, ninja)
    stats = build_stats(src)
    compare(old_items, items, old_stats, stats)
    uniques = [i for i in items if i["namespace"] == "UNIQUE"]
    bare = [f"{i['name']} ({i['unique']['base']})" for i in uniques if "icon" not in i]
    print(f"unique icons: {len(uniques) - len(bare)}/{len(uniques)}, missing {len(bare)}: {bare}")
    if args.expect:
        check_expect(args.expect, items)
    os.makedirs(args.out, exist_ok=True)
    write_ndjson(os.path.join(args.out, "items.ndjson"), items)
    write_ndjson(os.path.join(args.out, "stats.ndjson"), stats)


if __name__ == "__main__":
    main()
