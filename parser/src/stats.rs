//! Matches modifier lines to stats: numbers become `#` placeholders and the result is looked
//! up in the stat index. Placeholders are tried from most literal to fully generic so that
//! texts such as "Loads an additional bolt" or "Allocates Void" win over their `#` forms.

use crate::data::{Data, Stat, StatId};
use crate::item::{MatchedStat, ModKind, Roll};

const UNSCALABLE: &str = " \u{2014} Unscalable Value";
const GRANTS_SKILL: &str = "Grants Skill: ";

#[derive(Clone, Debug, PartialEq)]
struct Num {
    roll: f64,
    text: String,
    decimal: bool,
    bounds: Option<(f64, f64)>,
}

fn js_number(s: &str) -> Option<f64> {
    let s = s.trim();
    let starts_numeric =
        s.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '+' | '-' | '.'));
    starts_numeric
        .then(|| s.parse::<f64>().ok())
        .flatten()
        .filter(|n| n.is_finite())
}

/// Parses `(min-max)` or `(min)` at `k`; returns the texts and the index after `)`.
fn scan_paren(c: &[char], k: usize) -> Option<(String, Option<String>, usize)> {
    if c.get(k) != Some(&'(') || c.get(k + 1).is_none_or(|&ch| ch == '\n') {
        return None;
    }
    let mut m = k + 2;
    while m < c.len() && c[m] != ')' && c[m] != '-' {
        m += 1;
    }
    let min: String = c[k + 1..m].iter().collect();
    match c.get(m) {
        Some('-') => {
            let mut e = m + 1;
            while e < c.len() && c[e] != ')' {
                e += 1;
            }
            (e > m + 1 && c.get(e) == Some(&')'))
                .then(|| (min, Some(c[m + 1..e].iter().collect()), e + 1))
        }
        Some(')') => Some((min, None, m + 1)),
        _ => None,
    }
}

/// Number with optional sign and decimals, optionally followed by its advanced range.
fn scan_number(c: &[char], i: usize) -> Option<(usize, Num, Option<String>)> {
    if i > 0 && (c[i - 1].is_ascii_digit() || c[i - 1] == ')') {
        return None;
    }
    let mut j = i;
    if matches!(c[j], '+' | '-') {
        j += 1;
    }
    let digits = j;
    while j < c.len() && c[j].is_ascii_digit() {
        j += 1;
    }
    if j == digits {
        return None;
    }
    if c.get(j) == Some(&'.') && c.get(j + 1).is_some_and(char::is_ascii_digit) {
        j += 1;
        while j < c.len() && c[j].is_ascii_digit() {
            j += 1;
        }
    }
    let text: String = c[i..j].iter().collect();
    let roll = js_number(&text)?;
    let Some((min, max, end)) = scan_paren(c, j) else {
        let decimal = text.contains('.');
        return Some((
            j,
            Num {
                roll,
                text,
                decimal,
                bounds: None,
            },
            None,
        ));
    };
    let max = max.unwrap_or_else(|| min.clone());
    let decimal = [&text, &min, &max].iter().any(|s| s.contains('.'));
    let bounds = js_number(&min).zip(js_number(&max));
    // Unparsable bounds stay in the text so the line still matches literally.
    let leftover = bounds.is_none().then(|| format!("#({min}-{max})"));
    Some((
        end,
        Num {
            roll,
            text,
            decimal,
            bounds,
        },
        leftover,
    ))
}

/// Replaces every number (with its range) by `#`.
fn tokenize(text: &str) -> (String, Vec<Num>) {
    let chars: Vec<char> = text.replace("()", "").chars().collect();
    let mut out = String::with_capacity(chars.len());
    let mut nums = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        match scan_number(&chars, i) {
            Some((end, num, leftover)) => {
                out.push_str(leftover.as_deref().unwrap_or("#"));
                nums.push(num);
                i = end;
            }
            None => {
                out.push(chars[i]);
                i += 1;
            }
        }
    }
    (out, nums)
}

/// Subsets of `0..n` (numbers kept literal), largest first, as the matcher tries them.
fn literal_sets(n: usize) -> Vec<Vec<usize>> {
    let mut sets: Vec<Vec<usize>> = (0..1u32 << n)
        .map(|mask| (0..n).filter(|i| mask >> i & 1 == 1).collect())
        .collect();
    sets.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| b.cmp(a)));
    sets
}

/// Candidate match strings with the numbers left as values for each.
fn candidates(text: &str) -> Vec<(String, Vec<Num>)> {
    let (generic, nums) = tokenize(text);
    let mut out = Vec::new();
    if nums.len() <= 4 {
        for literal in literal_sets(nums.len()) {
            let mut idx = 0;
            let candidate: String = generic
                .chars()
                .map(|ch| {
                    if ch != '#' {
                        return ch.to_string();
                    }
                    idx += 1;
                    match literal.contains(&(idx - 1)) {
                        true => nums[idx - 1].text.clone(),
                        false => "#".into(),
                    }
                })
                .collect();
            let values = nums
                .iter()
                .enumerate()
                .filter(|(i, _)| !literal.contains(i))
                .map(|(_, n)| n.clone())
                .collect();
            out.push((candidate, values));
        }
    }
    out.push((text.to_string(), Vec::new()));
    out
}

fn average(values: &[f64]) -> f64 {
    match values {
        [a, b, c, d] => (a + b + c + d) / 4.0,
        [a, b] => (a + b) / 2.0,
        _ => values.first().copied().unwrap_or_default(),
    }
}

fn build_roll(stat: &Stat, matcher: usize, mut nums: Vec<Num>, unscalable: bool) -> Option<Roll> {
    let matcher = &stat.matchers[matcher];
    if matcher.negate {
        for n in &mut nums {
            n.roll = -n.roll;
            n.bounds = n.bounds.map(|(min, max)| (-min, -max));
        }
    }
    let mut legacy = false;
    for n in &mut nums {
        let Some((mut min, mut max)) = n.bounds else {
            continue;
        };
        if min > max {
            (min, max) = (max, min);
        }
        if n.roll > max {
            max = n.roll;
            legacy = true;
        }
        if n.roll < min {
            min = n.roll;
            legacy = true;
        }
        n.bounds = Some((min, max));
    }
    let option = matcher.value;
    if nums.is_empty() {
        let v = option.filter(|v| *v != 0.0)?;
        nums.push(Num {
            roll: v,
            text: String::new(),
            decimal: false,
            bounds: Some((v, v)),
        });
    }
    let pick = |f: fn(&Num) -> f64| average(&nums.iter().map(f).collect::<Vec<_>>());
    Some(Roll {
        value: pick(|n| n.roll),
        min: pick(|n| n.bounds.map_or(n.roll, |b| b.0)),
        max: pick(|n| n.bounds.map_or(n.roll, |b| b.1)),
        values: nums.iter().map(|n| n.roll).collect(),
        dp: stat.dp || nums.iter().any(|n| n.decimal),
        unscalable,
        legacy,
        option,
    })
}

/// Matches one stat string; multi-line stats are joined with `\n`.
fn match_text(data: &Data, text: &str, kind: ModKind, unscalable: bool) -> Option<MatchedStat> {
    let mut backup: Option<(StatId, usize, Vec<Num>)> = None;
    for (candidate, nums) in candidates(text) {
        let Some((id, matcher)) = data.stat_by_text(&candidate) else {
            continue;
        };
        let stat = data.stat(id);
        let known = !stat.trade_ids(kind).is_empty() || stat.ref_name.starts_with(GRANTS_SKILL);
        if known {
            let roll = build_roll(stat, matcher, nums, unscalable);
            return Some(MatchedStat {
                stat: id,
                matcher,
                roll,
                text: text.to_string(),
            });
        }
        backup.get_or_insert((id, matcher, nums));
    }
    let (id, matcher, nums) = backup?;
    let roll = build_roll(data.stat(id), matcher, nums, unscalable);
    Some(MatchedStat {
        stat: id,
        matcher,
        roll,
        text: text.to_string(),
    })
}

fn opens_reminder(line: &str) -> bool {
    line.trim_start().starts_with(['(', '\u{ff08}'])
}

fn closes_reminder(line: &str) -> bool {
    line.trim_end().ends_with([')', '\u{ff09}'])
}

impl Data {
    /// Matches a modifier's text lines to stats. A stat may span several lines, so growing
    /// windows of lines are tried. Parenthesised reminder text is skipped. Returns the
    /// matched stats and the lines that matched nothing.
    pub fn match_stats<S: AsRef<str>>(
        &self,
        lines: &[S],
        kind: ModKind,
    ) -> (Vec<MatchedStat>, Vec<String>) {
        let mut matched = Vec::new();
        let mut unknown = Vec::new();
        let mut reminder = false;
        let mut start = 0;
        while start < lines.len() {
            let line = lines[start].as_ref();
            reminder |= opens_reminder(line);
            if reminder {
                reminder = !closes_reminder(line);
                start += 1;
                continue;
            }
            let found = (start..lines.len()).find_map(|end| {
                let joined = lines[start..=end]
                    .iter()
                    .map(AsRef::as_ref)
                    .collect::<Vec<_>>()
                    .join("\n");
                let (text, unscalable) = match joined.strip_suffix(UNSCALABLE) {
                    Some(t) => (t, true),
                    None => (joined.as_str(), false),
                };
                match_text(self, text, kind, unscalable).map(|m| (end, m))
            });
            match found {
                Some((end, m)) => {
                    matched.push(m);
                    start = end + 1;
                }
                None => {
                    unknown.push(line.to_string());
                    start += 1;
                }
            }
        }
        unknown.retain(|l| !l.is_empty());
        (matched, unknown)
    }

    /// Matches a single stat line.
    pub fn match_stat(&self, line: &str, kind: ModKind) -> Option<MatchedStat> {
        let (mut stats, _) = self.match_stats(&[line], kind);
        stats.pop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_ranges() {
        let (s, nums) = tokenize("Adds 5(1-5) to 82(62-89) Lightning Damage");
        assert_eq!(s, "Adds # to # Lightning Damage");
        assert_eq!(nums[1].roll, 82.0);
        assert_eq!(nums[1].bounds, Some((62.0, 89.0)));
    }

    #[test]
    fn tokenizes_signs_decimals_and_swapped_bounds() {
        let (s, nums) = tokenize("+3.45(3.11-3.8)% to Critical Hit Chance");
        assert_eq!(s, "#% to Critical Hit Chance");
        assert!(nums[0].decimal);
        let (_, nums) = tokenize("48(50-46)% reduced Duration");
        assert_eq!(nums[0].bounds, Some((50.0, 46.0)));
    }

    #[test]
    fn single_bound_is_exact() {
        let (s, nums) = tokenize("17(17) uses remaining");
        assert_eq!(s, "# uses remaining");
        assert_eq!(nums[0].bounds, Some((17.0, 17.0)));
    }

    #[test]
    fn literal_sets_order() {
        assert_eq!(literal_sets(2), vec![vec![0, 1], vec![1], vec![0], vec![]]);
        assert_eq!(literal_sets(0), vec![Vec::<usize>::new()]);
    }

    #[test]
    fn candidates_start_literal() {
        let c = candidates("Adds 5 to 10 Fire Damage");
        assert_eq!(c[0].0, "Adds 5 to 10 Fire Damage");
        assert_eq!(c[3].0, "Adds # to # Fire Damage");
        assert_eq!(c[3].1.len(), 2);
        assert_eq!(c.last().unwrap().0, "Adds 5 to 10 Fire Damage");
    }
}
