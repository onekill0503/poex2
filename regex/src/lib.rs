//! Search-string generator for the Path of Exile 2 stash and vendor search box.
//!
//! Supported search syntax (what the generator emits and what the test matcher implements):
//! matching is case-insensitive and unanchored on the item text; space-separated blocks are
//! AND-ed; `"..."` groups text containing spaces; `|` alternates; a leading `!` inside a quoted
//! block negates the whole block (`"!a|b"` means neither `a` nor `b`); `.` is any character,
//! `[a-z]` a class, `(a|b)` a group. The whole string is limited to 250 characters
//! ([`MAX_LEN`]); longer results are returned with [`Warning::TooLong`], never truncated.
//!
//! Wants are matched with the shortest fragment unique to the wanted mods within the category.
//! Avoided mods are merged into one `"!a|b|c"` block. Thresholds ("first number >= min") become
//! their own AND-ed blocks, e.g. `m quantity: .([4-9].|[1-9]..)%`.
//!
//! ```
//! use poex2_regex::*;
//!
//! let list = ModList::builtin(Category::Waystone);
//! let out = generate(
//!     &list,
//!     &[Selection { mod_id: "monsters_are_armoured".into(), choice: Choice::Avoid }],
//!     &[Threshold { mod_id: "item_quantity".into(), min: 70 }],
//!     Mode::All,
//! );
//! assert!(out.warnings.is_empty());
//! println!("{}", out.regex);
//! ```
//!
//! Mod lists live in `data/*.json` and can be replaced at run time with [`ModList::load`].

mod data;
mod generator;
pub mod num;
mod preset;

pub use data::{Category, Kind, Mod, ModList};
pub use generator::{Choice, MAX_LEN, Mode, Output, Selection, Threshold, Warning, generate};
pub use preset::{Preset, PresetError, Presets, default_path};
