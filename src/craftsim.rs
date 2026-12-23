//! Craft simulator: a virtual item that currency and omens change by the game's stated rules,
//! drawing mods from data/mods.json spawn weights, plus a Monte Carlo of simple strategies.
use crate::craft::{self, Family, essences, filled};
use crate::reveal::{self, Db};
use crate::theme::{self, ACCENT, Btn, FAINT, GOLD_LIGHT, LINE, MUTED, RED, SP_L, SP_M, SP_S, TEXT, WELL, cinzel_b, semi, txt};
use eframe::egui::{self, Color32, FontId, Sense, Stroke, pos2, vec2};
use poex2_types::PriceSnapshot;
use std::collections::HashSet;
use std::sync::Arc;

const MAGIC: Color32 = Color32::from_rgb(0x88, 0x88, 0xFF);
const RARE: Color32 = Color32::from_rgb(0xFF, 0xFF, 0x77);
const DESECRATED: Color32 = Color32::from_rgb(0xC0, 0x7A, 0xE0);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Rarity {
    #[default]
    Normal,
    Magic,
    Rare,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mod {
    pub id: usize,
    pub values: Vec<f64>,
    pub fractured: bool,
}

/// A desecrated reveal waiting for a pick.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub prefix: bool,
    pub ids: Vec<usize>,
    pub echo: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub rarity: Rarity,
    pub mods: Vec<Mod>,
    pub corrupted: bool,
    pub enchant: Option<Mod>,
    pub offer: Option<Offer>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Currency {
    Transmute,
    Augment,
    Regal,
    Exalt,
    Chaos,
    Annul,
    Divine,
    Alchemy,
    Vaal,
    Bone,
    /// Index into `Ctx::essences`.
    Essence(usize),
}

pub const ORBS: [(Currency, &str); 10] = [
    (Currency::Transmute, "Orb of Transmutation"),
    (Currency::Augment, "Orb of Augmentation"),
    (Currency::Regal, "Regal Orb"),
    (Currency::Exalt, "Exalted Orb"),
    (Currency::Chaos, "Chaos Orb"),
    (Currency::Annul, "Orb of Annulment"),
    (Currency::Divine, "Divine Orb"),
    (Currency::Alchemy, "Orb of Alchemy"),
    (Currency::Vaal, "Vaal Orb"),
    (Currency::Bone, "Bone"),
];

/// Omens the simulator applies, each with the currency it changes.
pub const OMENS: [(&str, &str); 23] = [
    ("Omen of Sinistral Exaltation", "Exalted: prefixes only"),
    ("Omen of Dextral Exaltation", "Exalted: suffixes only"),
    ("Omen of Greater Exaltation", "Exalted: two mods"),
    ("Omen of Sinistral Coronation", "Regal: a prefix"),
    ("Omen of Dextral Coronation", "Regal: a suffix"),
    ("Omen of Whittling", "Chaos: removes the lowest level mod"),
    ("Omen of Sinistral Erasure", "Chaos: removes a prefix"),
    ("Omen of Dextral Erasure", "Chaos: removes a suffix"),
    ("Omen of Sinistral Annulment", "Annulment: removes a prefix"),
    ("Omen of Dextral Annulment", "Annulment: removes a suffix"),
    ("Omen of Greater Annulment", "Annulment: removes two"),
    ("Omen of Light", "Annulment: removes only desecrated mods"),
    ("Omen of Sinistral Alchemy", "Alchemy: three prefixes"),
    ("Omen of Dextral Alchemy", "Alchemy: three suffixes"),
    ("Omen of Corruption", "Vaal: always changes the item"),
    ("Omen of Sinistral Crystallisation", "Perfect essence: removes a prefix"),
    ("Omen of Dextral Crystallisation", "Perfect essence: removes a suffix"),
    ("Omen of Sinistral Necromancy", "Desecration: a prefix"),
    ("Omen of Dextral Necromancy", "Desecration: a suffix"),
    ("Omen of the Sovereign", "Desecration: Ulaman mods (weapons, jewellery)"),
    ("Omen of the Liege", "Desecration: Amanamu mods (weapons, jewellery)"),
    ("Omen of the Blackblooded", "Desecration: Kurgal mods (weapons, jewellery)"),
    ("Omen of Abyssal Echoes", "Reveal: reroll the options once"),
];

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    pub fn f64(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn below(&mut self, n: usize) -> usize {
        (self.f64() * n as f64) as usize % n.max(1)
    }

    fn weighted(&mut self, w: &[f64]) -> Option<usize> {
        let total: f64 = w.iter().sum();
        if total <= 0.0 {
            return None;
        }
        let mut at = self.f64() * total;
        for (i, v) in w.iter().enumerate() {
            if at < *v {
                return Some(i);
            }
            at -= v;
        }
        w.iter().rposition(|v| *v > 0.0)
    }
}

/// An essence usable on the base: its mod there, and whether it is a Perfect-style one.
pub struct Ess {
    pub name: &'static str,
    pub id: usize,
    pub perfect: bool,
    pub fractured: bool,
}

/// What the item is crafted from: the regular pools per side, the corruption pool and essences.
pub struct Ctx<'a> {
    pub db: &'a Db,
    pub tags: &'a [String],
    pub class: &'a str,
    pub ilvl: u32,
    pools: [Vec<(usize, f64)>; 2],
    enchants: Vec<(usize, f64)>,
    pub essences: Vec<Ess>,
}

impl<'a> Ctx<'a> {
    pub fn new(db: &'a Db, tags: &'a [String], class: &'a str, ilvl: u32) -> Self {
        let pool = |domain: &str, affix: &str| -> Vec<(usize, f64)> {
            db.mods.iter().enumerate().filter(|(_, m)| m.domain == domain && m.affix == affix && m.level <= ilvl).map(|(i, m)| (i, m.weight(tags))).filter(|(_, w)| *w > 0.0).collect()
        };
        let mut ess = Vec::new();
        for e in essences() {
            let Some(f) = e.fx.iter().find(|f| f.classes.iter().any(|c| c == class)) else { continue };
            let want = f.text.join("\n");
            let hits: Vec<usize> = (0..db.mods.len()).filter(|i| {
                let m = &db.mods[*i];
                matches!(m.domain.as_str(), "item" | "essence") && filled(&m.text, &m.ranges) == want
            }).collect();
            let Some(id) = hits.iter().copied().find(|i| db.mods[*i].weight(tags) > 0.0).or(hits.first().copied()) else { continue };
            ess.push(Ess { name: &e.name, id, perfect: e.action.starts_with("Removes"), fractured: e.action.contains("Fractured") });
        }
        Self { db, tags, class, ilvl, pools: [pool("item", "prefix"), pool("item", "suffix")], enchants: pool("corrupted", "corrupted"), essences: ess }
    }

    fn prefix(&self, id: usize) -> bool {
        self.db.mods[id].affix == "prefix"
    }

    fn roll(&self, id: usize, rng: &mut Rng) -> Vec<f64> {
        self.db.mods[id]
            .ranges
            .iter()
            .map(|[a, b]| {
                let (lo, hi) = (a.min(*b), a.max(*b));
                let v = lo + rng.f64() * (hi - lo);
                if lo.fract() == 0.0 && hi.fract() == 0.0 { (lo + rng.f64() * (hi - lo + 1.0)).floor().min(hi) } else { (v * 100.0).round() / 100.0 }
            })
            .collect()
    }
}

/// How the omens chosen for the next currency read, by name.
pub type Omens = HashSet<&'static str>;

/// One use of currency: what happened, and the omens it used up.
#[derive(Debug, PartialEq)]
pub struct Done {
    pub note: String,
    pub used: Vec<&'static str>,
}

impl Item {
    fn limit(&self) -> usize {
        match self.rarity {
            Rarity::Normal => 0,
            Rarity::Magic => 1,
            Rarity::Rare => 3,
        }
    }

    pub fn count(&self, ctx: &Ctx, prefix: bool) -> usize {
        self.mods.iter().filter(|m| ctx.prefix(m.id) == prefix).count()
    }

    fn open(&self, ctx: &Ctx, prefix: bool) -> bool {
        self.count(ctx, prefix) < self.limit()
    }

    fn has_group(&self, ctx: &Ctx, id: usize) -> bool {
        let g = &ctx.db.mods[id].group;
        self.mods.iter().any(|m| ctx.db.mods[m.id].group == *g)
    }

    /// The regular mods that can be added on an open side (`side` forces one), with weights.
    fn cands(&self, ctx: &Ctx, side: Option<bool>) -> Vec<(usize, f64)> {
        let mut cands: Vec<(usize, f64)> = Vec::new();
        for (k, prefix) in [true, false].into_iter().enumerate() {
            if side.is_none_or(|s| s == prefix) && self.open(ctx, prefix) {
                cands.extend(ctx.pools[k].iter().filter(|(i, _)| !self.has_group(ctx, *i)));
            }
        }
        cands
    }

    /// Chance the mod `cur` adds next is one of `want`, under the side omens in `omens`. None when
    /// `cur` doesn't add one regular mod to this item.
    pub fn add_chance(&self, ctx: &Ctx, cur: Currency, omens: &Omens, want: &HashSet<usize>) -> Option<f64> {
        if self.offer.is_some() || self.corrupted {
            return None;
        }
        let mut it = self.clone();
        let mut used = Vec::new();
        let side = match (cur, it.rarity) {
            (Currency::Transmute, Rarity::Normal) => {
                it.rarity = Rarity::Magic;
                None
            }
            (Currency::Augment, Rarity::Magic) => None,
            (Currency::Regal, Rarity::Magic) => {
                it.rarity = Rarity::Rare;
                Self::side_omen(omens, "Omen of Sinistral Coronation", "Omen of Dextral Coronation", &mut used)
            }
            (Currency::Exalt, Rarity::Rare) => Self::side_omen(omens, "Omen of Sinistral Exaltation", "Omen of Dextral Exaltation", &mut used),
            _ => return None,
        };
        let cands = it.cands(ctx, side);
        let total: f64 = cands.iter().map(|c| c.1).sum();
        (total > 0.0).then(|| cands.iter().filter(|c| want.contains(&c.0)).map(|c| c.1).sum::<f64>() / total)
    }

    /// Adds one random regular mod on an open side (`side` forces one). False when none fits.
    fn add(&mut self, ctx: &Ctx, rng: &mut Rng, side: Option<bool>) -> bool {
        let cands = self.cands(ctx, side);
        let Some(at) = rng.weighted(&cands.iter().map(|c| c.1).collect::<Vec<_>>()) else { return false };
        let id = cands[at].0;
        self.mods.push(Mod { id, values: ctx.roll(id, rng), fractured: false });
        true
    }

    /// Removes a random mod `keep` allows (never a fractured one).
    fn remove(&mut self, rng: &mut Rng, ok: impl Fn(&Mod) -> bool) -> Option<Mod> {
        let can: Vec<usize> = (0..self.mods.len()).filter(|i| !self.mods[*i].fractured && ok(&self.mods[*i])).collect();
        (!can.is_empty()).then(|| self.mods.remove(can[rng.below(can.len())]))
    }

    fn side_omen(omens: &Omens, sinistral: &'static str, dextral: &'static str, used: &mut Vec<&'static str>) -> Option<bool> {
        if omens.contains(sinistral) {
            used.push(sinistral);
            Some(true)
        } else if omens.contains(dextral) {
            used.push(dextral);
            Some(false)
        } else {
            None
        }
    }

    /// Uses `cur` with `omens` active. Err says why it can't be used; the item is then unchanged.
    pub fn apply(&mut self, ctx: &Ctx, rng: &mut Rng, cur: Currency, omens: &Omens) -> Result<Done, &'static str> {
        if self.offer.is_some() {
            return Err("Pick a revealed mod first");
        }
        if self.corrupted {
            return Err("The item is corrupted");
        }
        let before = self.clone();
        let mut used = Vec::new();
        let mut note = String::new();
        let r = (|| {
            match cur {
                Currency::Transmute => {
                    if self.rarity != Rarity::Normal {
                        return Err("Needs a Normal item");
                    }
                    self.rarity = Rarity::Magic;
                    self.add(ctx, rng, None).then_some(()).ok_or("No mod can roll")
                }
                Currency::Augment => {
                    if self.rarity != Rarity::Magic {
                        return Err("Needs a Magic item");
                    }
                    self.add(ctx, rng, None).then_some(()).ok_or("No room for another mod")
                }
                Currency::Regal => {
                    if self.rarity != Rarity::Magic {
                        return Err("Needs a Magic item");
                    }
                    self.rarity = Rarity::Rare;
                    let side = Self::side_omen(omens, "Omen of Sinistral Coronation", "Omen of Dextral Coronation", &mut used);
                    self.add(ctx, rng, side).then_some(()).ok_or("No mod can roll")
                }
                Currency::Exalt => {
                    if self.rarity != Rarity::Rare {
                        return Err("Needs a Rare item");
                    }
                    let side = Self::side_omen(omens, "Omen of Sinistral Exaltation", "Omen of Dextral Exaltation", &mut used);
                    if !self.add(ctx, rng, side) {
                        return Err("No room for another mod");
                    }
                    if omens.contains("Omen of Greater Exaltation") {
                        used.push("Omen of Greater Exaltation");
                        self.add(ctx, rng, side);
                    }
                    Ok(())
                }
                Currency::Chaos => {
                    if self.rarity != Rarity::Rare {
                        return Err("Needs a Rare item");
                    }
                    let side = Self::side_omen(omens, "Omen of Sinistral Erasure", "Omen of Dextral Erasure", &mut used);
                    let ok = |m: &Mod| side.is_none_or(|s| ctx.prefix(m.id) == s);
                    let gone = if omens.contains("Omen of Whittling") {
                        used.push("Omen of Whittling");
                        let low = self.mods.iter().enumerate().filter(|(_, m)| !m.fractured && ok(m)).min_by_key(|(_, m)| ctx.db.mods[m.id].level).map(|(i, _)| i);
                        low.map(|i| self.mods.remove(i))
                    } else {
                        self.remove(rng, ok)
                    };
                    let gone = gone.ok_or("No mod it can remove")?;
                    note = format!("removed {}", short(ctx, &gone));
                    self.add(ctx, rng, None);
                    Ok(())
                }
                Currency::Annul => {
                    if self.mods.iter().all(|m| m.fractured) {
                        return Err("No mod it can remove");
                    }
                    let side = Self::side_omen(omens, "Omen of Sinistral Annulment", "Omen of Dextral Annulment", &mut used);
                    let light = omens.contains("Omen of Light");
                    if light {
                        used.push("Omen of Light");
                    }
                    let ok = |m: &Mod| side.is_none_or(|s| ctx.prefix(m.id) == s) && (!light || ctx.db.mods[m.id].domain == "desecrated");
                    let n = if omens.contains("Omen of Greater Annulment") {
                        used.push("Omen of Greater Annulment");
                        2
                    } else {
                        1
                    };
                    let mut gone = Vec::new();
                    for _ in 0..n {
                        if let Some(m) = self.remove(rng, ok) {
                            gone.push(short(ctx, &m));
                        }
                    }
                    if gone.is_empty() {
                        return Err("No mod it can remove");
                    }
                    note = format!("removed {}", gone.join(", "));
                    Ok(())
                }
                Currency::Divine => {
                    if self.mods.is_empty() {
                        return Err("No mods to reroll");
                    }
                    for m in &mut self.mods {
                        m.values = ctx.roll(m.id, rng);
                    }
                    Ok(())
                }
                Currency::Alchemy => {
                    if self.rarity == Rarity::Rare {
                        return Err("Needs a Normal or Magic item");
                    }
                    self.rarity = Rarity::Rare;
                    self.mods.clear();
                    match Self::side_omen(omens, "Omen of Sinistral Alchemy", "Omen of Dextral Alchemy", &mut used) {
                        Some(s) => {
                            for _ in 0..3 {
                                self.add(ctx, rng, Some(s));
                            }
                            self.add(ctx, rng, Some(!s));
                        }
                        None => {
                            for _ in 0..4 {
                                self.add(ctx, rng, None);
                            }
                        }
                    }
                    Ok(())
                }
                Currency::Vaal => {
                    self.corrupted = true;
                    let change = omens.contains("Omen of Corruption");
                    if change {
                        used.push("Omen of Corruption");
                    }
                    // ponytail: the outcome odds aren't published; even split over no change, an enchantment, rerolled values.
                    let outcome = if change { 1 + rng.below(2) } else { rng.below(3) };
                    note = match outcome {
                        1 => match rng.weighted(&ctx.enchants.iter().map(|e| e.1).collect::<Vec<_>>()) {
                            Some(at) => {
                                let id = ctx.enchants[at].0;
                                self.enchant = Some(Mod { id, values: ctx.roll(id, rng), fractured: false });
                                "added an enchantment".into()
                            }
                            None => "no change".into(),
                        },
                        2 if !self.mods.is_empty() => {
                            for m in &mut self.mods {
                                m.values = ctx.roll(m.id, rng);
                            }
                            "rerolled values".into()
                        }
                        _ => "no change".into(),
                    };
                    Ok(())
                }
                Currency::Essence(k) => {
                    let e = ctx.essences.get(k).ok_or("Unknown essence")?;
                    let prefix = ctx.prefix(e.id);
                    if e.perfect {
                        if self.rarity != Rarity::Rare {
                            return Err("Needs a Rare item");
                        }
                        let side = Self::side_omen(omens, "Omen of Sinistral Crystallisation", "Omen of Dextral Crystallisation", &mut used);
                        // Make room on the essence's side when that side is full.
                        let side = side.or((!self.open(ctx, prefix)).then_some(prefix));
                        let gone = self.remove(rng, |m| side.is_none_or(|s| ctx.prefix(m.id) == s)).ok_or("No mod it can remove")?;
                        note = format!("removed {}", short(ctx, &gone));
                    } else {
                        if self.rarity != Rarity::Magic {
                            return Err("Needs a Magic item");
                        }
                        self.rarity = Rarity::Rare;
                    }
                    if self.has_group(ctx, e.id) {
                        return Err("The item already has a mod of that kind");
                    }
                    if !self.open(ctx, prefix) {
                        return Err("No room on that side");
                    }
                    self.mods.push(Mod { id: e.id, values: ctx.roll(e.id, rng), fractured: e.fractured });
                    Ok(())
                }
                Currency::Bone => {
                    if self.rarity != Rarity::Rare {
                        return Err("Needs a Rare item");
                    }
                    let (_, lords_work) = craft::bone(ctx.class);
                    let mut o = reveal::Omens::default();
                    let side = Self::side_omen(omens, "Omen of Sinistral Necromancy", "Omen of Dextral Necromancy", &mut used);
                    let sides: Vec<bool> = [true, false].into_iter().filter(|p| side.is_none_or(|s| s == *p) && self.open(ctx, *p)).collect();
                    if sides.is_empty() {
                        return Err("No room for a desecrated mod");
                    }
                    let prefix = sides[rng.below(sides.len())];
                    if lords_work {
                        for (k, name) in ["Omen of the Blackblooded", "Omen of the Liege", "Omen of the Sovereign"].into_iter().enumerate() {
                            if omens.contains(name) {
                                o.lords[k] = true;
                                used.push(name);
                            }
                        }
                    }
                    let echo = omens.contains("Omen of Abyssal Echoes");
                    if echo {
                        used.push("Omen of Abyssal Echoes");
                    }
                    let ids = self.draw(ctx, rng, prefix, &o);
                    if ids.is_empty() {
                        return Err("No desecrated mod can roll here");
                    }
                    self.offer = Some(Offer { prefix, ids, echo });
                    note = "revealed".into();
                    Ok(())
                }
            }
        })();
        match r {
            Ok(()) => Ok(Done { note, used }),
            Err(e) => {
                *self = before;
                Err(e)
            }
        }
    }

    /// Three desecrated options for a side, drawn without replacement by weight.
    fn draw(&self, ctx: &Ctx, rng: &mut Rng, prefix: bool, o: &reveal::Omens) -> Vec<usize> {
        let groups: Vec<String> = self.mods.iter().map(|m| ctx.db.mods[m.id].group.clone()).collect();
        let mut pool = reveal::pool(ctx.db, if prefix { "prefix" } else { "suffix" }, ctx.tags, ctx.ilvl, &groups, o);
        let mut ids = Vec::new();
        while ids.len() < reveal::OFFERED {
            let Some(at) = rng.weighted(&pool.iter().map(|p| p.1).collect::<Vec<_>>()) else { break };
            ids.push(pool.remove(at).0);
        }
        ids
    }

    pub fn pick(&mut self, ctx: &Ctx, rng: &mut Rng, k: usize) {
        if let Some(o) = self.offer.take()
            && let Some(id) = o.ids.get(k)
        {
            self.mods.push(Mod { id: *id, values: ctx.roll(*id, rng), fractured: false });
        }
    }

    pub fn reroll_offer(&mut self, ctx: &Ctx, rng: &mut Rng, lords: [bool; 3]) {
        let Some(o) = self.offer.take() else { return };
        if !o.echo {
            self.offer = Some(o);
            return;
        }
        let ids = self.draw(ctx, rng, o.prefix, &reveal::Omens { lords, ..Default::default() });
        self.offer = Some(Offer { prefix: o.prefix, ids, echo: false });
    }
}

fn short(ctx: &Ctx, m: &Mod) -> String {
    rolled(&ctx.db.mods[m.id].text, &m.values).lines().next().unwrap_or("").to_string()
}

/// A template with its rolled numbers.
pub fn rolled(text: &str, values: &[f64]) -> String {
    let mut v = values.iter();
    text.chars().map(|c| if c == '#' { v.next().map_or("#".into(), |x| theme::num(*x)) } else { c.to_string() }).collect()
}

pub const STRATEGIES: [&str; 3] = ["Transmute \u{b7} Augment \u{b7} Regal \u{b7} Exalt", "Alchemy \u{b7} Exalt", "Alchemy \u{b7} Exalt \u{b7} Chaos \u{d7}30"];

/// Mean currency used per trial (one fresh base each) and the share of trials that hit.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub rate: f64,
    pub used: Vec<(Currency, f64)>,
}

/// Every target (a set of mod ids, one family's tiers) present on the item.
pub fn hit(item: &Item, targets: &[HashSet<usize>]) -> bool {
    targets.iter().all(|t| item.mods.iter().any(|m| t.contains(&m.id)))
}

/// Runs `strategy` on `trials` fresh bases; each stops once the targets are on the item.
pub fn simulate(ctx: &Ctx, strategy: usize, targets: &[HashSet<usize>], trials: usize, seed: u64) -> Outcome {
    let mut rng = Rng::new(seed);
    let none = Omens::new();
    let mut used = [0usize; 10];
    let mut hits = 0;
    let slot = |c: Currency| ORBS.iter().position(|o| o.0 == c).unwrap();
    for _ in 0..trials {
        let mut item = Item::default();
        let mut plan: Vec<Currency> = match strategy {
            0 => vec![Currency::Transmute, Currency::Augment, Currency::Regal, Currency::Exalt, Currency::Exalt, Currency::Exalt],
            _ => vec![Currency::Alchemy, Currency::Exalt, Currency::Exalt],
        };
        if strategy == 2 {
            plan.extend([Currency::Chaos; 30]);
        }
        for c in plan {
            if hit(&item, targets) {
                break;
            }
            if item.apply(ctx, &mut rng, c, &none).is_ok() {
                used[slot(c)] += 1;
            }
        }
        hits += hit(&item, targets) as usize;
    }
    let n = trials.max(1) as f64;
    Outcome { rate: hits as f64 / n, used: ORBS.iter().zip(used).filter(|(_, u)| *u > 0).map(|((c, _), u)| (*c, u as f64 / n)).collect() }
}

/// Price of one item in exalted orbs, if the snapshot has it.
pub fn price(snap: Option<&PriceSnapshot>, name: &str) -> Option<f64> {
    let snap = snap?;
    if name == "Exalted Orb" {
        return Some(1.0);
    }
    snap.entries.iter().find(|e| e.name == name).and_then(|e| crate::market::exalted(snap, e))
}

pub(crate) fn bone_name(class: &str) -> String {
    format!("Preserved {}", craft::bone(class).0)
}

fn cur_name(ctx: &Ctx, c: Currency) -> String {
    match c {
        Currency::Bone => bone_name(ctx.class),
        Currency::Essence(k) => ctx.essences.get(k).map_or("Essence".into(), |e| e.name.to_string()),
        c => ORBS.iter().find(|o| o.0 == c).map_or("", |o| o.1).to_string(),
    }
}

struct Entry {
    what: String,
    note: String,
    cost: Option<f64>,
}

/// The simulator's state for one base and item level.
pub struct Sim {
    key: (String, u32),
    item: Item,
    undo: Vec<(Item, usize)>,
    log: Vec<Entry>,
    omens: Omens,
    rng: Rng,
    msg: Option<String>,
    show_ess: bool,
    pub targets: HashSet<usize>,
    strategy: usize,
    result: Option<(Outcome, usize)>,
    running: Option<std::sync::mpsc::Receiver<(Outcome, usize)>>,
    find: String,
    ctx: Option<Ctx<'static>>,
}

impl Sim {
    pub fn new(base: &str, ilvl: u32) -> Self {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64);
        Self { key: (base.to_string(), ilvl), item: Item::default(), undo: Vec::new(), log: Vec::new(), omens: Omens::new(), rng: Rng::new(seed), msg: None, show_ess: false, targets: HashSet::new(), strategy: 0, result: None, running: None, find: String::new(), ctx: None }
    }

    pub fn is_for(&self, base: &str, ilvl: u32) -> bool {
        self.key.0 == base && self.key.1 == ilvl
    }

    fn reset(&mut self) {
        self.item = Item::default();
        self.undo.clear();
        self.log.clear();
        self.msg = None;
    }

    fn use_cur(&mut self, ctx: &Ctx, snap: Option<&PriceSnapshot>, c: Currency) {
        let before = self.item.clone();
        match self.item.apply(ctx, &mut self.rng, c, &self.omens) {
            Ok(d) => {
                self.undo.push((before, self.log.len()));
                let name = cur_name(ctx, c);
                let mut cost = price(snap, &name);
                for o in &d.used {
                    self.omens.remove(o);
                    cost = cost.zip(price(snap, o)).map(|(a, b)| a + b);
                }
                let what = if d.used.is_empty() { name } else { format!("{name} + {}", d.used.iter().map(|o| o.trim_start_matches("Omen of ").trim_start_matches("the ")).collect::<Vec<_>>().join(", ")) };
                self.log.push(Entry { what, note: d.note, cost });
                self.msg = None;
            }
            Err(e) => self.msg = Some(e.to_string()),
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, db: &'static Db, base: &'static reveal::Base, fams: &[Family], snap: Option<&PriceSnapshot>) {
        // Built once per base and item level: matching essences to mods is slow.
        let ctx = self.ctx.take().unwrap_or_else(|| Ctx::new(db, &base.tags, &base.class, self.key.1));
        egui::ScrollArea::vertical().id_salt("craft_sim").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = SP_L * 1.5;
            let want: HashSet<usize> = self.targets.iter().filter_map(|i| fams.get(*i)).flat_map(|f| f.tiers.iter().map(|t| t.0)).collect();
            ui.columns(2, |uis| {
                self.item_card(&mut uis[0], &ctx, snap);
                self.controls(&mut uis[1], &ctx, snap, &want);
            });
            ui.add_space(SP_M);
            self.target(ui, &ctx, fams, snap);
            ui.add_space(SP_M);
            ui.add(egui::Label::new(txt("Mods roll from the game's spawn weights at this item level. Vaal outcomes and the reveal draw follow stated effects, not published odds; Greater and Perfect orbs and bone tiers aren't modelled separately.", 11.0, FAINT)).wrap());
        });
        self.ctx = Some(ctx);
    }

    fn item_card(&mut self, ui: &mut egui::Ui, ctx: &Ctx, snap: Option<&PriceSnapshot>) {
        let total: Option<f64> = self.log.iter().map(|e| e.cost).sum();
        let it = &self.item;
        let (label, color) = match it.rarity {
            Rarity::Normal => ("Normal", TEXT),
            Rarity::Magic => ("Magic", MAGIC),
            Rarity::Rare => ("Rare", RARE),
        };
        egui::Frame::new().fill(WELL).stroke(Stroke::new(1.0, LINE)).corner_radius(2).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&self.key.0).font(cinzel_b(15.0)).color(color));
                ui.label(txt(format!("{label} \u{b7} iLvl {}", self.key.1), 11.5, FAINT));
                if it.corrupted {
                    ui.label(txt("Corrupted", 11.5, RED));
                }
                if !self.log.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cost_label(ui, total, snap, 13.0, GOLD_LIGHT);
                        ui.label(txt(format!("Spent \u{b7} {} uses", self.log.len()), 11.0, FAINT));
                    });
                }
            });
            ui.add_space(SP_S);
            if let Some(e) = &it.enchant {
                ui.add(egui::Label::new(txt(rolled(&ctx.db.mods[e.id].text, &e.values), 12.0, MAGIC)).wrap());
                ui.add_space(4.0);
            }
            if it.limit() == 0 {
                ui.label(txt("Normal item: no mods yet", 12.0, FAINT));
            }
            for prefix in [true, false].into_iter().filter(|_| it.limit() > 0) {
                let n = it.count(ctx, prefix);
                let open = it.limit().saturating_sub(n);
                let side = if prefix { "prefix" } else { "suffix" };
                let head = match open {
                    0 => format!("{} {n}/{}", if prefix { "Prefixes" } else { "Suffixes" }, it.limit()),
                    1 => format!("{} {n}/{} \u{b7} 1 open {side}", if prefix { "Prefixes" } else { "Suffixes" }, it.limit()),
                    k => format!("{} {n}/{} \u{b7} {k} open {side}es", if prefix { "Prefixes" } else { "Suffixes" }, it.limit()),
                };
                ui.label(txt(head, 10.5, FAINT));
                for m in it.mods.iter().filter(|m| ctx.prefix(m.id) == prefix) {
                    let rec = &ctx.db.mods[m.id];
                    let c = if rec.domain == "desecrated" { DESECRATED } else { TEXT };
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("T{}", ctx.db.tier(m.id))).font(semi(11.5)).color(ACCENT));
                        let mut s = rolled(&rec.text, &m.values).replace('\n', " / ");
                        if m.fractured {
                            s.push_str("  (fractured)");
                        }
                        ui.add(egui::Label::new(txt(s, 12.0, c)).wrap()).on_hover_text(format!("{}{}\nRange {}", rec.name.as_deref().map(|n| format!("{n} \u{b7} ")).unwrap_or_default(), rec.group, filled(&rec.text, &rec.ranges)));
                    });
                }
                ui.add_space(4.0);
            }
        });
        if let Some(o) = self.item.offer.clone() {
            ui.add_space(SP_S);
            ui.label(txt(format!("Reveal: pick one {}", if o.prefix { "prefix" } else { "suffix" }), 11.5, MUTED));
            for (k, id) in o.ids.iter().enumerate() {
                let rec = &ctx.db.mods[*id];
                let lord = rec.lord.as_deref().unwrap_or("");
                let r = ui.add(egui::Button::new(txt(format!("{}  {}", filled(&rec.text, &rec.ranges).replace('\n', " / "), lord), 12.0, DESECRATED)).wrap().min_size(vec2(ui.available_width(), 28.0)));
                if r.clicked() {
                    self.undo.push((self.item.clone(), self.log.len()));
                    self.item.pick(ctx, &mut self.rng, k);
                    break;
                }
            }
            if o.echo && theme::button(ui, "Reroll options", Btn::Ghost, true, 0.0).clicked() {
                let lords = ["Kurgal", "Amanamu", "Ulaman"].map(|l| o.ids.iter().all(|i| ctx.db.mods[*i].lord.as_deref() == Some(l)));
                self.item.reroll_offer(ctx, &mut self.rng, lords);
            }
        }
        if let Some(m) = &self.msg {
            ui.add_space(SP_S);
            ui.label(txt(m, 12.0, RED));
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui, ctx: &Ctx, snap: Option<&PriceSnapshot>, want: &HashSet<usize>) {
        theme::subheading(ui, "Currency", 0.0);
        ui.add_space(4.0);
        let mut pick = None;
        let mut off: Vec<(_, Vec<String>)> = Vec::new();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (c, _) in ORBS {
                let name = cur_name(ctx, c);
                let why = self.item.clone().apply(ctx, &mut Rng::new(1), c, &self.omens).err();
                let hit = (!want.is_empty()).then(|| self.item.add_chance(ctx, c, &self.omens, want)).flatten();
                if cur_button(ui, &name, why, price(snap, &name), snap, hit).clicked() {
                    pick = Some(c);
                }
                if let Some(w) = why {
                    let short = short_name(&name).to_string();
                    match off.iter_mut().find(|(r, _)| *r == w) {
                        Some((_, n)) => n.push(short),
                        None => off.push((w, vec![short])),
                    }
                }
            }
        });
        if !off.is_empty() {
            ui.add_space(4.0);
            let line = off.iter().map(|(w, n)| format!("{}: {w}", n.join(", "))).collect::<Vec<_>>().join(" \u{b7} ");
            ui.label(txt(format!("Greyed out \u{2014} {line}"), 11.5, FAINT));
        }
        ui.add_space(SP_S);
        ui.horizontal(|ui| {
            if theme::chip(ui, "Essences", Some(ctx.essences.len()), self.show_ess).clicked() {
                self.show_ess = !self.show_ess;
            }
            if theme::button(ui, "Undo", Btn::Ghost, !self.undo.is_empty(), 0.0).clicked()
                && let Some((it, n)) = self.undo.pop()
            {
                self.item = it;
                self.log.truncate(n);
                self.msg = None;
            }
            if theme::button(ui, "Reset", Btn::Ghost, true, 0.0).clicked() {
                self.reset();
            }
        });
        if self.show_ess {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for (k, e) in ctx.essences.iter().enumerate() {
                    let c = Currency::Essence(k);
                    let why = self.item.clone().apply(ctx, &mut Rng::new(1), c, &self.omens).err();
                    if cur_button(ui, e.name, why, price(snap, e.name), snap, None).on_hover_text(filled(&ctx.db.mods[e.id].text, &ctx.db.mods[e.id].ranges)).clicked() {
                        pick = Some(c);
                    }
                }
            });
        }
        if let Some(c) = pick {
            self.use_cur(ctx, snap, c);
        }
        ui.add_space(SP_S);
        theme::subheading(ui, "Omens for the next use", 0.0);
        ui.add_space(4.0);
        // Active omens stay in view; the full list folds away so the column stays short.
        let active_n = self.omens.len();
        let omens = &mut self.omens;
        let mut chips = |ui: &mut egui::Ui, active: bool| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for (name, what) in OMENS {
                    let on = omens.contains(name);
                    if on != active {
                        continue;
                    }
                    if theme::chip(ui, name.trim_start_matches("Omen of ").trim_start_matches("the "), None, on).on_hover_text(what).clicked() {
                        if on {
                            omens.remove(name);
                        } else {
                            omens.insert(name);
                        }
                    }
                }
            });
        };
        if active_n == 0 {
            ui.label(txt("None active", 11.5, FAINT));
        } else {
            chips(ui, true);
        }
        let n = OMENS.len() - active_n;
        crate::panel::disclosure(ui, ui.make_persistent_id("sim_omens"), &format!("Add an omen ({n})"), |ui| chips(ui, false));
        ui.add_space(SP_S);
        theme::subheading(ui, "Spent", 0.0);
        let total: Option<f64> = self.log.iter().map(|e| e.cost).sum();
        for e in self.log.iter().rev().take(12) {
            ui.horizontal(|ui| {
                ui.label(txt(&e.what, 11.5, MUTED));
                if !e.note.is_empty() {
                    ui.label(txt(&e.note, 11.0, FAINT));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| cost_label(ui, e.cost, snap, 11.5, TEXT));
            });
        }
        if self.log.is_empty() {
            ui.label(txt("Nothing used yet", 11.5, FAINT));
        } else {
            ui.horizontal(|ui| {
                ui.label(txt(format!("{} uses", self.log.len()), 12.0, MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| cost_label(ui, total, snap, 13.0, GOLD_LIGHT));
            });
        }
    }

    fn target(&mut self, ui: &mut egui::Ui, ctx: &Ctx<'static>, fams: &[Family], snap: Option<&PriceSnapshot>) {
        theme::subheading(ui, "Target", 0.0);
        ui.add(egui::Label::new(txt("Pick the mods you want (any tier), then estimate how often a strategy lands them on a fresh base.", 11.5, FAINT)).wrap());
        ui.add_space(4.0);
        theme::input(ui, &mut self.find, egui::Id::unique("craft_sim_find"), "Find a mod to target", 260.0_f32.min(ui.available_width()));
        ui.add_space(4.0);
        let needle = self.find.trim().to_lowercase();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            let mut shown = 0;
            for (i, f) in fams.iter().enumerate().filter(|(_, f)| f.best(ctx.db, ctx.ilvl).is_some()) {
                let m = &ctx.db.mods[f.tiers[0].0];
                let on = self.targets.contains(&i);
                if !on && (needle.is_empty() || !m.text.to_lowercase().contains(&needle) || shown >= 24) {
                    continue;
                }
                shown += !on as usize;
                let best = &ctx.db.mods[f.tiers[f.best(ctx.db, ctx.ilvl).unwrap_or(0)].0];
                let label = filled(&m.text, &best.ranges).replace('\n', " / ");
                if theme::chip(ui, &label, None, on).on_hover_text(if f.prefix { "Prefix" } else { "Suffix" }).clicked() {
                    if on {
                        self.targets.remove(&i);
                    } else {
                        self.targets.insert(i);
                    }
                    self.result = None;
                }
            }
        });
        ui.add_space(SP_S);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (k, s) in STRATEGIES.iter().enumerate() {
                if theme::chip(ui, s, None, self.strategy == k).clicked() {
                    self.strategy = k;
                    self.result = None;
                }
            }
            let ready = !self.targets.is_empty() && self.running.is_none();
            if theme::button(ui, if self.running.is_some() { "Estimating\u{2026}" } else { "Estimate" }, Btn::Primary, ready, 0.0).clicked() {
                let t: Vec<HashSet<usize>> = self.targets.iter().map(|i| fams[*i].tiers.iter().map(|t| t.0).collect()).collect();
                let (tx, rx) = std::sync::mpsc::channel();
                let (db, tags, class, ilvl, strategy, seed) = (ctx.db, ctx.tags, ctx.class, ctx.ilvl, self.strategy, self.rng.next());
                std::thread::spawn(move || {
                    let ctx = Ctx::new(db, tags, class, ilvl);
                    let _ = tx.send((simulate(&ctx, strategy, &t, 10_000, seed), strategy));
                });
                self.running = Some(rx);
                self.result = None;
            }
        });
        if let Some(rx) = &self.running {
            match rx.try_recv() {
                Ok(r) => {
                    self.result = Some(r);
                    self.running = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(50)),
                Err(_) => self.running = None,
            }
        }
        if let Some((o, s)) = &self.result {
            let per: Option<f64> = o.used.iter().map(|(c, n)| price(snap, &cur_name(ctx, *c)).map(|p| p * n)).sum();
            let each = per.map(|p| if o.rate > 0.0 { p / o.rate } else { f64::INFINITY });
            ui.add_space(4.0);
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
            let used = o.used.iter().map(|(c, n)| format!("{n:.1} {}", cur_name(ctx, *c))).collect::<Vec<_>>().join("\n");
            resp.on_hover_text(format!("Used per base on average:\n{used}\n~{} per hit", cost(each.filter(|v| v.is_finite()), snap)));
            let p = ui.painter();
            p.rect_filled(r, 2, WELL);
            p.text(pos2(r.left() + 10.0, r.top() + 15.0), egui::Align2::LEFT_CENTER, format!("Estimate \u{b7} {} \u{b7} 10,000 bases", STRATEGIES[*s]), FontId::proportional(11.0), FAINT);
            p.text(pos2(r.left() + 10.0, r.top() + 36.0), egui::Align2::LEFT_CENTER, format!("{}% of bases hit", pct(o.rate)), semi(14.0), ACCENT);
            let mut x = r.right() - 10.0;
            for (c, n) in o.used.iter().rev() {
                let a = Amount::new(p, format!("{n:.1}"), &cur_name(ctx, *c), FontId::proportional(11.0), MUTED);
                x -= a.width();
                a.paint(p, x, r.top() + 15.0);
                x -= 10.0;
            }
            let y = r.top() + 36.0;
            let tail = p.text(pos2(r.right() - 10.0, y), egui::Align2::RIGHT_CENTER, " per hit", semi(13.0), GOLD_LIGHT);
            match each.filter(|v| v.is_finite()) {
                Some(v) => {
                    let a = Amount::cost(p, v, snap, semi(13.0), GOLD_LIGHT);
                    let x = tail.left() - a.width();
                    a.paint(p, x, y);
                    p.text(pos2(x, y), egui::Align2::RIGHT_CENTER, "~", semi(13.0), GOLD_LIGHT);
                }
                None => {
                    p.text(pos2(tail.left(), y), egui::Align2::RIGHT_CENTER, "\u{2014}", semi(13.0), FAINT);
                }
            }
        }
    }
}

fn pct(v: f64) -> String {
    if v > 0.0 && v < 0.001 { "<0.1".into() } else { format!("{:.1}", v * 100.0) }
}

/// A cost in exalted orbs as its number and currency: divines from one divine up.
pub(crate) fn cost_parts(ex: f64, snap: Option<&PriceSnapshot>) -> (String, &'static str) {
    match snap.and_then(|s| s.divine_in_exalted) {
        Some(r) if r > 0.0 && ex >= r => (theme::num((ex / r * 10.0).round() / 10.0), "Divine Orb"),
        _ => (theme::num((ex * 10.0).round() / 10.0), "Exalted Orb"),
    }
}

/// A cost in words, for hover text.
pub(crate) fn cost(ex: Option<f64>, snap: Option<&PriceSnapshot>) -> String {
    ex.map_or("\u{2014}".into(), |v| {
        let (n, c) = cost_parts(v, snap);
        format!("{n} {c}")
    })
}

/// A cost as a label: the number and the currency icon, its name on hover.
pub(crate) fn cost_label(ui: &mut egui::Ui, ex: Option<f64>, snap: Option<&PriceSnapshot>, px: f32, color: Color32) -> egui::Response {
    match ex {
        Some(v) => {
            let (n, c) = cost_parts(v, snap);
            theme::amount(ui, egui::RichText::new(n).font(semi(px)).color(color), c, px + 3.0)
        }
        None => ui.label(txt("\u{2014}", px, FAINT)),
    }
}

/// A number and its currency icon laid out for a painter; the short unit stands in when the
/// icon is missing.
pub(crate) struct Amount {
    num: Arc<egui::Galley>,
    cur: String,
    tail: Option<Arc<egui::Galley>>,
    px: f32,
}

impl Amount {
    pub(crate) fn new(p: &egui::Painter, num: String, cur: &str, font: FontId, color: Color32) -> Self {
        let (full, short) = theme::currency(cur);
        let px = font.size + 4.0;
        let tail = theme::icon_tex(full).is_none().then(|| p.layout_no_wrap(short.to_string(), FontId::proportional((font.size - 1.0).max(10.0)), FAINT));
        Self { num: p.layout_no_wrap(num, font, color), cur: full.to_string(), tail, px }
    }

    pub(crate) fn cost(p: &egui::Painter, ex: f64, snap: Option<&PriceSnapshot>, font: FontId, color: Color32) -> Self {
        let (n, c) = cost_parts(ex, snap);
        Self::new(p, n, c, font, color)
    }

    pub(crate) fn width(&self) -> f32 {
        self.num.size().x + 3.0 + self.tail.as_ref().map_or(self.px, |t| t.size().x)
    }

    pub(crate) fn paint(&self, p: &egui::Painter, left: f32, cy: f32) {
        p.galley(pos2(left, cy - self.num.size().y / 2.0), self.num.clone(), TEXT);
        let x = left + self.num.size().x + 3.0;
        match &self.tail {
            Some(t) => p.galley(pos2(x, cy - t.size().y / 2.0), t.clone(), FAINT),
            None => crate::market::icon(p, pos2(x + self.px / 2.0, cy), self.px, &self.cur),
        }
    }
}

fn short_name(name: &str) -> &str {
    name.trim_start_matches("Orb of ").trim_end_matches(" Orb")
}

/// A currency button; the hover shows its price and, when targets are picked, the chance the mod it
/// adds is one of them.
fn cur_button(ui: &mut egui::Ui, name: &str, why: Option<&str>, price: Option<f64>, snap: Option<&PriceSnapshot>, hit: Option<f64>) -> egui::Response {
    let ok = why.is_none();
    let g = ui.painter().layout_no_wrap(short_name(name).to_string(), FontId::proportional(12.0), if ok { TEXT } else { FAINT });
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 40.0, 30.0), if ok { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let hov = ok && resp.hovered();
    p.rect_filled(r, 2, if hov { theme::RAISED } else { WELL });
    p.rect_stroke(r, 2, Stroke::new(1.0, if hov { theme::FRAME } else { LINE }), egui::StrokeKind::Inside);
    crate::market::icon(p, pos2(r.left() + 15.0, r.center().y), 20.0, name);
    if !ok {
        p.rect_filled(egui::Rect::from_center_size(pos2(r.left() + 15.0, r.center().y), vec2(22.0, 22.0)), 0, Color32::from_black_alpha(150));
    }
    p.galley(pos2(r.left() + 30.0, r.center().y - g.size().y / 2.0), g, if ok { TEXT } else { FAINT });
    let mut tip = format!("{name} \u{b7} {}", cost(price, snap));
    if let Some(w) = why {
        tip.push_str(&format!("\nCan't use: {w}"));
    }
    if let Some(h) = hit {
        tip.push_str(&format!("\n{}% to add one of your target mods", pct(h)));
    }
    let resp = resp.on_hover_text(tip);
    if ok { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reveal::{Base, ModRec};
    use std::collections::HashMap;

    fn rec(id: &str, domain: &str, affix: &str, group: &str) -> ModRec {
        ModRec {
            id: id.into(),
            domain: domain.into(),
            affix: affix.into(),
            level: 1,
            group: group.into(),
            tags: vec![],
            text: format!("+# to {id}"),
            ranges: vec![[1.0, 10.0]],
            weights: vec![("ring".into(), 100.0)],
            lord: None,
            name: None,
        }
    }

    fn db() -> Db {
        let mut mods = Vec::new();
        for k in 0..4 {
            mods.push(rec(&format!("P{k}"), "item", "prefix", &format!("PG{k}")));
            mods.push(rec(&format!("S{k}"), "item", "suffix", &format!("SG{k}")));
        }
        // Same group as P0: never both on one item.
        mods.push(rec("P0b", "item", "prefix", "PG0"));
        mods.push(rec("D0", "desecrated", "suffix", "DG"));
        mods.push(rec("C0", "corrupted", "", "CG"));
        let bases = HashMap::from([("Ring".to_string(), Base { tags: vec!["ring".into()], class: "Ring".into(), ..Default::default() })]);
        Db::new(mods, bases)
    }

    #[test]
    fn add_chance_counts_open_sides() {
        let db = db();
        let tags = vec!["ring".to_string()];
        let ctx = Ctx::new(&db, &tags, "Ring", 82);
        let id = |n: &str| db.mods.iter().position(|m| m.id == n).unwrap();
        let want = HashSet::from([id("P1")]);
        let none = Omens::new();
        // Normal: 9 regular mods of weight 100 can roll, one is wanted.
        let it = Item::default();
        assert!((it.add_chance(&ctx, Currency::Transmute, &none, &want).unwrap() - 1.0 / 9.0).abs() < 1e-9);
        assert_eq!(it.add_chance(&ctx, Currency::Exalt, &none, &want), None);
        // Sinistral exaltation: only the 5 prefixes.
        let rare = Item { rarity: Rarity::Rare, ..Item::default() };
        let sin = Omens::from(["Omen of Sinistral Exaltation"]);
        assert!((rare.add_chance(&ctx, Currency::Exalt, &sin, &want).unwrap() - 1.0 / 5.0).abs() < 1e-9);
    }

    #[test]
    fn currency_rules() {
        let db = db();
        let tags = vec!["ring".to_string()];
        let ctx = Ctx::new(&db, &tags, "Ring", 82);
        let none = Omens::new();
        for seed in 1..200 {
            let mut rng = Rng::new(seed);
            let mut it = Item::default();
            assert_eq!(it.apply(&ctx, &mut rng, Currency::Augment, &none).err(), Some("Needs a Magic item"));
            assert_eq!(it, Item::default());
            it.apply(&ctx, &mut rng, Currency::Transmute, &none).unwrap();
            it.apply(&ctx, &mut rng, Currency::Augment, &none).unwrap();
            assert_eq!((it.rarity, it.mods.len(), it.count(&ctx, true)), (Rarity::Magic, 2, 1));
            assert_eq!(it.apply(&ctx, &mut rng, Currency::Augment, &none).err(), Some("No room for another mod"));
            it.apply(&ctx, &mut rng, Currency::Regal, &none).unwrap();
            while it.apply(&ctx, &mut rng, Currency::Exalt, &none).is_ok() {}
            assert_eq!((it.rarity, it.count(&ctx, true), it.count(&ctx, false)), (Rarity::Rare, 3, 3));
            let groups: HashSet<&str> = it.mods.iter().map(|m| db.mods[m.id].group.as_str()).collect();
            assert_eq!(groups.len(), 6, "one mod per group");
            assert!(it.mods.iter().all(|m| (1.0..=10.0).contains(&m.values[0]) && m.values[0].fract() == 0.0));
            it.apply(&ctx, &mut rng, Currency::Chaos, &none).unwrap();
            assert_eq!(it.mods.len(), 6);
            let side = Omens::from(["Omen of Dextral Annulment"]);
            let d = it.apply(&ctx, &mut rng, Currency::Annul, &side).unwrap();
            assert_eq!((it.count(&ctx, true), it.count(&ctx, false), d.used), (3, 2, vec!["Omen of Dextral Annulment"]));
            it.apply(&ctx, &mut rng, Currency::Bone, &none).unwrap();
            assert!(it.apply(&ctx, &mut rng, Currency::Exalt, &none).is_err(), "reveal pending");
            assert_eq!(it.offer.as_ref().map(|o| (o.prefix, o.ids.len())), Some((false, 1)));
            it.pick(&ctx, &mut rng, 0);
            assert_eq!((it.count(&ctx, false), db.mods[it.mods.last().unwrap().id].id.as_str()), (3, "D0"));
            let light = it.apply(&ctx, &mut rng, Currency::Annul, &Omens::from(["Omen of Light"])).unwrap();
            assert!(light.note.contains("D0") && it.mods.iter().all(|m| db.mods[m.id].domain == "item"));
        }
    }

    #[test]
    fn alchemy_omens_and_vaal() {
        let db = db();
        let tags = vec!["ring".to_string()];
        let ctx = Ctx::new(&db, &tags, "Ring", 82);
        let mut rng = Rng::new(9);
        let mut it = Item::default();
        it.apply(&ctx, &mut rng, Currency::Alchemy, &Omens::from(["Omen of Dextral Alchemy"])).unwrap();
        assert_eq!((it.count(&ctx, true), it.count(&ctx, false)), (1, 3));
        it.apply(&ctx, &mut rng, Currency::Vaal, &Omens::from(["Omen of Corruption"])).unwrap();
        assert!(it.corrupted);
        assert!(it.apply(&ctx, &mut rng, Currency::Exalt, &Omens::new()).is_err());
    }

    #[test]
    fn estimate_hits_targets() {
        let db = db();
        let tags = vec!["ring".to_string()];
        let ctx = Ctx::new(&db, &tags, "Ring", 82);
        // Every prefix and suffix fills a rare, so a full rare always has P1.
        let t = vec![HashSet::from([2usize])];
        let o = simulate(&ctx, 1, &t, 2000, 3);
        assert!(o.rate > 0.5, "{o:?}");
        assert!(simulate(&ctx, 0, &[HashSet::from([usize::MAX])], 100, 3).rate == 0.0);
    }

    #[test]
    fn sim_text_never_overlaps() {
        let db = reveal::db().unwrap();
        let base = &db.bases["Iron Ring"];
        let fams = craft::families(db, &base.tags, "item");
        let ectx = egui::Context::default();
        theme::apply_theme(&ectx);
        let mut sim = Sim::new("Iron Ring", 82);
        {
            let ctx = Ctx::new(db, &base.tags, &base.class, 82);
            for c in [Currency::Alchemy, Currency::Exalt, Currency::Exalt, Currency::Vaal] {
                sim.use_cur(&ctx, None, c);
            }
            let t: Vec<HashSet<usize>> = vec![fams[0].tiers.iter().map(|t| t.0).collect()];
            sim.targets.insert(0);
            sim.result = Some((simulate(&ctx, 1, &t, 200, 1), 1));
        }
        for size in [vec2(820.0, 640.0), vec2(1180.0, 760.0)] {
            let mut out = None;
            for _ in 0..3 {
                let mut o = ectx.run_ui(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), ..Default::default() }, |ui| sim.show(ui, db, base, &fams, None));
                o.textures_delta.clear();
                out = Some(o);
            }
            let texts: Vec<egui::Rect> = out.unwrap().shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Text(t) if !t.galley.text().is_empty())).map(|s| s.shape.visual_bounding_rect().intersect(s.clip_rect)).filter(|r| r.is_positive()).collect();
            assert!(texts.len() > 20, "{}", texts.len());
            for (i, a) in texts.iter().enumerate() {
                for b in &texts[i + 1..] {
                    assert!(!a.shrink(1.0).intersects(b.shrink(1.0)), "{size:?}: {a:?} overlaps {b:?}");
                }
            }
        }
    }

    #[test]
    fn essences_on_shipped_data() {
        let db = reveal::db().unwrap();
        let base = &db.bases["Rusted Cuirass"];
        let ctx = Ctx::new(db, &base.tags, &base.class, 82);
        let k = ctx.essences.iter().position(|e| e.name == "Lesser Essence of the Body").unwrap();
        assert!(ctx.essences.iter().any(|e| e.perfect) && ctx.essences.len() > 20);
        let mut rng = Rng::new(5);
        let mut it = Item::default();
        assert!(it.apply(&ctx, &mut rng, Currency::Essence(k), &Omens::new()).is_err());
        it.apply(&ctx, &mut rng, Currency::Transmute, &Omens::new()).unwrap();
        if it.apply(&ctx, &mut rng, Currency::Essence(k), &Omens::new()).is_ok() {
            assert_eq!(it.rarity, Rarity::Rare);
            assert!(db.mods[it.mods.last().unwrap().id].text.contains("maximum Life"));
        }
    }
}
