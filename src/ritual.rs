//! Ritual Favours: the reward grid shows pictures only, so items are told apart by their art.
//! Each occupied spot is compared with the icons of priced items (currency, omens, runes, uniques
//! and so on). Rare and magic gear has no telling picture and is left to a normal price check.
use crate::screen::{self, Hit, OcrLine, normalise};
use eframe::egui::{Pos2, Rect, pos2, vec2};
use poex2_types::{Kind, PriceSnapshot};
use std::sync::{Arc, Mutex, Weak};

/// On hold: in the game it recognised nothing yet. Off, the screen check reads text as before.
pub const ENABLED: bool = false;

/// One BGRA capture of the game's client area, top-down.
pub struct Shot {
    pub w: usize,
    pub h: usize,
    pub bgra: Vec<u8>,
}

const COLS: usize = 12;
const ROWS: usize = 10;
// Measured on a 1920x1080 game at UI scale 100%; everything scales with the window's height.
const CELL: f32 = 52.6;
/// Centre of the "Favours" title to the grid's top edge; the grid is centred under the title.
const TITLE_TO_GRID: f32 = 113.0;
/// Centre of the title to the centre of "Offer tribute to the King".
const TITLE_TO_BUTTON: f32 = 731.0;
/// Button centre to the grid's top edge, and how far the button sits right of the grid's centre.
const BUTTON_TO_GRID: f32 = 618.0;
const BUTTON_RIGHT: f32 = 5.5;
/// Samples per cell side when comparing pictures.
const S: usize = 8;
/// A spot is the item when `shape - colour / 400` reaches this: `shape` is how closely its light
/// and dark follow the icon (correlation, -1..1), `colour` the mean difference per sample (0..765).
/// Tuned on a game screenshot: real stacks scored 0.85 to 0.93, the best wrong guess 0.80.
const MATCH: f32 = 0.83;

fn score((shape, colour): (f32, f32)) -> f32 {
    shape - colour / 400.0
}

type Footprint = (usize, usize);
/// RGBA samples, row by row.
type Thumb = Vec<[f32; 4]>;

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

/// The reward grid, when the Favours window is on screen.
pub fn locate(lines: &[OcrLine], shot: &Shot) -> Option<Grid> {
    let find = |f: &dyn Fn(&str) -> bool| lines.iter().find(|l| f(&normalise(&l.text))).map(|l| l.rect.center());
    let title = find(&|t| t == "favours" || t == "favour");
    let offer = normalise("offer tribute");
    let button = find(&|t| t.contains(&offer));
    let s = match (title, button) {
        (Some(t), Some(b)) if b.y > t.y => (b.y - t.y) / TITLE_TO_BUTTON,
        (None, None) => return None,
        _ => shot.h as f32 / 1080.0,
    };
    let cell = CELL * s;
    let origin = match (title, button) {
        (Some(t), _) => pos2(t.x - COLS as f32 / 2.0 * cell, t.y + TITLE_TO_GRID * s),
        (None, Some(b)) => pos2(b.x - BUTTON_RIGHT * s - COLS as f32 / 2.0 * cell, b.y - BUTTON_TO_GRID * s),
        (None, None) => unreachable!(),
    };
    Some(refine(shot, Grid { origin, cell }))
}

/// Snaps the grid onto its drawn lines: they are darker than the cells, so the offset whose lines
/// are darkest wins. Text boxes from OCR are a few pixels off.
fn refine(shot: &Shot, g: Grid) -> Grid {
    let lum = |x: f32, y: f32| shot.px(x as isize, y as isize).map_or(765.0, |p| p.iter().sum());
    let score = |o: Pos2| {
        let mut sum = 0.0;
        for k in 0..=COLS {
            let x = o.x + k as f32 * g.cell;
            sum += (0..ROWS * 4).map(|i| lum(x, o.y + (i as f32 + 0.5) * g.cell / 4.0)).sum::<f32>();
        }
        for k in 0..=ROWS {
            let y = o.y + k as f32 * g.cell;
            sum += (0..COLS * 4).map(|i| lum(o.x + (i as f32 + 0.5) * g.cell / 4.0, y)).sum::<f32>();
        }
        sum
    };
    let reach = (g.cell / 4.0) as i32;
    let mut best = (f32::MAX, g.origin);
    for dy in -reach..=reach {
        for dx in -reach..=reach {
            let o = g.origin + vec2(dx as f32, dy as f32);
            let v = score(o);
            if v < best.0 {
                best = (v, o);
            }
        }
    }
    Grid { origin: best.1, ..g }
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

    /// `r` (pixels) shrunk to `w` x `h` samples by averaging.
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
                        // Colour weighted by coverage, so transparent edges don't darken it.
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

/// A priced item's picture at the grid's sampling, and the cells it takes.
pub struct Art {
    pub name: String,
    pub w: usize,
    pub h: usize,
    px: Vec<[f32; 4]>,
}

impl Art {
    /// From RGBA icon pixels; uniques take one cell per 47 icon pixels, other items one cell.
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
        });
        Some(Self { name: name.to_string(), w, h, px })
    }

    /// How well `spot` shows this icon, over the icon's solid samples: (correlation of the
    /// channel values, mean colour difference). `None` when the icon has too few solid samples.
    fn compare(&self, spot: &[[f32; 4]]) -> Option<(f32, f32)> {
        let mut pairs = Vec::with_capacity(self.px.len() * 3);
        for (k, (a, b)) in self.px.iter().zip(spot).enumerate() {
            // The stack size is printed over the top-left corner.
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

/// Items found in the grid: (pixel rect, index into `arts`), best matches first.
pub fn scan(shot: &Shot, g: Grid, arts: &[Art]) -> Vec<(Rect, usize)> {
    let mut found: Vec<(f32, usize, usize, usize)> = Vec::new();
    for r in 0..ROWS {
        for c in 0..COLS {
            // The spot's picture per footprint (columns, rows), made when first needed.
            let mut thumbs: Vec<(Footprint, Thumb)> = Vec::new();
            for (i, a) in arts.iter().enumerate() {
                if c + a.w > COLS || r + a.h > ROWS {
                    continue;
                }
                let t = match thumbs.iter().position(|(k, _)| *k == (a.w, a.h)) {
                    Some(p) => &thumbs[p].1,
                    None => {
                        thumbs.push(((a.w, a.h), shot.thumb(g.rect(c, r, a.w, a.h), a.w * S, a.h * S)));
                        &thumbs.last().expect("just pushed").1
                    }
                };
                if let Some(s) = a.compare(t).map(score).filter(|s| *s >= MATCH) {
                    // Bigger pictures first: a corner of a large item can look like a small one.
                    found.push(((a.w * a.h) as f32 * 10.0 + s, i, c, r));
                }
            }
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut taken = [[false; COLS]; ROWS];
    let mut out = Vec::new();
    for (_, i, c, r) in found {
        let a = &arts[i];
        if (r..r + a.h).any(|y| (c..c + a.w).any(|x| taken[y][x])) {
            continue;
        }
        (r..r + a.h).for_each(|y| (c..c + a.w).for_each(|x| taken[y][x] = true));
        out.push((g.rect(c, r, a.w, a.h), i));
    }
    out
}

/// The art of every priced item, built once per price snapshot (decoding a few thousand icons
/// takes a moment), on the screen check's worker thread.
fn arts(snap: &Arc<PriceSnapshot>) -> Arc<Vec<Art>> {
    type Cached = (Weak<PriceSnapshot>, Option<Arc<Vec<Art>>>);
    static CACHE: Mutex<Cached> = Mutex::new((Weak::new(), None));
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let (true, Some(a)) = (std::ptr::eq(c.0.as_ptr(), Arc::as_ptr(snap)), &c.1) {
        return a.clone();
    }
    let mut seen = std::collections::HashSet::new();
    let built: Vec<Art> = snap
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
    let built = Arc::new(built);
    *c = (Arc::downgrade(snap), Some(built.clone()));
    built
}

/// Prices for the Favours grid, or `None` when it is not on screen.
/// Also returns a short note on what was searched, shown when nothing is recognised.
pub fn check(lines: &[OcrLine], shot: &Shot, snap: Option<&Arc<PriceSnapshot>>) -> Option<Result<(Vec<Hit>, String), String>> {
    let g = locate(lines, shot)?;
    let Some(snap) = snap else { return Some(Err("Prices are not loaded yet".into())) };
    let arts = arts(snap);
    let note = format!("{} pictures, {}x{}, grid at {:.0},{:.0}, cell {:.1}", arts.len(), shot.w, shot.h, g.origin.x, g.origin.y, g.cell);
    let hits = scan(shot, g, &arts)
        .into_iter()
        .filter_map(|(rect, i)| {
            let e = snap.entries.iter().find(|e| e.name == arts[i].name)?;
            // The stack size, printed in the top-left corner.
            let qty = lines
                .iter()
                .filter(|l| rect.contains(l.rect.center()) && l.rect.center().y < rect.top() + g.cell / 2.0)
                .find_map(|l| l.text.trim().parse::<u32>().ok())
                .filter(|q| *q > 0)
                .unwrap_or(1);
            let (value, cur) = screen::priced(e, qty, snap);
            Some(Hit { rect, name: e.name.clone(), qty, value, cur, fallback: e.fallback, on_item: true })
        })
        .collect();
    Some(Ok((hits, note)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot_of(size: [usize; 2], rgba: &[u8]) -> Shot {
        Shot { w: size[0], h: size[1], bgra: rgba.as_chunks::<4>().0.iter().flat_map(|[r, g, b, a]| [*b, *g, *r, *a]).collect() }
    }

    /// A made-up grid: dark lines every 40 px, one cell painted with a known icon.
    #[test]
    fn finds_an_icon_in_its_cell() {
        let (w, h, cell) = (12 * 40 + 20, 10 * 40 + 20, 40usize);
        let mut rgba = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let line = (x >= 10 && (x - 10) % cell == 0) || (y >= 10 && (y - 10) % cell == 0);
                let v = if line { 5 } else { 40 };
                rgba[(y * w + x) * 4..][..4].copy_from_slice(&[v, v, v + 10, 255]);
            }
        }
        let icon: Vec<u8> = (0..47 * 47).flat_map(|i| [(i % 47 * 5) as u8, (i / 47 * 5) as u8, 200, 255]).collect();
        // Painted into column 3, row 2.
        let (ox, oy) = (10 + 3 * cell, 10 + 2 * cell);
        for y in 0..cell {
            for x in 0..cell {
                let s = &icon[((y * 47 / cell) * 47 + x * 47 / cell) * 4..][..4];
                rgba[((oy + y) * w + ox + x) * 4..][..4].copy_from_slice(s);
            }
        }
        let shot = shot_of([w, h], &rgba);
        let g = refine(&shot, Grid { origin: pos2(13.0, 7.0), cell: 40.0 });
        assert_eq!(g.origin, pos2(10.0, 10.0));
        let other: Vec<u8> = (0..47 * 47).flat_map(|_| [200, 30, 30, 255]).collect();
        let arts = [Art::new("Other", false, [47, 47], &other).unwrap(), Art::new("Thing", false, [47, 47], &icon).unwrap()];
        let found = scan(&shot, g, &arts);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].1, 1);
        assert_eq!(found[0].0.min, pos2(130.0, 90.0));
    }

    /// A real screenshot of the Favours window with gear only, and currency in the inventory
    /// beside it (1920x1080): `POEX2_RITUAL_SHOT=path.png cargo test real_screenshot -- --ignored`.
    /// Needs the saved prices and the icon cache of a run of the app.
    #[test]
    #[ignore]
    fn real_screenshot() {
        let path = std::env::var("POEX2_RITUAL_SHOT").expect("POEX2_RITUAL_SHOT");
        let (size, rgba) = crate::theme::decode_png(&std::fs::read(path).unwrap()).unwrap();
        let shot = shot_of(size, &rgba);
        // OCR boxes where the title and the button text sit.
        let line = |t: &str, x: f32, y: f32| OcrLine { text: t.into(), rect: Rect::from_center_size(pos2(x, y), vec2(120.0, 18.0)) };
        let g = locate(&[line("FAVOURS", 622.0, 152.0), line("Offer tribute to the King", 627.0, 883.0)], &shot).unwrap();
        assert!((g.origin - pos2(304.7, 264.8)).length() < 1.5, "{g:?}");
        let alone = locate(&[line("Offer tribute to the King", 627.0, 883.0)], &shot).unwrap();
        assert!((alone.origin - g.origin).length() < 1.5, "{alone:?}");
        let snap: PriceSnapshot = serde_json::from_slice(&std::fs::read(crate::config::path().unwrap().with_file_name("prices.json")).unwrap()).unwrap();
        let dir = crate::icons::dir().unwrap();
        let arts: Vec<Art> = snap
            .entries
            .iter()
            .filter_map(|e| {
                let bytes = match crate::theme::icon_bytes(&e.name) {
                    Some(b) => b.to_vec(),
                    None => std::fs::read(dir.join(crate::icons::file_name(e.icon.as_ref()?))).ok()?,
                };
                let (size, rgba) = crate::theme::decode_png(&bytes)?;
                Art::new(&e.name, e.kind == Kind::Unique, size, &rgba)
            })
            .collect();
        let named = |found: Vec<(Rect, usize)>| found.into_iter().map(|(r, i)| (r.min, arts[i].name.as_str())).collect::<Vec<_>>();
        assert_eq!(named(scan(&shot, g, &arts)), vec![], "gear is left alone");
        // The inventory's column of stacks, at the same cell size.
        let inv = Grid { origin: pos2(1271.0, 590.0), cell: g.cell };
        let mut names: Vec<&str> = named(scan(&shot, inv, &arts)).into_iter().filter(|(p, _)| p.x < 1330.0).map(|(_, n)| n).collect();
        names.sort();
        assert_eq!(names, ["Greater Essence of Haste", "Liquid Verisium", "Liquid Verisium", "Scroll of Wisdom"]);
    }
}
