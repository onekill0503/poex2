//! Parser for Path of Exile 2 item text (English) and matcher from modifier lines to trade stats.
//!
//! ```no_run
//! let data = poex2_parser::Data::load("data")?;
//! let item = poex2_parser::parse("Item Class: ...", &data)?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod data;
mod item;
mod parse;
mod stats;

pub use data::{Data, DataError, Item, Matcher, Ns, Stat, StatId};
pub use item::{
    Affix, MatchedStat, Mod, ModKind, ParsedItem, Properties, Rarity, Requirements, Roll,
    StackSize, UnknownLine,
};
pub use parse::{ParseError, parse};
