use crate::{Mod, ModList, num};
use serde::{Deserialize, Serialize};
use std::{cmp::Ordering, collections::BTreeSet, fmt};

/// Characters that carry meaning in the search syntax; never used in a literal fragment.
const SPECIAL: &str = ".*+?()[]{}^$|\\\"!#\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    Want,
    Avoid,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub mod_id: String,
    pub choice: Choice,
}

/// Require the first number of a mod or property to be at least `min`.
/// Always AND-ed with everything else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Threshold {
    pub mod_id: String,
    pub min: u32,
}

/// How wanted mods combine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// At least one wanted mod must be present (one `|` group).
    #[default]
    Any,
    /// Every wanted mod must be present (one block each).
    All,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Warning {
    /// The result is longer than the limit; nothing was truncated.
    TooLong {
        len: usize,
        limit: usize,
    },
    /// No fragment of this mod avoids matching other mods; the longest literal piece was used.
    Ambiguous(String),
    UnknownMod(String),
    /// A threshold was given for a mod without a number, or above 999.
    BadThreshold(String),
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Warning::TooLong { len, limit } => {
                write!(f, "search string is {len} characters, limit is {limit}")
            }
            Warning::Ambiguous(id) => write!(f, "'{id}' cannot be told apart from other mods"),
            Warning::UnknownMod(id) => write!(f, "unknown mod '{id}'"),
            Warning::BadThreshold(id) => write!(f, "threshold for '{id}' is not usable"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    /// Final string: blocks joined by a space.
    pub regex: String,
    pub blocks: Vec<String>,
    pub warnings: Vec<Warning>,
}

/// Maximum length of the in-game search box.
pub const MAX_LEN: usize = 250;

struct Cand {
    frag: String,
    matches: Vec<usize>,
}

fn cost(s: &str) -> usize {
    s.chars().count() + if s.contains(' ') { 2 } else { 0 }
}

fn better(a: &str, b: &str) -> Ordering {
    cost(a).cmp(&cost(b)).then_with(|| a.cmp(b))
}

/// Literal pieces of a template with their start offset (in chars).
fn segments(text: &str) -> Vec<(usize, Vec<char>)> {
    let mut out = vec![];
    let mut cur = vec![];
    let mut start = 0;
    for (i, c) in text.chars().enumerate() {
        if SPECIAL.contains(c) {
            if !cur.is_empty() {
                out.push((start, std::mem::take(&mut cur)));
            }
        } else {
            if cur.is_empty() {
                start = i;
            }
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push((start, cur));
    }
    out
}

/// Does the (possibly `^`/`$` anchored) fragment match the template?
fn hits(frag: &str, tpl: &str) -> bool {
    let (s, head) = frag.strip_prefix('^').map_or((frag, false), |r| (r, true));
    let (s, tail) = s.strip_suffix('$').map_or((s, false), |r| (r, true));
    match (head, tail) {
        (true, true) => tpl == s,
        (true, false) => tpl.starts_with(s),
        (false, true) => tpl.ends_with(s),
        _ => tpl.contains(s),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Num {
    No,
    Int,
    Decimal,
}

/// Fragments for template `i` that match nothing outside `allowed`. Plain substrings are
/// preferred; line-anchored ones (`^x`, `x$`) are only offered when no plain one is unique.
fn candidates(i: usize, tpls: &[String], allowed: &[bool], num: Num) -> Vec<Cand> {
    let chars: Vec<char> = tpls[i].chars().collect();
    let mut plain = BTreeSet::new();
    let mut anchored = BTreeSet::new();
    let mut add = |a: usize, b: usize| {
        let f: String = chars[a..b].iter().collect();
        if a == 0 {
            anchored.insert(format!("^{f}"));
        }
        if b == chars.len() {
            anchored.insert(format!("{f}$"));
        }
        plain.insert(f);
    };
    if num != Num::No {
        let Some(p) = chars.iter().position(|&c| c == '#') else {
            return vec![];
        };
        let ok = |c: char| !SPECIAL.contains(c);
        let mut lo = p;
        while lo > 0 && (ok(chars[lo - 1]) || (lo == p && chars[lo - 1] == '+')) {
            lo -= 1;
        }
        let mut hi = p + 1;
        while hi < chars.len() && ok(chars[hi]) {
            hi += 1;
        }
        // decimals need the sign pinned on the left; both need something on the right to end the number
        let last_a = if num == Num::Decimal && lo < p {
            p - 1
        } else {
            p
        };
        for a in lo..=last_a {
            for b in (if hi > p + 1 { p + 2 } else { p + 1 })..=hi {
                add(a, b);
            }
        }
    } else {
        for (off, seg) in segments(&tpls[i]) {
            for a in 0..seg.len() {
                for b in a + 1..=seg.len() {
                    add(off + a, off + b);
                }
            }
        }
    }
    let pick = |set: BTreeSet<String>| -> Vec<Cand> {
        set.into_iter()
            .filter_map(|frag| {
                let matches: Vec<usize> =
                    (0..tpls.len()).filter(|&j| hits(&frag, &tpls[j])).collect();
                matches
                    .iter()
                    .all(|&j| allowed[j])
                    .then_some(Cand { frag, matches })
            })
            .collect()
    };
    let c = pick(plain);
    if c.is_empty() { pick(anchored) } else { c }
}

fn fallback(text: &str) -> Option<String> {
    segments(text)
        .into_iter()
        .map(|(_, s)| s.into_iter().collect::<String>())
        .max_by_key(|s| s.chars().count())
}

/// Pick fragments so every target is matched and nothing outside `allowed` is.
fn cover(
    tpls: &[String],
    targets: &[usize],
    allowed: &[bool],
    warns: &mut Vec<Warning>,
    ids: &[&str],
) -> Vec<String> {
    let cands: Vec<(usize, Vec<Cand>)> = targets
        .iter()
        .map(|&t| (t, candidates(t, tpls, allowed, Num::No)))
        .collect();
    let mut left: BTreeSet<usize> = BTreeSet::new();
    let mut out = vec![];
    for (t, c) in &cands {
        if c.is_empty() {
            warns.push(Warning::Ambiguous(ids[*t].to_string()));
            out.extend(fallback(&tpls[*t]));
        } else {
            left.insert(*t);
        }
    }
    while !left.is_empty() {
        let mut best: Option<(usize, &Cand)> = None;
        for (t, cs) in &cands {
            if !left.contains(t) {
                continue;
            }
            for c in cs {
                let gain = c.matches.iter().filter(|j| left.contains(j)).count();
                let beats = match &best {
                    None => true,
                    Some((bg, b)) => {
                        let l = (cost(&c.frag) + 1) * bg;
                        let r = (cost(&b.frag) + 1) * gain;
                        l.cmp(&r).then_with(|| better(&c.frag, &b.frag)) == Ordering::Less
                    }
                };
                if beats {
                    best = Some((gain, c));
                }
            }
        }
        let (_, c) = best.expect("a candidate exists for every remaining target");
        for j in &c.matches {
            left.remove(j);
        }
        out.push(c.frag.clone());
    }
    out
}

fn quote_if_needed(s: String) -> String {
    if s.contains(' ') {
        format!("\"{s}\"")
    } else {
        s
    }
}

fn render_numeric(frag: &str, m: &Mod, min: u32) -> String {
    let head = if frag.starts_with('^') { "^" } else { "" };
    let tail = if frag.ends_with('$') { "$" } else { "" };
    let core = frag.trim_start_matches('^').trim_end_matches('$');
    let (left, right) = core.split_once('#').expect("numeric fragment has #");
    // `.` as the left wildcard is exact enough for integers; decimals need a real `+`
    let plus = if m.decimal { "[+]" } else { "." };
    let left = left
        .strip_suffix('+')
        .map_or(left.to_string(), |l| format!("{l}{plus}"));
    let (any, right) = if m.decimal {
        let mut it = right.chars();
        it.next();
        (
            "[0-9]",
            if right.is_empty() {
                String::new()
            } else {
                format!(".*{}", it.as_str())
            },
        )
    } else if right.is_empty() {
        ("[0-9]", String::new())
    } else {
        (".", right.to_string())
    };
    let n = num::at_least_with(min, any).expect("validated");
    // later numbers of the same line match anything
    format!("{head}{left}{n}{}{tail}", right.replace('#', ".*"))
}

/// Build the search string. See the crate docs for the rules.
pub fn generate(
    list: &ModList,
    selections: &[Selection],
    thresholds: &[Threshold],
    mode: Mode,
) -> Output {
    let mut out = Output::default();
    let tpls: Vec<String> = list.mods.iter().map(|m| m.text.to_lowercase()).collect();
    let ids: Vec<&str> = list.mods.iter().map(|m| m.id.as_str()).collect();
    let idx = |id: &str| list.mods.iter().position(|m| m.id == id);

    let mut wants = BTreeSet::new();
    let mut avoids = BTreeSet::new();
    let mut thr: Vec<(usize, u32)> = vec![];
    for t in thresholds {
        match idx(&t.mod_id) {
            None => out.warnings.push(Warning::UnknownMod(t.mod_id.clone())),
            Some(_) if t.min == 0 => {}
            Some(i) if t.min > num::MAX || !tpls[i].contains('#') => {
                out.warnings.push(Warning::BadThreshold(t.mod_id.clone()))
            }
            Some(i) => thr.push((i, t.min)),
        }
    }
    thr.sort();
    thr.dedup_by_key(|t| t.0);
    for s in selections {
        match idx(&s.mod_id) {
            None => out.warnings.push(Warning::UnknownMod(s.mod_id.clone())),
            Some(i) => {
                if s.choice == Choice::Want && !thr.iter().any(|t| t.0 == i) {
                    wants.insert(i);
                } else if s.choice == Choice::Avoid {
                    avoids.insert(i);
                }
            }
        }
    }
    wants.retain(|i| !avoids.contains(i));
    thr.retain(|t| !avoids.contains(&t.0));

    let n = tpls.len();
    let wants: Vec<usize> = wants.into_iter().collect();
    match mode {
        Mode::Any if !wants.is_empty() => {
            let mut allowed = vec![false; n];
            wants.iter().for_each(|&i| allowed[i] = true);
            let frags = cover(&tpls, &wants, &allowed, &mut out.warnings, &ids);
            out.blocks.push(quote_if_needed(frags.join("|")));
        }
        Mode::All => {
            for &w in &wants {
                let mut allowed = vec![false; n];
                allowed[w] = true;
                let frags = cover(&tpls, &[w], &allowed, &mut out.warnings, &ids);
                out.blocks.extend(frags.into_iter().map(quote_if_needed));
            }
        }
        Mode::Any => {}
    }
    for &(i, min) in &thr {
        let mut allowed = vec![false; n];
        allowed[i] = true;
        match candidates(
            i,
            &tpls,
            &allowed,
            if list.mods[i].decimal {
                Num::Decimal
            } else {
                Num::Int
            },
        )
        .into_iter()
        .min_by(|a, b| better(&a.frag, &b.frag))
        {
            Some(c) => {
                out.blocks
                    .push(quote_if_needed(render_numeric(&c.frag, &list.mods[i], min)))
            }
            None => out.warnings.push(Warning::Ambiguous(ids[i].to_string())),
        }
    }
    let avoids: Vec<usize> = avoids.into_iter().collect();
    if !avoids.is_empty() {
        let mut allowed = vec![false; n];
        avoids.iter().for_each(|&i| allowed[i] = true);
        let frags = cover(&tpls, &avoids, &allowed, &mut out.warnings, &ids);
        out.blocks.push(format!("\"!{}\"", frags.join("|")));
    }
    out.regex = out.blocks.join(" ");
    let len = out.regex.chars().count();
    if len > MAX_LEN {
        out.warnings.push(Warning::TooLong {
            len,
            limit: MAX_LEN,
        });
    }
    out
}
