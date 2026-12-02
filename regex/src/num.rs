//! Compact "number >= n" patterns for 1 to 3 digit integers.

/// Largest supported threshold.
pub const MAX: u32 = 999;

fn class_from(a: u8) -> String {
    match a {
        0 => ".".into(),
        9 => "9".into(),
        8 => "[89]".into(),
        _ => format!("[{a}-9]"),
    }
}

/// Pattern matching any integer (no leading zeros, up to 3 digits) that is at
/// least `n`. Returns `None` for `0` (everything matches) or values above [`MAX`].
pub fn at_least(n: u32) -> Option<String> {
    at_least_with(n, ".")
}

/// Like [`at_least`] with `any` standing for "any digit" (use `[0-9]` when nothing
/// pins the end of the number).
pub fn at_least_with(n: u32, any: &str) -> Option<String> {
    if n == 0 || n > MAX {
        return None;
    }
    let digits: Vec<u8> = n.to_string().bytes().map(|b| b - b'0').collect();
    let zeros = digits.iter().rev().take_while(|&&d| d == 0).count();
    let core = &digits[..digits.len() - zeros];
    let len = digits.len();
    let mut alts = Vec::new();
    for i in 0..core.len() {
        let last = i == core.len() - 1;
        let from = if last { core[i] } else { core[i] + 1 };
        if from > 9 {
            continue;
        }
        let mut s: String = core[..i].iter().map(|d| d.to_string()).collect();
        s += &class_from(from);
        s += &any.repeat(core.len() - 1 - i + zeros);
        alts.push(s);
    }
    for l in len + 1..=3 {
        alts.push(format!("[1-9]{}", any.repeat(l - 1)));
    }
    Some(if alts.len() == 1 {
        alts.remove(0)
    } else {
        format!("({})", alts.join("|"))
    })
}
