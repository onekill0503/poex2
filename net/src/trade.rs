//! Trade site client (`/api/trade2`): search, then fetch the cheapest listings. Follows EE2's
//! flow: requests only on a price check or Search click, header-driven rate limits, refuse rather than
//! queue, and a 5-minute result cache.
use crate::limit::{MAX_WAIT, Policy};
use crate::{ListedItem, ListedMod, ListedProperty, Listing};
use poex2_parser::{ModKind, Rarity};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const BASE: &str = "https://www.pathofexile.com";
const CACHE_TTL: Duration = Duration::from_secs(5 * 60);
/// Listings fetched per search (one fetch request).
const FETCH: usize = 10;

/// What to search for, already resolved to trade ids.
#[derive(Clone, Debug, Default)]
pub struct Query {
    /// Unique name.
    pub name: Option<String>,
    /// Base type.
    pub base: Option<String>,
    /// Trade category such as "weapon.bow", searched instead of a base.
    pub category: Option<&'static str>,
    pub stats: Vec<StatQuery>,
    /// `equipment_filters` ranges by key, e.g. ("dps", Some(280.0), None).
    pub equipment: Vec<(&'static str, Option<f64>, Option<f64>)>,
    pub ilvl_min: Option<u32>,
    pub quality_min: Option<u32>,
    /// Rune (augment) sockets.
    pub sockets_min: Option<u32>,
    pub corrupted: Option<bool>,
    /// Normal, magic and rare items: only non-unique, not mirrored, not sanctified (as EE2).
    pub non_unique: bool,
    /// Exact rarity ("normal", "magic") in place of any non-unique: a craft base.
    pub rarity: Option<&'static str>,
    /// Uniques of `base` whatever their name (an unidentified unique).
    pub unique: bool,
}

/// One stat filter. Several ids (any of them matches) go into a shared "count" group.
#[derive(Clone, Debug)]
pub struct StatQuery {
    pub ids: Vec<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Query {
    /// The search request body.
    pub fn to_json(&self) -> Value {
        let (mut and, mut any, mut n) = (Vec::new(), Vec::new(), 0);
        for s in &self.stats {
            let mut value = Map::new();
            if let Some(v) = s.min {
                value.insert("min".into(), json!(v));
            }
            if let Some(v) = s.max {
                value.insert("max".into(), json!(v));
            }
            let filter = |id: &String| {
                let mut f = json!({ "id": id });
                if !value.is_empty() {
                    f["value"] = Value::Object(value.clone());
                }
                f
            };
            match s.ids.as_slice() {
                [id] => and.push(filter(id)),
                ids => {
                    any.extend(ids.iter().map(filter));
                    n += 1;
                }
            }
        }
        // One count group per stat makes trade2 refuse 4 of them as "too complex"; one shared group does not.
        let mut stats = vec![json!({ "type": "and", "filters": and })];
        if n > 0 {
            stats.push(json!({ "type": "count", "value": { "min": n }, "filters": any }));
        }

        let mut type_f = Map::new();
        if let Some(r) = self.rarity {
            type_f.insert("rarity".into(), json!({ "option": r }));
        } else if self.non_unique {
            type_f.insert("rarity".into(), json!({ "option": "nonunique" }));
        } else if self.unique {
            type_f.insert("rarity".into(), json!({ "option": "unique" }));
        }
        if let Some(c) = self.category {
            type_f.insert("category".into(), json!({ "option": c }));
        }
        if let Some(l) = self.ilvl_min {
            type_f.insert("ilvl".into(), json!({ "min": l }));
        }
        if let Some(q) = self.quality_min {
            type_f.insert("quality".into(), json!({ "min": q }));
        }
        let mut misc = Map::new();
        if let Some(c) = self.corrupted {
            misc.insert("corrupted".into(), json!({ "option": c.to_string() }));
        }
        if self.non_unique {
            misc.insert("mirrored".into(), json!({ "option": "false" }));
            if self.corrupted != Some(true) {
                misc.insert("sanctified".into(), json!({ "option": "false" }));
            }
        }
        let mut equip = Map::new();
        for (k, min, max) in &self.equipment {
            let mut r = Map::new();
            if let Some(v) = min {
                r.insert("min".into(), json!(v));
            }
            if let Some(v) = max {
                r.insert("max".into(), json!(v));
            }
            if !r.is_empty() {
                equip.insert((*k).into(), Value::Object(r));
            }
        }
        if let Some(n) = self.sockets_min {
            equip.insert("rune_sockets".into(), json!({ "min": n }));
        }
        let mut filters = Map::new();
        if !equip.is_empty() {
            filters.insert("equipment_filters".into(), json!({ "filters": equip }));
        }
        if !type_f.is_empty() {
            filters.insert("type_filters".into(), json!({ "filters": type_f }));
        }
        if !misc.is_empty() {
            filters.insert("misc_filters".into(), json!({ "filters": misc }));
        }

        let mut q = json!({ "status": { "option": "securable" }, "stats": stats, "filters": filters });
        if let Some(n) = &self.name {
            q["name"] = json!(n);
        }
        if let Some(b) = &self.base {
            q["type"] = json!(b);
        }
        json!({ "query": q, "sort": { "price": "asc" } })
    }
}

#[derive(Debug, PartialEq)]
pub enum TradeError {
    /// Retry after this many seconds.
    RateLimited(u32),
    /// A message for the user.
    Failed(String),
}

struct State {
    search: Policy,
    fetch: Policy,
    cache: HashMap<u64, (Instant, String, u32, Vec<Listing>)>,
    /// Display currency the cached values were converted to.
    currency: String,
    /// Cookies the site set (Cloudflare's `__cf_bm` and the like), sent back as-is.
    // No expiry or path handling: the trade site sets a handful of site-wide cookies.
    cookies: BTreeMap<String, String>,
}

/// Trade site client. One search at a time: the state lock is held for a whole search, so
/// concurrent searches queue behind it and then meet the rate limiter.
pub struct Trade {
    agent: ureq::Agent,
    state: Mutex<State>,
}

#[derive(Deserialize)]
struct SearchResult {
    id: String,
    #[serde(default)]
    result: Vec<String>,
    #[serde(default)]
    total: u32,
}

impl Trade {
    pub fn new(user_agent: &str) -> Self {
        Self {
            agent: crate::agent(user_agent),
            state: Mutex::new(State {
                search: Policy::default(),
                fetch: Policy::default(),
                cache: HashMap::new(),
                currency: String::new(),
                cookies: BTreeMap::new(),
            }),
        }
    }

    /// Searches `league` and fetches the cheapest listings. `rates` maps a trade currency id
    /// (e.g. "divine") to its value in `display_currency`; changing that currency drops the
    /// cache. Returns the search id with the total and listings.
    pub fn search(&self, q: &Query, league: &str, display_currency: &str, rates: &HashMap<String, f64>) -> Result<(String, u32, Vec<Listing>), TradeError> {
        let body = q.to_json().to_string();
        let mut h = DefaultHasher::new();
        (&body, league).hash(&mut h);
        let key = h.finish();
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let st = &mut *st;
        if st.currency != display_currency {
            st.cache.clear();
            st.currency = display_currency.into();
        }
        let now = Instant::now();
        st.cache.retain(|_, (t, ..)| *t + CACHE_TTL > now);
        if let Some((_, id, total, rows)) = st.cache.get(&key) {
            return Ok((id.clone(), *total, rows.clone()));
        }

        // Refuse up front if either step would have to wait (EE2's preventQueueCreation).
        let wait = st.search.wait(now).max(st.fetch.wait(now));
        if wait >= MAX_WAIT {
            return Err(TradeError::RateLimited(secs(wait)));
        }
        std::thread::sleep(st.search.wait(now));
        st.search.record(Instant::now());
        let url = format!("{BASE}/api/trade2/search/poe2/{}", crate::encode(league));
        let req = with_cookies(self.agent.post(&url), &st.cookies).header("Content-Type", "application/json");
        let text = finish(req.send(&body), &mut st.search, &mut st.cookies)?;
        let found: SearchResult = serde_json::from_str(&text).map_err(|e| TradeError::Failed(format!("Unexpected search response: {e}")))?;
        if found.result.is_empty() {
            st.cache.insert(key, (now, found.id.clone(), found.total, Vec::new()));
            return Ok((found.id, found.total, Vec::new()));
        }

        let wait = st.fetch.wait(Instant::now());
        if wait >= MAX_WAIT {
            return Err(TradeError::RateLimited(secs(wait)));
        }
        std::thread::sleep(wait);
        st.fetch.record(Instant::now());
        let ids = found.result.iter().take(FETCH).map(String::as_str).collect::<Vec<_>>().join(",");
        let url = format!("{BASE}/api/trade2/fetch/{ids}?query={}&realm=poe2", crate::encode(&found.id));
        let text = finish(with_cookies(self.agent.get(&url), &st.cookies).call(), &mut st.fetch, &mut st.cookies)?;
        let rows = listings(&text, unix_now(), rates).map_err(TradeError::Failed)?;
        st.cache.insert(key, (now, found.id.clone(), found.total, rows.clone()));
        Ok((found.id, found.total, rows))
    }
}

/// The trade site page for a search id.
pub fn site_url(league: &str, id: &str) -> String {
    format!("{BASE}/trade2/search/poe2/{}/{id}", crate::encode(league))
}

fn secs(d: Duration) -> u32 {
    d.as_secs_f64().ceil() as u32
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn with_cookies<B>(req: ureq::RequestBuilder<B>, cookies: &BTreeMap<String, String>) -> ureq::RequestBuilder<B> {
    let req = req.header("Accept", "application/json");
    if cookies.is_empty() {
        return req;
    }
    let line = cookies.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ");
    req.header("Cookie", line)
}

/// Reads a response: keeps cookies, adapts the policy, maps errors to user-facing ones.
fn finish(resp: Result<ureq::http::Response<ureq::Body>, ureq::Error>, policy: &mut Policy, cookies: &mut BTreeMap<String, String>) -> Result<String, TradeError> {
    let mut resp = resp.map_err(|e| TradeError::Failed(format!("Cannot reach the trade site: {e}")))?;
    let now = Instant::now();
    let headers = resp.headers();
    for v in headers.get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()) {
        if let Some((k, v)) = v.split(';').next().and_then(|kv| kv.split_once('=')) {
            cookies.insert(k.trim().into(), v.trim().into());
        }
    }
    let get = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).map(String::from);
    policy.update(get, now);
    let code = resp.status().as_u16();
    if code == 429 {
        let after = get("retry-after").and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(60);
        policy.block(now + Duration::from_secs(after));
        return Err(TradeError::RateLimited(after as u32));
    }
    let text = resp.body_mut().read_to_string().map_err(|e| TradeError::Failed(format!("Trade site response: {e}")))?;
    if (200..300).contains(&code) {
        Ok(text)
    } else {
        Err(TradeError::Failed(status_error(code, &text)))
    }
}

fn status_error(code: u16, body: &str) -> String {
    let msg = serde_json::from_str::<Value>(body).ok().and_then(|v| v["error"]["message"].as_str().map(String::from));
    match code {
        400 => format!("Trade site rejected the search: {}", msg.as_deref().unwrap_or("bad request")),
        401 | 403 => format!("Trade site refused the request (HTTP {code}); it may be blocking this client."),
        404 => "Trade site does not know this league; check the league in Settings.".into(),
        503 => "Trade site is down for maintenance; try again later.".into(),
        500..=599 => format!("Trade site error (HTTP {code}); try again later."),
        _ => format!("Trade search failed (HTTP {code}){}", msg.map(|m| format!(": {m}")).unwrap_or_default()),
    }
}

#[derive(Deserialize)]
struct FetchResponse {
    result: Vec<Option<Fetched>>,
}

#[derive(Deserialize)]
struct Fetched {
    listing: FetchListing,
    item: FetchItem,
}

#[derive(Deserialize)]
struct FetchListing {
    #[serde(default)]
    indexed: String,
    price: Option<Price>,
    account: Account,
}

#[derive(Deserialize)]
struct Price {
    amount: f64,
    currency: String,
}

#[derive(Deserialize)]
struct Account {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FetchItem {
    #[serde(default)]
    name: String,
    #[serde(default)]
    type_line: String,
    rarity: Option<String>,
    ilvl: Option<u32>,
    #[serde(default = "yes")]
    identified: bool,
    #[serde(default)]
    corrupted: bool,
    #[serde(default)]
    duplicated: bool,
    note: Option<String>,
    #[serde(default)]
    properties: Vec<Line>,
    #[serde(default)]
    requirements: Vec<Line>,
    #[serde(flatten)]
    mods: HashMap<String, Value>,
    #[serde(default)]
    extended: Extended,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
struct Line {
    name: String,
    #[serde(default)]
    values: Vec<(String, i32)>,
}

#[derive(Deserialize, Default)]
struct Extended {
    #[serde(default)]
    mods: HashMap<String, Vec<ModMeta>>,
    #[serde(default)]
    hashes: HashMap<String, Vec<ModHash>>,
}

/// `[stat id, indexes into extended.mods]` for one displayed mod line.
type ModHash = (String, Option<Vec<usize>>);

#[derive(Deserialize)]
struct ModMeta {
    tier: Option<String>,
}

/// `[Physical|Physical Damage]` -> `Physical Damage`, `[Stun]` -> `Stun`.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('[') {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find(']') else { break };
        let inner = &rest[i + 1..i + j];
        out.push_str(inner.rsplit('|').next().unwrap_or(inner));
        rest = &rest[i + j + 1..];
    }
    out.push_str(rest);
    out
}

/// Fetch JSON field, its kind and the `extended` key, in display order.
const MOD_FIELDS: [(&str, ModKind, &str); 7] = [
    ("enchantMods", ModKind::Enchant, "enchant"),
    ("runeMods", ModKind::Rune, "rune"),
    ("implicitMods", ModKind::Implicit, "implicit"),
    ("fracturedMods", ModKind::Fractured, "fractured"),
    ("explicitMods", ModKind::Explicit, "explicit"),
    ("desecratedMods", ModKind::Desecrated, "desecrated"),
    ("craftedMods", ModKind::Crafted, "crafted"),
];

fn item(it: FetchItem) -> ListedItem {
    let mut mods = Vec::new();
    for (field, kind, key) in MOD_FIELDS {
        let Some(Value::Array(lines)) = it.mods.get(field) else { continue };
        let meta = it.extended.mods.get(key).map_or(&[][..], Vec::as_slice);
        let hashes = it.extended.hashes.get(key).map_or(&[][..], Vec::as_slice);
        for (i, line) in lines.iter().enumerate() {
            // Older responses list strings with tiers in `extended`; newer ones list objects.
            let (text, tiers): (&str, Vec<&str>) = match line {
                Value::String(s) => {
                    let idx = hashes.get(i).and_then(|h| h.1.as_deref()).unwrap_or_default();
                    (s, idx.iter().filter_map(|j| meta.get(*j)?.tier.as_deref()).collect())
                }
                v => (
                    v["description"].as_str().unwrap_or_default(),
                    v["mods"].as_array().into_iter().flatten().filter_map(|m| m["tier"].as_str()).collect(),
                ),
            };
            let tiers: Vec<&str> = tiers.into_iter().filter(|t| !t.is_empty()).collect();
            mods.push(ListedMod { kind, tier: (!tiers.is_empty()).then(|| tiers.join(" + ")), text: plain(text) });
        }
    }
    let mut item_class = String::new();
    let mut properties = Vec::new();
    for p in it.properties {
        match p.values.first() {
            None if item_class.is_empty() => item_class = plain(&p.name),
            None => {}
            Some((v, ty)) => properties.push(ListedProperty { name: plain(&p.name), value: v.clone(), augmented: *ty == 1 }),
        }
    }
    let rarity = match it.rarity.as_deref() {
        Some("Magic") => Rarity::Magic,
        Some("Rare") => Rarity::Rare,
        Some("Unique") => Rarity::Unique,
        Some("Normal") => Rarity::Normal,
        _ => Rarity::Currency,
    };
    ListedItem {
        name: it.name,
        type_line: it.type_line,
        item_class,
        rarity,
        item_level: it.ilvl,
        requirements: it.requirements.into_iter().filter_map(|r| Some((plain(&r.name), r.values.first()?.0.clone()))).collect(),
        properties,
        mods,
        corrupted: it.corrupted,
        unidentified: !it.identified,
        mirrored: it.duplicated,
        note: it.note,
    }
}

/// Maps a fetch response to listings; unpriced or vanished results are dropped.
pub(crate) fn listings(body: &str, now: u64, rates: &HashMap<String, f64>) -> Result<Vec<Listing>, String> {
    let r: FetchResponse = serde_json::from_str(body).map_err(|e| format!("Unexpected fetch response: {e}"))?;
    Ok(r.result
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let price = f.listing.price?;
            let listed = unix(&f.listing.indexed).unwrap_or(now);
            Some(Listing {
                value_exalted: rates.get(&price.currency).map(|r| r * price.amount),
                amount: price.amount,
                currency: price.currency,
                account: f.listing.account.name,
                listed_secs_ago: now.saturating_sub(listed),
                item_level: f.item.ilvl.unwrap_or(0),
                item: Some(item(f.item)),
            })
        })
        .collect())
}

/// `2026-01-06T18:47:51Z` as unix seconds.
fn unix(s: &str) -> Option<u64> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let secs = n(11..13)? * 3600 + n(14..16)? * 60 + n(17..19)?;
    // Days from civil date (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    u64::try_from(days * 86_400 + secs).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trade_site_url() {
        assert_eq!(site_url("Fate of the Vaal", "abc123"), "https://www.pathofexile.com/trade2/search/poe2/Fate%20of%20the%20Vaal/abc123");
        assert_eq!(site_url("HC Fate of the Vaal (PL1)", "x"), "https://www.pathofexile.com/trade2/search/poe2/HC%20Fate%20of%20the%20Vaal%20%28PL1%29/x");
    }

    #[test]
    fn query_json() {
        let q = Query {
            base: Some("Rider Bow".into()),
            stats: vec![
                StatQuery { ids: vec!["explicit.a".into()], min: Some(51.3), max: None },
                StatQuery { ids: vec!["explicit.b".into(), "fractured.b".into()], min: Some(10.0), max: Some(20.0) },
                StatQuery { ids: vec!["explicit.c|2".into()], min: None, max: None },
            ],
            equipment: vec![("dps", Some(280.0), None), ("ar", Some(100.0), Some(200.0)), ("es", None, None)],
            ilvl_min: Some(80),
            corrupted: Some(false),
            non_unique: true,
            ..Default::default()
        };
        let want = json!({
            "query": {
                "status": { "option": "securable" },
                "type": "Rider Bow",
                "stats": [
                    { "type": "and", "filters": [{ "id": "explicit.a", "value": { "min": 51.3 } }, { "id": "explicit.c|2" }] },
                    { "type": "count", "value": { "min": 1 }, "filters": [
                        { "id": "explicit.b", "value": { "min": 10.0, "max": 20.0 } },
                        { "id": "fractured.b", "value": { "min": 10.0, "max": 20.0 } }
                    ] }
                ],
                "filters": {
                    "equipment_filters": { "filters": { "dps": { "min": 280.0 }, "ar": { "min": 100.0, "max": 200.0 } } },
                    "type_filters": { "filters": { "rarity": { "option": "nonunique" }, "ilvl": { "min": 80 } } },
                    "misc_filters": { "filters": { "corrupted": { "option": "false" }, "mirrored": { "option": "false" }, "sanctified": { "option": "false" } } }
                }
            },
            "sort": { "price": "asc" }
        });
        assert_eq!(q.to_json(), want);
    }

    #[test]
    fn parses_iso_time() {
        assert_eq!(unix("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix("2026-01-06T18:47:51Z"), Some(1_767_725_271));
        assert_eq!(unix("2024-02-29T12:00:00Z"), Some(1_709_208_000));
        assert_eq!(unix("bad"), None);
    }

    #[test]
    fn strips_markup() {
        assert_eq!(plain("Adds 14 to 26 [Physical|Physical] Damage"), "Adds 14 to 26 Physical Damage");
        assert_eq!(plain("[ShamanOnlyMods|Bonded]: 40% increased effect of [ArmourBreak|Fully Broken Armour]"), "Bonded: 40% increased effect of Fully Broken Armour");
        assert_eq!(plain("36% increased [Physical] Damage"), "36% increased Physical Damage");
    }

    #[test]
    fn maps_fetch_result() {
        let rates = HashMap::from([("divine".to_string(), 400.0)]);
        let now = 1_767_725_271 + 600;
        let rows = listings(include_str!("../tests/fetch.json"), now, &rates).unwrap();
        assert_eq!(rows.len(), 2, "the null result is dropped");

        let magic = &rows[0];
        assert_eq!((magic.amount, magic.currency.as_str()), (2.0, "regal"));
        assert_eq!(magic.value_exalted, None, "no rate for regal");
        assert_eq!(magic.account, "joukerone#4206");
        assert_eq!(magic.listed_secs_ago, 600);
        assert_eq!(magic.item_level, 50);
        let it = magic.item.as_ref().unwrap();
        assert_eq!((it.name.as_str(), it.type_line.as_str(), it.item_class.as_str()), ("", "Collector's Corsair Cap of Curvation", "Helmet"));
        assert_eq!(it.rarity, Rarity::Magic);
        assert_eq!(it.requirements, [("Level".to_string(), "45".to_string()), ("Dex".to_string(), "64".to_string())]);
        assert_eq!((it.properties[0].name.as_str(), it.properties[0].value.as_str()), ("Evasion Rating", "158"));
        let tiers: Vec<_> = it.mods.iter().map(|m| m.tier.as_deref()).collect();
        assert_eq!(tiers, [Some("P2"), Some("S3")]);
        assert_eq!(it.mods[0].text, "14% increased Rarity of Items found");
        assert_eq!(it.note.as_deref(), Some("~b/o 2 regal"));

        let rare = &rows[1];
        assert_eq!(rare.value_exalted, Some(1200.0));
        let it = rare.item.as_ref().unwrap();
        assert_eq!((it.name.as_str(), it.item_class.as_str()), ("Brood Pillar", "Quarterstaff"));
        let quality = &it.properties[0];
        assert_eq!((quality.name.as_str(), quality.value.as_str(), quality.augmented), ("Quality", "+20%", true));
        let kinds: Vec<_> = it.mods.iter().map(|m| m.kind).collect();
        assert_eq!(&kinds[..3], [ModKind::Rune, ModKind::Rune, ModKind::Explicit]);
        let tiers: Vec<_> = it.mods.iter().filter(|m| m.kind == ModKind::Explicit).map(|m| m.tier.clone().unwrap_or_default()).collect();
        assert_eq!(tiers, ["P2 + P5", "P6", "P5", "S4", "S4", "S4"]);
        assert_eq!(it.mods[0].tier, None, "rune hashes carry no tier");
    }

    fn response(status: u16, headers: &[(&str, &str)], body: &str) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        let mut b = ureq::http::Response::builder().status(status);
        for (k, v) in headers {
            b = b.header(*k, *v);
        }
        Ok(b.body(ureq::Body::builder().data(body)).unwrap())
    }

    #[test]
    fn honours_429_retry_after() {
        let mut p = Policy::default();
        let mut cookies = BTreeMap::new();
        let r = response(429, &[("Retry-After", "30"), ("Set-Cookie", "__cf_bm=abc; path=/; HttpOnly")], "");
        assert_eq!(finish(r, &mut p, &mut cookies), Err(TradeError::RateLimited(30)));
        assert!(p.wait(Instant::now()) > Duration::from_secs(28));
        assert_eq!(cookies.get("__cf_bm").map(String::as_str), Some("abc"));
    }

    #[test]
    fn adapts_policy_from_response() {
        let mut p = Policy::default();
        let mut cookies = BTreeMap::new();
        let h = [("X-Rate-Limit-Rules", "Ip"), ("X-Rate-Limit-Ip", "2:10:60"), ("X-Rate-Limit-Ip-State", "2:10:0")];
        assert_eq!(finish(response(200, &h, "{}"), &mut p, &mut cookies), Ok("{}".into()));
        let w = p.wait(Instant::now());
        assert!(w >= MAX_WAIT && w <= Duration::from_secs(12), "{w:?}");
        assert!(matches!(finish(response(400, &[], r#"{"error":{"message":"Unknown stat"}}"#), &mut p, &mut cookies), Err(TradeError::Failed(m)) if m.contains("Unknown stat")));
    }

    #[test]
    fn maps_errors() {
        assert_eq!(status_error(400, r#"{"error":{"code":2,"message":"Invalid query"}}"#), "Trade site rejected the search: Invalid query");
        assert!(status_error(403, "<html>").contains("refused"));
        assert!(status_error(502, "").contains("HTTP 502"));
    }
}
