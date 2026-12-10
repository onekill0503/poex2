use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::Path;

use serde::Deserialize;

use crate::item::ModKind;

/// Namespace of a record in `items.ndjson`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Ns {
    #[serde(rename = "ITEM")]
    Item,
    #[serde(rename = "UNIQUE")]
    Unique,
    #[serde(rename = "GEM")]
    Gem,
    #[serde(other)]
    Other,
}

/// A base type, unique or gem.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub ns: Ns,
    pub name: Box<str>,
    pub ref_name: Box<str>,
    pub category: Option<Box<str>>,
    pub unique_base: Option<Box<str>>,
    pub trade_tag: Option<Box<str>>,
    pub icon: Option<Box<str>>,
    /// Inventory cells (w, h).
    pub size: Option<(u8, u8)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Matcher {
    pub text: Box<str>,
    pub advanced: Option<Box<str>>,
    pub negate: bool,
    pub value: Option<f64>,
}

type TradeIds = Vec<(Box<str>, Box<[Box<str>]>)>;

#[derive(Clone, Debug, PartialEq)]
pub struct Stat {
    pub ref_name: Box<str>,
    pub id: Option<Box<str>>,
    pub better: i8,
    pub dp: bool,
    pub inverted: bool,
    /// Trade searches it as `id|option`, the option being the matcher value.
    pub option: bool,
    /// Each line counts 1 on trade, so duplicates are searched with a min.
    pub count: bool,
    pub matchers: Vec<Matcher>,
    trade_ids: TradeIds,
}

impl Stat {
    /// Trade API stat IDs for a modifier kind, empty when the stat does not exist for it.
    pub fn trade_ids(&self, kind: ModKind) -> &[Box<str>] {
        self.trade_ids_by_key(kind.trade_key())
    }

    pub fn trade_ids_by_key(&self, key: &str) -> &[Box<str>] {
        self.trade_ids
            .iter()
            .find(|(k, _)| &**k == key)
            .map_or(&[], |(_, ids)| ids)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StatId(pub(crate) u32);

#[derive(Debug)]
pub enum DataError {
    Io(io::Error),
    Json {
        file: &'static str,
        line: usize,
        source: serde_json::Error,
    },
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DataError::Io(e) => write!(f, "cannot read data: {e}"),
            DataError::Json { file, line, source } => write!(f, "{file}:{line}: {source}"),
        }
    }
}

impl std::error::Error for DataError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            DataError::Io(e) => Some(e),
            DataError::Json { source, .. } => Some(source),
        }
    }
}

impl From<io::Error> for DataError {
    fn from(e: io::Error) -> Self {
        DataError::Io(e)
    }
}

#[derive(Deserialize)]
struct RawItem {
    namespace: Ns,
    name: Option<String>,
    #[serde(rename = "refName")]
    ref_name: Option<String>,
    craftable: Option<RawCraftable>,
    unique: Option<RawUnique>,
    #[serde(rename = "tradeTag")]
    trade_tag: Option<String>,
    icon: Option<String>,
    w: Option<u8>,
    h: Option<u8>,
}

#[derive(Deserialize)]
struct RawCraftable {
    category: String,
}

#[derive(Deserialize)]
struct RawUnique {
    base: String,
}

#[derive(Deserialize)]
struct RawStat {
    #[serde(rename = "ref")]
    ref_name: String,
    id: Option<String>,
    better: i8,
    #[serde(default)]
    dp: bool,
    matchers: Vec<RawMatcher>,
    trade: RawTrade,
}

#[derive(Deserialize)]
struct RawMatcher {
    string: String,
    advanced: Option<String>,
    #[serde(default)]
    negate: bool,
    value: Option<f64>,
}

#[derive(Deserialize)]
struct RawTrade {
    ids: Option<HashMap<String, Vec<String>>>,
    #[serde(default)]
    inverted: bool,
    #[serde(default)]
    option: bool,
    #[serde(default)]
    count: bool,
}

/// Items and stats loaded from `items.ndjson` and `stats.ndjson`.
///
/// Only the fields the parser needs are kept; the raw files are streamed line by line.
pub struct Data {
    items: Vec<Item>,
    items_by_name: [HashMap<Box<str>, Vec<u32>>; 3],
    stats: Vec<Stat>,
    stat_by_text: HashMap<Box<str>, (u32, u32)>,
}

impl Data {
    /// Loads `items.ndjson` and `stats.ndjson` from `dir`.
    pub fn load(dir: impl AsRef<Path>) -> Result<Data, DataError> {
        let dir = dir.as_ref();
        let items = BufReader::new(File::open(dir.join("items.ndjson"))?);
        let stats = BufReader::new(File::open(dir.join("stats.ndjson"))?);
        Data::from_readers(items, stats)
    }

    pub fn from_readers(items: impl BufRead, stats: impl BufRead) -> Result<Data, DataError> {
        let mut data = Data {
            items: Vec::new(),
            items_by_name: Default::default(),
            stats: Vec::new(),
            stat_by_text: HashMap::new(),
        };
        for (n, line) in items.lines().enumerate() {
            let line = line?;
            if line.is_empty() {
                continue;
            }
            let raw: RawItem = serde_json::from_str(&line).map_err(|source| DataError::Json {
                file: "items.ndjson",
                line: n + 1,
                source,
            })?;
            data.add_item(raw);
        }
        for (n, line) in stats.lines().enumerate() {
            let line = line?;
            if line.is_empty() {
                continue;
            }
            let raw: RawStat = serde_json::from_str(&line).map_err(|source| DataError::Json {
                file: "stats.ndjson",
                line: n + 1,
                source,
            })?;
            data.add_stat(raw);
        }
        data.items.shrink_to_fit();
        data.stats.shrink_to_fit();
        Ok(data)
    }

    fn add_item(&mut self, raw: RawItem) {
        let (Some(name), Some(slot)) = (raw.name, ns_slot(raw.namespace)) else {
            return;
        };
        let ref_name = raw.ref_name.unwrap_or_else(|| name.clone());
        let idx = self.items.len() as u32;
        let map = &mut self.items_by_name[slot];
        map.entry(name.as_str().into()).or_default().push(idx);
        if ref_name != name {
            map.entry(ref_name.as_str().into()).or_default().push(idx);
        }
        self.items.push(Item {
            ns: raw.namespace,
            name: name.into(),
            ref_name: ref_name.into(),
            category: raw.craftable.map(|c| c.category.into()),
            unique_base: raw.unique.map(|u| u.base.into()),
            trade_tag: raw.trade_tag.map(Into::into),
            icon: raw.icon.map(Into::into),
            size: raw.w.zip(raw.h),
        });
    }

    fn add_stat(&mut self, raw: RawStat) {
        let idx = self.stats.len() as u32;
        let mut matchers = Vec::with_capacity(raw.matchers.len());
        for (m, raw_m) in raw.matchers.into_iter().enumerate() {
            let index = &mut self.stat_by_text;
            index
                .entry(raw_m.string.as_str().into())
                .or_insert((idx, m as u32));
            if let Some(adv) = &raw_m.advanced {
                index.entry(adv.as_str().into()).or_insert((idx, m as u32));
            }
            matchers.push(Matcher {
                text: raw_m.string.into(),
                advanced: raw_m.advanced.map(Into::into),
                negate: raw_m.negate,
                value: raw_m.value,
            });
        }
        let mut trade_ids: Vec<_> = raw
            .trade
            .ids
            .unwrap_or_default()
            .into_iter()
            .map(|(k, v)| (k.into(), v.into_iter().map(Into::into).collect()))
            .collect();
        trade_ids.sort_by(|a: &(Box<str>, _), b| a.0.cmp(&b.0));
        self.stats.push(Stat {
            ref_name: raw.ref_name.into(),
            id: raw.id.map(Into::into),
            better: raw.better,
            dp: raw.dp,
            inverted: raw.trade.inverted,
            option: raw.trade.option,
            count: raw.trade.count,
            matchers,
            trade_ids,
        });
    }

    /// Records with this display or reference name in a namespace. Uniques may have several
    /// (one per base type); base types and gems have one.
    pub fn items(&self, ns: Ns, name: &str) -> impl Iterator<Item = &Item> {
        let idxs: &[u32] = ns_slot(ns)
            .and_then(|s| self.items_by_name[s].get(name))
            .map_or(&[], Vec::as_slice);
        idxs.iter().map(|&i| &self.items[i as usize])
    }

    pub fn item(&self, ns: Ns, name: &str) -> Option<&Item> {
        self.items(ns, name).next()
    }

    /// Every record in a namespace.
    pub fn all(&self, ns: Ns) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(move |i| i.ns == ns)
    }

    pub fn stat(&self, id: StatId) -> &Stat {
        &self.stats[id.0 as usize]
    }

    /// Looks up a stat by an exact matcher string (placeholders written as `#`).
    /// Returns the stat and the index of the matching entry in its `matchers`.
    pub fn stat_by_text(&self, text: &str) -> Option<(StatId, usize)> {
        let &(s, m) = self.stat_by_text.get(text)?;
        Some((StatId(s), m as usize))
    }

    pub fn stat_by_ref(&self, ref_name: &str) -> Option<StatId> {
        self.stats
            .iter()
            .position(|s| &*s.ref_name == ref_name)
            .map(|i| StatId(i as u32))
    }

    pub fn stat_count(&self) -> usize {
        self.stats.len()
    }

    pub fn item_count(&self) -> usize {
        self.items.len()
    }
}

fn ns_slot(ns: Ns) -> Option<usize> {
    match ns {
        Ns::Item => Some(0),
        Ns::Unique => Some(1),
        Ns::Gem => Some(2),
        Ns::Other => None,
    }
}
