//! Ritual Favours: items in the reward grid are identified by matching their art against priced icons.
use crate::screen::{self, Hit, OcrLine, normalise};
use eframe::egui::{Pos2, Rect, pos2, vec2};
use poex2_parser::{Data, Ns};
use poex2_types::{Kind, PriceSnapshot};
use std::sync::{Arc, Mutex, OnceLock, Weak};

/// On hold: recognised nothing in game yet.
pub const ENABLED: bool = true;

/// One BGRA capture of the client area, top-down.
pub struct Shot {
    pub w: usize,
    pub h: usize,
    pub bgra: Vec<u8>,
}

const COLS: usize = 12;
const ROWS: usize = 10;
const S: usize = 8;
/// Only same-size art is compared per footprint. On a blurry video frame real omens scored
/// 0.79-0.86, best wrong guess 0.74.
const MATCH: f32 = 0.78;
/// Grey or socketed uniques score lower (0.70-0.73 on a 1080p capture) but far ahead of any other
/// name (0.28+ apart; a thin staff 0.16 ahead of another staff); wrong guesses there topped out at 0.58.
const NEAR: f32 = 0.62;
const MARGIN: f32 = 0.15;

fn score((shape, colour): (f32, f32)) -> f32 {
    shape - colour / 400.0
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub origin: Pos2,
    pub cell: f32,
}

impl Grid {
    fn rect(&self, c: usize, r: usize, w: usize, h: usize) -> Rect {
        Rect::from_min_size(self.origin + vec2(c as f32, r as f32) * self.cell, vec2(w as f32, h as f32) * self.cell)
    }
}

pub fn locate(lines: &[OcrLine], shot: &Shot) -> Option<Grid> {
    // Topmost: "Offer tribute to the King" sits below the grid.
    let title = lines
        .iter()
        .filter(|l| ["favour", "tribute"].iter().any(|w| normalise(&l.text).contains(&normalise(w))))
        .min_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))?;
    frame(shot).or_else(|| under(shot, title.rect))
}

/// Without the red frame: the grid is centred below the title, its drawn lines brighter than the
/// middles of its cells.
fn under(shot: &Shot, title: Rect) -> Option<Grid> {
    let lum = |x: f32, y: f32| shot.px(x.round() as isize, y.round() as isize).map_or(0.0, |p| p.iter().sum::<f32>());
    // Lines minus cell middles along one row of pixels.
    let contrast = |x0: f32, cell: f32, y: f32| {
        (0..=COLS).map(|k| lum(x0 + k as f32 * cell, y)).sum::<f32>() / (COLS + 1) as f32 - (0..COLS).map(|k| lum(x0 + (k as f32 + 0.5) * cell, y)).sum::<f32>() / COLS as f32
    };
    let top = title.bottom();
    let mut best = (0.0, 0.0, 0.0);
    for cell in (shot.h as i32 * 4 / 40..=shot.h as i32 * 4 / 12).map(|c| c as f32 / 4.0) {
        let reach = (cell / 4.0) as i32;
        for dx in -reach..=reach {
            let x0 = title.center().x - cell * COLS as f32 / 2.0 + dx as f32;
            let v = (0..40).map(|i| contrast(x0, cell, top + (i as f32 + 0.5) * cell * ROWS as f32 / 40.0)).sum::<f32>() / 40.0;
            if v > best.0 {
                best = (v, x0, cell);
            }
        }
    }
    let (v, x0, cell) = best;
    // The grid's rows are where its column lines show.
    let along: Vec<f32> = (0..(cell * 14.0) as usize).map(|d| contrast(x0, cell, top + d as f32)).collect();
    let span = (cell * ROWS as f32) as usize;
    let y0 = top + (0..along.len() - span).max_by(|a, b| along[*a..*a + span].iter().sum::<f32>().total_cmp(&along[*b..*b + span].iter().sum::<f32>()))? as f32;
    (v > 20.0).then(|| refine(shot, Grid { origin: pos2(x0, y0), cell }))
}

/// Snaps the grid onto its inner drawn lines, which are brighter than empty cells. The outer
/// ones are skipped: they touch the frame.
fn refine(shot: &Shot, g: Grid) -> Grid {
    let lum = |x: f32, y: f32| shot.px(x.round() as isize, y.round() as isize).map_or(0.0, |p| p.iter().sum::<f32>());
    let (y0, y1) = (g.origin.y, g.origin.y + ROWS as f32 * g.cell);
    let cols =
        |x0: f32, cell: f32| (1..COLS).map(|k| (0..ROWS * 4).map(|i| lum(x0 + k as f32 * cell, y0 + (i as f32 + 0.5) * (y1 - y0) / (ROWS * 4) as f32)).sum::<f32>()).sum::<f32>();
    let reach = (g.cell / 4.0) as i32;
    let mut best = (f32::MIN, g.origin.x, g.cell);
    for dc in -15..=15 {
        let cell = g.cell + dc as f32 * 0.1;
        for dx in -reach..=reach {
            let v = cols(g.origin.x + dx as f32, cell);
            if v > best.0 {
                best = (v, g.origin.x + dx as f32, cell);
            }
        }
    }
    let (_, x0, cell) = best;
    let rows = |y0: f32| (1..ROWS).map(|k| (0..COLS * 4).map(|i| lum(x0 + (i as f32 + 0.5) * cell / 4.0, y0 + k as f32 * cell)).sum::<f32>()).sum::<f32>();
    let y = (-reach..=reach).map(|d| g.origin.y + d as f32).max_by(|a, b| rows(*a).total_cmp(&rows(*b))).unwrap_or(g.origin.y);
    Grid { origin: pos2(x0, y), cell }
}

fn is_red([r, g, b]: [f32; 3]) -> bool {
    r > 100.0 && r > 2.0 * g && r > b + 25.0
}

/// The grid sits in a crimson frame drawn only in Favours mode; its left and right sides are the
/// two strongest red columns, its top where they start.
pub fn frame(shot: &Shot) -> Option<Grid> {
    let counts: Vec<usize> = (0..shot.w).map(|x| (0..shot.h).filter(|&y| shot.px(x as isize, y as isize).is_some_and(is_red)).count()).collect();
    let max = *counts.iter().max()?;
    if max < shot.h / 5 {
        return None;
    }
    let mut bands: Vec<(usize, usize, usize)> = Vec::new();
    for (x, &n) in counts.iter().enumerate().filter(|(_, n)| **n * 2 >= max) {
        match bands.last_mut() {
            Some(b) if b.1 + 1 == x => (b.1, b.2) = (x, b.2.max(n)),
            _ => bands.push((x, x, n)),
        }
    }
    bands.sort_by_key(|b| std::cmp::Reverse(b.2));
    let (mut a, mut b) = (*bands.first()?, *bands.get(1)?);
    if a.0 > b.0 {
        std::mem::swap(&mut a, &mut b);
    }
    let (left, right) = (a.1 as f32 + 1.0, b.0 as f32);
    if right - left < shot.w as f32 / 6.0 {
        return None;
    }
    // Start of each column's longest red run: buttons above are red too.
    let run_start = |x: usize| {
        let (mut best, mut start, mut last) = ((0, 0), None, 0);
        for y in (0..shot.h).filter(|&y| shot.px(x as isize, y as isize).is_some_and(is_red)) {
            let s = match start {
                Some(s) if y <= last + 6 => s,
                _ => y,
            };
            (start, last) = (Some(s), y);
            if y - s > best.1 - best.0 {
                best = (s, y);
            }
        }
        best.0
    };
    let top = (a.0..=a.1).chain(b.0..=b.1).map(run_start).min()? as f32;
    Some(refine(shot, Grid { origin: pos2(left, top), cell: (right - left) / COLS as f32 }))
}

impl Shot {
    fn px(&self, x: isize, y: isize) -> Option<[f32; 3]> {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return None;
        }
        let i = (y as usize * self.w + x as usize) * 4;
        let p = &self.bgra[i..i + 3];
        Some([p[2] as f32, p[1] as f32, p[0] as f32])
    }

    fn thumb(&self, r: Rect, w: usize, h: usize) -> Vec<[f32; 4]> {
        sample(w, h, r, |x, y| self.px(x, y).map(|[r, g, b]| [r, g, b, 1.0]))
    }
}

fn sample(w: usize, h: usize, r: Rect, px: impl Fn(isize, isize) -> Option<[f32; 4]>) -> Vec<[f32; 4]> {
    let (sx, sy) = (r.width() / w as f32, r.height() / h as f32);
    let mut out = Vec::with_capacity(w * h);
    for j in 0..h {
        for i in 0..w {
            let (x0, y0) = (r.left() + i as f32 * sx, r.top() + j as f32 * sy);
            let (mut acc, mut n) = ([0.0f32; 4], 0.0f32);
            for y in y0.round() as isize..((y0 + sy).round() as isize).max(y0.round() as isize + 1) {
                for x in x0.round() as isize..((x0 + sx).round() as isize).max(x0.round() as isize + 1) {
                    if let Some([r, g, b, a]) = px(x, y) {
                        // Weighted by coverage so transparent edges don't darken it.
                        acc = [acc[0] + r * a, acc[1] + g * a, acc[2] + b * a, acc[3] + a];
                        n += 1.0;
                    }
                }
            }
            out.push(if acc[3] > 0.0 { [acc[0] / acc[3], acc[1] / acc[3], acc[2] / acc[3], acc[3] / n.max(1.0)] } else { [0.0; 4] });
        }
    }
    out
}

pub struct Art {
    pub name: String,
    /// Base type of a unique from the item data (art not from the price snapshot).
    pub base: Option<String>,
    pub w: usize,
    pub h: usize,
    px: Vec<[f32; 4]>,
}

impl Art {
    /// Uniques take one cell per 47 icon pixels, other items one.
    pub fn new(name: &str, unique: bool, size: [usize; 2], rgba: &[u8]) -> Option<Self> {
        let [iw, ih] = size;
        let (w, h) = if unique {
            (((iw as f32 / 47.0).round() as usize).max(1), ((ih as f32 / 47.0).round() as usize).max(1))
        } else {
            let m = iw.min(ih).max(1);
            ((iw as f32 / m as f32).round() as usize, (ih as f32 / m as f32).round() as usize)
        };
        if w > 2 || h > 4 || rgba.len() < iw * ih * 4 {
            return None;
        }
        let r = Rect::from_min_size(Pos2::ZERO, vec2(iw as f32, ih as f32));
        let px = sample(w * S, h * S, r, |x, y| {
            if x < 0 || y < 0 || x as usize >= iw || y as usize >= ih {
                return None;
            }
            let p = &rgba[(y as usize * iw + x as usize) * 4..][..4];
            Some([p[0] as f32, p[1] as f32, p[2] as f32, p[3] as f32 / 255.0])
        })
        .into_iter()
        // As drawn over the dark cell: half-transparent glow shows darker than its colour.
        .map(|[r, g, b, a]| [r * a, g * a, b * a, a])
        .collect();
        Some(Self { name: name.to_string(), base: None, w, h, px })
    }

    fn compare(&self, spot: &[[f32; 4]]) -> Option<(f32, f32)> {
        let mut pairs = Vec::with_capacity(self.px.len() * 3);
        for (k, (a, b)) in self.px.iter().zip(spot).enumerate() {
            // Stack size is printed over the top-left corner.
            if a[3] < 0.6 || (k % (self.w * S) < S / 2 && k / (self.w * S) < S / 2) {
                continue;
            }
            pairs.extend((0..3).map(|c| (a[c], b[c])));
        }
        if pairs.len() * 10 < self.px.len() * 3 {
            return None;
        }
        let n = pairs.len() as f32;
        let (ma, mb) = pairs.iter().fold((0.0, 0.0), |(x, y), (a, b)| (x + a / n, y + b / n));
        let (mut cov, mut va, mut vb, mut diff) = (0.0, 0.0, 0.0, 0.0);
        for (a, b) in &pairs {
            cov += (a - ma) * (b - mb);
            va += (a - ma) * (a - ma);
            vb += (b - mb) * (b - mb);
            diff += (a - b).abs();
        }
        Some((cov / (va * vb).sqrt().max(1e-3), diff / n * 3.0))
    }
}

fn navy([r, g, b]: [f32; 3]) -> bool {
    r + g < 30.0 && b > r + 12.0 && b > g + 12.0 && b < 80.0
}

/// Items the character can't use sit on dark red instead of navy.
fn crimson([r, g, b]: [f32; 3]) -> bool {
    g + b < 30.0 && r > g + b + 12.0 && r < 80.0
}

fn art(p: [f32; 3]) -> bool {
    p.iter().sum::<f32>() > 75.0 && !navy(p) && !crimson(p)
}

/// Item footprints as (col, row, w, h). Occupied cells have a navy or dark red background; neighbours
/// of the same background share an item when its art runs across their border (grid lines are drawn
/// inside items too).
// ponytail: two items whose art touches across a border merge; check it per size if that shows up.
pub fn footprints(shot: &Shot, g: Grid) -> Vec<(usize, usize, usize, usize)> {
    let px = |x: f32, y: f32| shot.px(x as isize, y as isize).unwrap_or_default();
    let inset = g.cell * 0.06;
    // Some(red) when occupied.
    let occupied = |c: usize, r: usize| {
        let o = g.origin + vec2(c as f32, r as f32) * g.cell + vec2(inset, inset);
        let step = (g.cell - 2.0 * inset) / 20.0;
        let count = |f: fn([f32; 3]) -> bool| (0..400).filter(|i| f(px(o.x + (i % 20) as f32 * step, o.y + (i / 20) as f32 * step))).count();
        let (blue, red) = (count(navy), count(crimson));
        (blue.max(red) >= 20).then_some(red > blue)
    };
    // Art on both sides of the border, clear of the line itself.
    let across = |c: usize, r: usize, right: bool| {
        let (d, a) = if right { (vec2(1.0, 0.0), vec2(0.0, 1.0)) } else { (vec2(0.0, 1.0), vec2(1.0, 0.0)) };
        let o = g.origin + vec2((c + right as usize) as f32, (r + !right as usize) as f32) * g.cell;
        let off = d * (g.cell * 0.06);
        // About one sample per pixel: a thin staff crosses in a few.
        let n = (g.cell as usize).max(40);
        (0..n)
            .filter(|t| {
                let p = o + a * (g.cell * (0.04 + 0.92 * *t as f32 / (n - 1) as f32));
                // Diagonal art (a staff) crosses a little to the side.
                art(px((p - off).x, (p - off).y)) && [-1.0, 0.0, 1.0].iter().any(|k| art(px((p + off + a * off.length() * *k).x, (p + off + a * off.length() * *k).y)))
            })
            .count()
            >= 3
    };
    let mut root: Vec<usize> = (0..COLS * ROWS).collect();
    fn find(root: &mut [usize], i: usize) -> usize {
        if root[i] != i {
            root[i] = find(root, root[i]);
        }
        root[i]
    }
    // Gear has an orange corner mark at its top left, a fixed L about a fiftieth of a cell in.
    let corner = |c: usize, r: usize| {
        let o = g.origin + vec2(c as f32, r as f32) * g.cell;
        let orange = |[r, g, b]: [f32; 3]| r > 100.0 && r > 1.4 * g && g > b + 8.0;
        let u = g.cell / 50.0;
        [(-1.0, -1.0), (-1.0, 0.0), (0.0, -1.0), (0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].iter().any(|(dx, dy)| {
            let n = (0..8).filter(|t| [(1 + t, 1), (1, 1 + t)].iter().any(|&(i, j)| orange(px(o.x + i as f32 * u + dx, o.y + j as f32 * u + dy)))).count();
            n >= 7 && (0..8).filter(|t| orange(px(o.x + (1 + t) as f32 * u + dx, o.y + u + dy)) && orange(px(o.x + u + dx, o.y + (1 + t) as f32 * u + dy))).count() >= 6
        })
    };
    let busy: Vec<Option<bool>> = (0..COLS * ROWS).map(|i| occupied(i % COLS, i / COLS)).collect();
    // Each root's box and corner mark; no item is wider than 2 or taller than 4, nor has a mark
    // anywhere but its top left. Rows join first so two stacked items don't share a column.
    let mut span: Vec<_> = (0..COLS * ROWS).map(|i| (i % COLS, i / COLS, i % COLS, i / COLS)).collect();
    let mut mark: Vec<_> = (0..COLS * ROWS).map(|i| (busy[i].is_some() && corner(i % COLS, i / COLS)).then_some((i % COLS, i / COLS))).collect();
    for right in [true, false] {
        for i in (0..COLS * ROWS).filter(|&i| busy[i].is_some()) {
            let (c, r) = (i % COLS, i / COLS);
            let j = if right { i + 1 } else { i + COLS };
            if (if right { c + 1 < COLS } else { r + 1 < ROWS }) && busy[j] == busy[i] && across(c, r, right) {
                let (a, b) = (find(&mut root, i), find(&mut root, j));
                let (x, y) = (span[a], span[b]);
                let m = (x.0.min(y.0), x.1.min(y.1), x.2.max(y.2), x.3.max(y.3));
                let t = if mark[a].is_some() && mark[b].is_some() { Some((COLS, ROWS)) } else { mark[a].or(mark[b]) };
                if a != b && m.2 - m.0 < 2 && m.3 - m.1 < 4 && t.is_none_or(|t| t == (m.0, m.1)) {
                    (root[a], span[b], mark[b]) = (b, m, t);
                }
            }
        }
    }
    let mut boxes: Vec<(usize, usize, usize, usize)> = Vec::new();
    let mut owner = vec![usize::MAX; COLS * ROWS];
    for i in (0..COLS * ROWS).filter(|&i| busy[i].is_some()) {
        let (c, r, k) = (i % COLS, i / COLS, find(&mut root, i));
        if owner[k] == usize::MAX {
            owner[k] = boxes.len();
            boxes.push((c, r, c, r));
        }
        let b = &mut boxes[owner[k]];
        *b = (b.0.min(c), b.1.min(r), b.2.max(c), b.3.max(r));
    }
    // Cells the art misses (e.g. beside a diagonal staff) fall inside their item's box.
    let inside = |a: &(usize, usize, usize, usize), b: &(usize, usize, usize, usize)| a != b && b.0 <= a.0 && b.1 <= a.1 && a.2 <= b.2 && a.3 <= b.3;
    let all = boxes.clone();
    boxes.retain(|a| !all.iter().any(|b| inside(a, b)));
    boxes.sort_by_key(|b| (b.1, b.0));
    boxes.into_iter().map(|(c0, r0, c1, r1)| (c0, r0, c1 - c0 + 1, r1 - r0 + 1)).collect()
}

/// Best priced art of the same size for each footprint; one that matches nothing is tried cell by
/// cell, as small items whose art runs up to each other's look like one.
pub fn scan(shot: &Shot, g: Grid, feet: &[(usize, usize, usize, usize)], arts: &[Art]) -> Vec<(Rect, usize)> {
    let one = |c: usize, r: usize, w: usize, h: usize| {
        let rect = g.rect(c, r, w, h);
        let thumb = shot.thumb(rect, w * S, h * S);
        let scored: Vec<(f32, usize)> = arts.iter().enumerate().filter(|(_, a)| (a.w, a.h) == (w, h)).filter_map(|(i, a)| Some((score(a.compare(&thumb)?), i))).collect();
        let best = *scored.iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
        // The same art under another name can't be told apart.
        let next = scored.iter().filter(|(_, i)| arts[*i].name != arts[best.1].name).map(|s| s.0).fold(f32::MIN, f32::max);
        (best.0 - next > 1e-4 && (best.0 >= MATCH || (best.0 >= NEAR && best.0 - next >= MARGIN))).then_some((rect, best.1))
    };
    feet.iter()
        .flat_map(|&(c, r, w, h)| match one(c, r, w, h) {
            Some(hit) => vec![hit],
            None if w * h > 1 => (0..w * h).filter_map(|k| one(c + k % w, r + k / w, 1, 1)).collect(),
            None => vec![],
        })
        .collect()
}

/// Uniques from the item data as (name, base, icon URL), one per name.
static UNIQUES: OnceLock<Vec<(String, String, String)>> = OnceLock::new();

pub fn init(data: &Data) {
    crate::icons::init_fallback(data);
    UNIQUES.get_or_init(|| {
        let mut seen = std::collections::HashSet::new();
        data.all(Ns::Unique)
            .filter_map(|i| Some((i.name.to_string(), i.unique_base.as_deref()?.to_string(), i.icon.as_deref().filter(|u| poex2_types::icon_url_ok(u))?.to_string())))
            .filter(|u| seen.insert(u.0.clone()))
            .collect()
    });
}

/// Priced art plus unique art from the item data, rebuilt as more unique art lands in the cache.
fn arts(snap: &Arc<PriceSnapshot>) -> Arc<Vec<Art>> {
    type Cached = (Weak<PriceSnapshot>, usize, Option<Arc<Vec<Art>>>);
    static CACHE: Mutex<Cached> = Mutex::new((Weak::new(), 0, None));
    let uniques = UNIQUES.get().map_or(&[][..], Vec::as_slice);
    crate::icons::add(uniques.iter().map(|(n, _, u)| (n.clone(), u.clone())).collect());
    let dir = crate::icons::dir();
    let have: Vec<_> = uniques.iter().filter_map(|(n, b, u)| Some((n, b, dir.as_ref()?.join(crate::icons::file_name(u))))).filter(|u| u.2.is_file()).collect();
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let (true, Some(a)) = (std::ptr::eq(c.0.as_ptr(), Arc::as_ptr(snap)) && c.1 == have.len(), &c.2) {
        return a.clone();
    }
    let mut seen = std::collections::HashSet::new();
    let mut built: Vec<Art> = snap
        .entries
        .iter()
        .filter(|e| seen.insert(e.name.clone()))
        .filter_map(|e| {
            let bytes = match crate::theme::icon_bytes(&e.name) {
                Some(b) => b.to_vec(),
                None => std::fs::read(crate::icons::cached(&e.name)?).ok()?,
            };
            let (size, rgba) = crate::theme::decode_png(&bytes)?;
            Art::new(&e.name, e.kind == Kind::Unique, size, &rgba)
        })
        .collect();
    built.extend(have.iter().filter(|(n, ..)| seen.insert((*n).clone())).filter_map(|(n, b, p)| {
        let (size, rgba) = crate::theme::decode_png(&std::fs::read(p).ok()?)?;
        Some(Art { base: Some((*b).clone()), ..Art::new(n, true, size, &rgba)? })
    }));
    let built = Arc::new(built);
    *c = (Arc::downgrade(snap), have.len(), Some(built.clone()));
    built
}

pub fn check(lines: &[OcrLine], shot: &Shot, snap: Option<&Arc<PriceSnapshot>>) -> Option<Result<(Vec<Hit>, screen::Favours), String>> {
    let g = locate(lines, shot)?;
    let Some(snap) = snap else {
        return Some(Err("Prices are not loaded yet".into()));
    };
    let arts = arts(snap);
    let feet = footprints(shot, g);
    let found = scan(shot, g, &feet, &arts);
    eprintln!(
        "ritual: {} items found, {} matched; {} pictures ({}/{} uniques), {}x{}, grid at {:.0},{:.0}, cell {:.1}",
        feet.len(),
        found.len(),
        arts.len(),
        arts.iter().filter(|a| a.base.is_some()).count(),
        UNIQUES.get().map_or(0, Vec::len),
        shot.w,
        shot.h,
        g.origin.x,
        g.origin.y,
        g.cell
    );
    let mut hits: Vec<Hit> = found
        .into_iter()
        .filter_map(|(rect, i)| {
            let a = &arts[i];
            let Some(e) = snap.entries.iter().find(|e| e.name == a.name) else {
                a.base.as_ref()?;
                return Some(Hit { rect, name: a.name.clone(), qty: 1, value: 0.0, cur: "ex", fallback: false, is_unique: true });
            };
            // Stack size is printed in the top-left corner.
            let qty = lines
                .iter()
                .filter(|l| rect.contains(l.rect.center()) && l.rect.center().y < rect.top() + g.cell / 2.0)
                .find_map(|l| l.text.trim().parse::<u32>().ok())
                .filter(|q| *q > 0)
                .unwrap_or(1);
            let (value, cur) = screen::priced(e, qty, snap);
            Some(Hit { rect, name: e.name.clone(), qty, value, cur, fallback: e.fallback, is_unique: e.kind == Kind::Unique })
        })
        .collect();
    let rate = snap.divine_in_exalted;
    let ex = |h: &Hit| if h.cur == "div" { rate.map_or(0.0, |r| h.value * r) } else { h.value };
    hits.sort_by(|a, b| ex(b).total_cmp(&ex(a)));
    let sum: f64 = hits.iter().map(ex).sum();
    let total = match rate {
        Some(r) if sum >= r => (sum / r, "div"),
        _ => (sum, "ex"),
    };
    let missed = feet.len().saturating_sub(hits.len());
    Some(Ok((hits, screen::Favours { grid: g.rect(0, 0, COLS, ROWS), missed, total })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot_of(size: [usize; 2], rgba: &[u8]) -> Shot {
        Shot { w: size[0], h: size[1], bgra: rgba.as_chunks::<4>().0.iter().flat_map(|[r, g, b, a]| [*b, *g, *r, *a]).collect() }
    }

    /// A Favours window: red frame, bright grid lines, navy behind items.
    fn favours(items: &[(usize, usize, usize, usize, [u8; 4])]) -> (usize, usize, Vec<u8>) {
        let (cell, ox, oy) = (40usize, 30usize, 20usize);
        let (w, h) = (ox * 2 + COLS * cell, oy * 2 + ROWS * cell);
        let mut rgba = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let (gx, gy) = (x as isize - ox as isize, y as isize - oy as isize);
                let inside = gx >= 0 && gy >= 0 && gx < (COLS * cell) as isize && gy < (ROWS * cell) as isize;
                let frame = !inside && gy >= -4 && gy < (ROWS * cell) as isize + 4 && gx >= -4 && gx < (COLS * cell) as isize + 4;
                let (c, r) = (gx.max(0) as usize / cell, gy.max(0) as usize / cell);
                let item = items.iter().find(|i| inside && (i.0..i.0 + i.2).contains(&c) && (i.1..i.1 + i.3).contains(&r));
                let p = if frame {
                    [160, 20, 50, 255]
                } else if inside && ((gx as usize).is_multiple_of(cell) || (gy as usize).is_multiple_of(cell)) {
                    [40, 36, 30, 255]
                } else if let Some(i) = item {
                    // Art fills the item but for a navy margin.
                    let (lx, ly) = (gx as usize - i.0 * cell, gy as usize - i.1 * cell);
                    if lx < 6 || ly < 6 || lx >= i.2 * cell - 6 || ly >= i.3 * cell - 6 { [3, 2, 30, 255] } else { i.4 }
                } else {
                    [5, 4, 3, 255]
                };
                rgba[(y * w + x) * 4..][..4].copy_from_slice(&p);
            }
        }
        (w, h, rgba)
    }

    #[test]
    fn finds_frame_and_footprints() {
        let items = [
            (0, 0, 1, 1, [200, 180, 90, 255]),
            (1, 0, 1, 1, [90, 160, 90, 255]),
            (0, 1, 2, 2, [120, 120, 120, 255]),
            (2, 0, 1, 4, [150, 90, 60, 255]),
            (5, 6, 2, 3, [100, 100, 140, 255]),
        ];
        let (w, h, rgba) = favours(&items);
        let shot = shot_of([w, h], &rgba);
        let g = frame(&shot).unwrap();
        assert!((g.origin - pos2(30.0, 20.0)).length() < 1.5 && (g.cell - 40.0).abs() < 0.2, "{g:?}");
        let want: Vec<_> = items.iter().map(|i| (i.0, i.1, i.2, i.3)).collect();
        let mut got = footprints(&shot, g);
        got.sort_by_key(|f| (f.1, f.0));
        let mut want = want;
        want.sort_by_key(|f| (f.1, f.0));
        assert_eq!(got, want);
        assert!(locate(&[], &shot).is_none(), "needs the Favours text");
        let line = OcrLine { text: "Favours".into(), rect: Rect::from_min_size(Pos2::ZERO, vec2(50.0, 10.0)) };
        assert_eq!(locate(&[line], &shot), Some(g));
    }

    #[test]
    fn matches_art_of_the_same_size() {
        // Icons have a transparent margin; the navy shows through it.
        let icon: Vec<u8> =
            (0..47 * 47).flat_map(|i| [(i % 47 * 5) as u8, (i / 47 * 5) as u8, 120, if (5..42).contains(&(i % 47)) && (5..42).contains(&(i / 47)) { 255 } else { 0 }]).collect();
        let (w, h, mut rgba) = favours(&[(3, 2, 1, 1, [0, 0, 0, 255])]);
        let (ox, oy, cell) = (30 + 3 * 40, 20 + 2 * 40, 40);
        for y in 1..cell {
            for x in 1..cell {
                let s = &icon[((y * 47 / cell) * 47 + x * 47 / cell) * 4..][..4];
                let p = if s[3] == 0 { [3, 2, 30, 255] } else { [s[0], s[1], s[2], 255] };
                rgba[((oy + y) * w + ox + x) * 4..][..4].copy_from_slice(&p);
            }
        }
        let shot = shot_of([w, h], &rgba);
        let g = frame(&shot).unwrap();
        let other: Vec<u8> = (0..47 * 47).flat_map(|_| [200, 30, 30, 255]).collect();
        let tall: Vec<u8> = (0..47 * 94).flat_map(|i| [(i % 47 * 5) as u8, (i / 47 * 2) as u8, 120, 255]).collect();
        let arts = [Art::new("Other", false, [47, 47], &other).unwrap(), Art::new("Tall", true, [47, 94], &tall).unwrap(), Art::new("Thing", false, [47, 47], &icon).unwrap()];
        let found = scan(&shot, g, &footprints(&shot, g), &arts);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].1, 2);
        assert!((found[0].0.min - pos2(150.0, 100.0)).length() < 1.5, "{found:?}");
    }

    type Feet = &'static [(usize, usize, usize, usize)];
    type Named = &'static [((usize, usize), &'static str)];

    /// Run: `POEX2_RITUAL_SHOT=frame.png POEX2_RITUAL_SHOT2=fullhd.png POEX2_RITUAL_SHOT3=fullhd3.png cargo test real_screenshot -- --ignored --nocapture`
    /// (any of them; needs saved prices and icon cache, unique art included). SHOT is a zoomed video frame, SHOT2 and SHOT3 1920x1080 captures.
    #[test]
    #[ignore]
    fn real_screenshot() {
        // Title rects as OCR reports them; the first shot's grid is found by its red frame.
        let cases: [(&str, Rect, Pos2, f32, Feet, Named); 3] = [
            (
                "POEX2_RITUAL_SHOT",
                Rect::ZERO,
                pos2(153.0, 329.0),
                98.7,
                &[(0, 0, 1, 1), (1, 0, 1, 1), (2, 0, 2, 4), (0, 1, 2, 2), (0, 3, 2, 4), (2, 4, 1, 4), (3, 4, 2, 3), (0, 7, 2, 2), (0, 9, 1, 1)],
                &[((1, 0), "Omen of Greater Exaltation"), ((0, 9), "Omen of Chaotic Quantity")],
            ),
            (
                "POEX2_RITUAL_SHOT2",
                Rect::from_min_max(pos2(575.0, 143.0), pos2(670.0, 165.0)),
                pos2(306.0, 266.0),
                52.7,
                &[(0, 0, 2, 2), (2, 0, 2, 3), (0, 2, 2, 2), (2, 3, 2, 4), (0, 4, 2, 3), (0, 7, 2, 1), (2, 7, 1, 1), (0, 8, 2, 2)],
                &[
                    ((0, 0), "Blood Price"),
                    ((2, 0), "Pariah's Embrace"),
                    ((0, 2), "Visage of Ayah"),
                    ((0, 4), "Gloamgown"),
                    ((0, 7), "Umbilicus Immortalis"),
                    ((2, 7), "Omen of Chaotic Rarity"),
                    ((0, 8), "Crown of the Pale King"),
                ],
            ),
            (
                "POEX2_RITUAL_SHOT3",
                Rect::from_min_max(pos2(575.0, 143.0), pos2(670.0, 165.0)),
                pos2(306.0, 266.0),
                52.7,
                &[(0, 0, 2, 2), (2, 0, 2, 2), (0, 2, 1, 4), (1, 2, 2, 3), (1, 5, 1, 1), (2, 5, 1, 3), (0, 6, 2, 2), (0, 8, 2, 2)],
                &[
                    ((0, 0), "Sunsplinter"),
                    ((2, 0), "Rondel de Ezo"),
                    ((0, 2), "Sire of Shards"),
                    ((1, 2), "Rearguard"),
                    ((1, 5), "Omen of Bartering"),
                    ((2, 5), "The Wicked Quill"),
                    ((0, 6), "Blueflame Bracers"),
                    ((0, 8), "Empire's Grasp"),
                ],
            ),
        ];
        let snap: Arc<PriceSnapshot> = Arc::new(serde_json::from_slice(&std::fs::read(crate::config::path().unwrap().with_file_name("prices.json")).unwrap()).unwrap());
        init(&crate::load_data().unwrap());
        arts(&snap);
        crate::icons::sync(&snap);
        let arts = arts(&snap);
        let mut ran = 0;
        for (var, title, origin, cell, want_feet, want_named) in cases {
            let Ok(path) = std::env::var(var) else { continue };
            ran += 1;
            let (size, rgba) = crate::theme::decode_png(&std::fs::read(path).unwrap()).unwrap();
            let shot = shot_of(size, &rgba);
            let t = std::time::Instant::now();
            let g = locate(&[OcrLine { text: "Favours".into(), rect: title }], &shot).unwrap();
            let feet = footprints(&shot, g);
            let took = t.elapsed();
            let t = std::time::Instant::now();
            let found = scan(&shot, g, &feet, &arts);
            println!("{var}: {g:?}, {} arts; locate+footprints {took:?}, scan {:?}", arts.len(), t.elapsed());
            for (c, r, w, h) in &feet {
                let thumb = shot.thumb(g.rect(*c, *r, *w, *h), w * S, h * S);
                let mut best: Vec<(f32, &str)> = arts.iter().filter(|a| (a.w, a.h) == (*w, *h)).filter_map(|a| Some((score(a.compare(&thumb)?), a.name.as_str()))).collect();
                best.sort_by(|a, b| b.0.total_cmp(&a.0));
                println!("{c},{r} {w}x{h}: {:?}", &best[..best.len().min(3)]);
            }
            assert!((g.origin - origin).length() < 2.0 && (g.cell - cell).abs() < 0.3, "{var}: {g:?}");
            assert_eq!(feet, want_feet, "{var}");
            let named: Vec<_> =
                found.iter().map(|(r, i)| ((((r.min.x - g.origin.x) / g.cell).round() as usize, ((r.min.y - g.origin.y) / g.cell).round() as usize), arts[*i].name.as_str())).collect();
            assert_eq!(named, want_named, "{var}: only uniques and priced items");
        }
        assert!(ran > 0, "set POEX2_RITUAL_SHOT, POEX2_RITUAL_SHOT2 or POEX2_RITUAL_SHOT3");
    }

    /// Every 1x1 art drawn at 1080p scale with a stack size on the navy and the dark red background
    /// must come back as itself. Run: `cargo test self_match -- --ignored --nocapture` (needs saved prices and icon cache).
    #[test]
    #[ignore]
    fn self_match() {
        let snap: Arc<PriceSnapshot> = Arc::new(serde_json::from_slice(&std::fs::read(crate::config::path().unwrap().with_file_name("prices.json")).unwrap()).unwrap());
        init(&crate::load_data().unwrap());
        arts(&snap);
        crate::icons::sync(&snap);
        let arts = arts(&snap);
        // The art beside and below itself, its glow running up to theirs.
        let (o, cell, (c, r)) = (20.0f32, 52.7f32, (3usize, 2usize));
        let cells = [(c, r, 1, 1), (c + 1, r, 1, 1), (c, r + 1, 1, 1)];
        let (w, h) = ((o * 2.0 + COLS as f32 * cell) as usize, (o * 2.0 + ROWS as f32 * cell) as usize);
        let g = Grid { origin: pos2(o, o), cell };
        let (mut tried, mut twins, mut fails) = (0, 0, Vec::new());
        for a in arts.iter().filter(|a| (a.w, a.h) == (1, 1)) {
            // The same art under another name can't be told apart.
            if arts.iter().any(|b| b.name != a.name && b.px == a.px) {
                twins += 1;
                continue;
            }
            let Some(bytes) = crate::theme::icon_bytes(&a.name).map(<[u8]>::to_vec).or_else(|| std::fs::read(crate::icons::cached(&a.name)?).ok()) else { continue };
            let ([iw, ih], icon) = crate::theme::decode_png(&bytes).unwrap();
            for (bg, back) in [([3.0, 2.0, 28.0], "navy"), ([43.0, 3.0, 1.0], "red")] {
                let mut rgba = vec![0u8; w * h * 4];
                for y in 0..h {
                    for x in 0..w {
                        let (gx, gy) = ((x as f32 - o) / cell, (y as f32 - o) / cell);
                        let line = |v: f32| v >= 0.0 && v <= COLS as f32 && (v - v.round()).abs() * cell < 0.6;
                        let p: [f32; 3] = if gx < 0.0 || gy < 0.0 || gx >= COLS as f32 || gy >= ROWS as f32 {
                            [5.0, 4.0, 3.0]
                        } else if line(gx) || line(gy) {
                            [55.0, 35.0, 18.0]
                        } else if let Some(&(c, r, ..)) = cells.iter().find(|f| (f.0, f.1) == (gx as usize, gy as usize)) {
                            let (lx, ly) = (x as f32 - o - c as f32 * cell, y as f32 - o - r as f32 * cell);
                            if (4.0..6.5).contains(&lx) && (3.0..13.0).contains(&ly) {
                                [235.0, 235.0, 230.0]
                            } else {
                                // Box filter of the icon over this pixel.
                                let (sx, sy) = (iw as f32 / cell, ih as f32 / cell);
                                let (mut acc, mut n) = ([0.0f32; 4], 0.0);
                                for v in (ly * sy) as usize..(((ly + 1.0) * sy).ceil() as usize).min(ih) {
                                    for u in (lx * sx) as usize..(((lx + 1.0) * sx).ceil() as usize).min(iw) {
                                        let q = &icon[(v * iw + u) * 4..][..4];
                                        let al = q[3] as f32 / 255.0;
                                        acc = [acc[0] + q[0] as f32 * al, acc[1] + q[1] as f32 * al, acc[2] + q[2] as f32 * al, acc[3] + al];
                                        n += 1.0;
                                    }
                                }
                                let al = acc[3] / f32::max(n, 1.0);
                                std::array::from_fn(|k| acc[k] / f32::max(n, 1.0) + bg[k] * (1.0 - al))
                            }
                        } else {
                            [4.0, 3.0, 2.0]
                        };
                        rgba[(y * w + x) * 4..][..4].copy_from_slice(&[p[0] as u8, p[1] as u8, p[2] as u8, 255]);
                    }
                }
                let shot = shot_of([w, h], &rgba);
                tried += 1;
                let feet = footprints(&shot, g);
                let mut found = scan(&shot, g, &feet, &arts);
                found.sort_by(|x, y| (x.0.top(), x.0.left()).partial_cmp(&(y.0.top(), y.0.left())).unwrap());
                let thumb = shot.thumb(g.rect(c, r, 1, 1), S, S);
                let mut best: Vec<(f32, &str)> = arts.iter().filter(|b| (b.w, b.h) == (1, 1)).filter_map(|b| Some((score(b.compare(&thumb)?), b.name.as_str()))).collect();
                best.sort_by(|x, y| y.0.total_cmp(&x.0));
                if found.len() != 3 || found.iter().zip(cells).any(|(f, (c, r, ..))| arts[f.1].name != a.name || f.0 != g.rect(c, r, 1, 1)) {
                    fails.push(format!("{} on {back}: feet {feet:?}, top {:?}", a.name, &best[..best.len().min(3)]));
                }
            }
        }
        fails.iter().for_each(|f| println!("{f}"));
        println!("{} of {tried} failed; {twins} arts skipped as twins", fails.len());
        // Left: near twins (essences, soul cores, runes) and runes whose glow hides the dark red.
        assert!(fails.len() * 20 < tried);
    }
}
