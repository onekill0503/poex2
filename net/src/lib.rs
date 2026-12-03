//! Blocking network clients for PoEx2: the PoEx2 Price Service and the trade site.
//! Each runs on plain threads; no async runtime.
mod limit;
mod prices;
mod trade;

use poex2_parser::{ModKind, Rarity};
use std::time::Duration;

pub use prices::{Prices, fetch_leagues, Status, should_download};
pub use trade::{Query, StatQuery, Trade, TradeError};

/// `poex2/<version> (contact: <contact>)`, sent to every server.
pub fn user_agent(version: &str, contact: &str) -> String {
    format!("poex2/{version} (contact: {contact})")
}

fn agent(user_agent: &str) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent(user_agent)
        .build()
        .into()
}

/// Percent-encodes one URL path segment, e.g. a league name with spaces.
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[derive(Clone, Debug)]
pub struct Listing {
    pub amount: f64,
    pub currency: String,
    pub account: String,
    pub listed_secs_ago: u64,
    pub item_level: u32,
    /// Price converted to exalted; `None` when the snapshot has no rate for the currency.
    pub value_exalted: Option<f64>,
    /// Full details of the listed item, shown on hover.
    pub item: Option<ListedItem>,
}

/// A listed item as the trade fetch endpoint describes it (`result[].item`), reduced to what
/// the hover card draws.
#[derive(Clone, Debug)]
pub struct ListedItem {
    /// `name`; empty for items without one (then `type_line` is the title).
    pub name: String,
    /// `typeLine` / `baseType`.
    pub type_line: String,
    /// Item class, e.g. "Bows".
    pub item_class: String,
    /// From `rarity` / `frameType`.
    pub rarity: Rarity,
    pub item_level: Option<u32>,
    /// `requirements[]` as (name, value), e.g. ("Level", "54"), ("Int", "77").
    pub requirements: Vec<(String, String)>,
    /// `properties[]`: name and first value; `augmented` when the value type is 1.
    pub properties: Vec<ListedProperty>,
    /// `enchantMods`, `runeMods`, `implicitMods`, then `fracturedMods`, `explicitMods`,
    /// `desecratedMods`, `craftedMods`, in display order. Tiers come from
    /// `extended.mods` matched through `extended.hashes`.
    pub mods: Vec<ListedMod>,
    pub corrupted: bool,
    pub unidentified: bool,
    pub mirrored: bool,
    /// The seller's price note, e.g. "~price 6 exalted".
    pub note: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ListedProperty {
    pub name: String,
    pub value: String,
    pub augmented: bool,
}

#[derive(Clone, Debug)]
pub struct ListedMod {
    pub kind: ModKind,
    /// e.g. "P1" (prefix tier 1) or "S3" (suffix tier 3).
    pub tier: Option<String>,
    pub text: String,
}

#[cfg(test)]
mod tests {
    #[test]
    fn encodes_league() {
        assert_eq!(super::encode("Fate of the Vaal"), "Fate%20of%20the%20Vaal");
        assert_eq!(super::encode("Standard"), "Standard");
    }
}
