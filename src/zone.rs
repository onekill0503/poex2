//! The area the game is in, from its Client.txt log: read-only tailing, never the game itself.
use crate::theme::{self, ACCENT, AMBER, FAINT, LINE_HI, MUTED, SURFACE, TEXT};
use eframe::egui;
use serde::Deserialize;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Area {
    pub name: String,
    pub act: u32,
    pub level: u32,
    #[serde(default)]
    pub town: bool,
    #[serde(default)]
    pub waypoint: bool,
    #[serde(default)]
    pub map: bool,
    #[serde(default)]
    pub hideout: bool,
}

impl Area {
    /// A campaign zone (acts 1–6), as opposed to maps, hideouts and league areas.
    pub fn campaign(id: &str) -> bool {
        id.strip_prefix('G').is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
    }
}

pub fn areas() -> &'static HashMap<String, Area> {
    static AREAS: OnceLock<HashMap<String, Area>> = OnceLock::new();
    AREAS.get_or_init(|| serde_json::from_slice(&crate::data_file("areas.json", include_bytes!("../data/areas.json"))).unwrap_or_default())
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Area { id: String, level: u32, seed: u64 },
    Level { name: String, class: String, level: u32 },
}

/// One Client.txt line: an area being generated, or the game's own level-up notice. A level-up
/// has to come from the client itself ("[INFO Client n] : ..."), so chat cannot fake one.
pub fn parse(line: &str) -> Option<Event> {
    let line = line.trim_end();
    if let Some(at) = line.find("] Generating level ") {
        let rest = &line[at + 19..];
        let (level, rest) = rest.split_once(" area \"")?;
        let (id, rest) = rest.split_once('"')?;
        let seed = rest.trim().strip_prefix("with seed ").and_then(|s| s.parse().ok()).unwrap_or(0);
        return Some(Event::Area { id: id.to_string(), level: level.parse().ok()?, seed });
    }
    let (_, rest) = line.split_once(" [INFO Client ")?;
    let (pid, rest) = rest.split_once("] : ")?;
    pid.parse::<u32>().ok()?;
    let (who, level) = rest.rsplit_once(") is now level ")?;
    let (name, class) = who.split_once(" (")?;
    let level = level.parse().ok()?;
    let ok = |s: &str, extra: char| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == extra);
    (ok(name, '_') && ok(class, ' ')).then(|| Event::Level { name: name.into(), class: class.into(), level })
}

/// The Client.txt path set by the user; empty: look for it.
pub static OVERRIDE: Mutex<String> = Mutex::new(String::new());
/// The file being read, for the page to show.
pub static READING: Mutex<Option<PathBuf>> = Mutex::new(None);
static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Events read since the last call.
pub fn take() -> Vec<Event> {
    std::mem::take(&mut *lock(&EVENTS))
}

fn candidates() -> Vec<PathBuf> {
    let set = lock(&OVERRIDE).trim().to_string();
    if !set.is_empty() {
        return vec![PathBuf::from(set)];
    }
    let mut v: Vec<PathBuf> = crate::win::game_exe().and_then(|e| Some(e.parent()?.join("logs").join("Client.txt"))).into_iter().collect();
    if cfg!(windows) {
        for root in [r"C:\Program Files (x86)\Grinding Gear Games", r"C:\Program Files\Grinding Gear Games", r"C:\Program Files (x86)\Steam\steamapps\common", r"C:\Program Files\Steam\steamapps\common"] {
            v.push(PathBuf::from(root).join("Path of Exile 2").join("logs").join("Client.txt"));
        }
    } else if let Some(home) = std::env::var_os("HOME") {
        v.push(PathBuf::from(home).join("Library/Application Support/Steam/steamapps/common/Path of Exile 2/logs/Client.txt"));
    }
    v
}

/// Reads new lines of Client.txt from now on, on its own thread; the overlay is asked to repaint
/// when something happens.
pub fn watch(ctx: egui::Context) {
    std::thread::spawn(move || {
        let mut file: Option<(PathBuf, std::fs::File, u64)> = None;
        let mut partial = Vec::new();
        loop {
            let want = candidates().into_iter().find(|p| p.is_file());
            if want.as_ref() != file.as_ref().map(|f| &f.0) {
                file = want.and_then(|p| {
                    let f = std::fs::File::open(&p).ok()?;
                    let end = f.metadata().ok()?.len();
                    Some((p, f, end))
                });
                partial.clear();
                *lock(&READING) = file.as_ref().map(|f| f.0.clone());
            }
            if let Some((_, f, pos)) = &mut file {
                let len = f.metadata().map(|m| m.len()).unwrap_or(0);
                if len < *pos {
                    *pos = 0;
                    partial.clear();
                }
                if len > *pos && f.seek(SeekFrom::Start(*pos)).is_ok() {
                    let mut buf = Vec::new();
                    if let Ok(n) = f.take(len - *pos).read_to_end(&mut buf) {
                        *pos += n as u64;
                        partial.extend_from_slice(&buf);
                        let events = drain_lines(&mut partial);
                        if !events.is_empty() {
                            lock(&EVENTS).extend(events);
                            ctx.request_repaint_of(egui::ViewportId::ROOT);
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

/// Parses the complete lines in `buf`, leaving an unfinished last line in it.
fn drain_lines(buf: &mut Vec<u8>) -> Vec<Event> {
    let Some(end) = buf.iter().rposition(|b| *b == b'\n') else { return Vec::new() };
    let done: Vec<u8> = buf.drain(..=end).collect();
    String::from_utf8_lossy(&done).lines().filter_map(parse).collect()
}

/// Where the game is now and since when.
#[derive(Clone, Debug)]
pub struct Now {
    pub id: String,
    pub level: u32,
    pub area: Option<Area>,
    pub since: Instant,
}

/// Maps entered this session: a map is one generated instance (area and seed).
#[derive(Default)]
pub struct Maps {
    pub count: u32,
    last: Option<(String, u64, Instant)>,
    done: Duration,
}

impl Maps {
    pub fn enter(&mut self, id: &str, seed: u64, map: bool, at: Instant) {
        if !map || self.last.as_ref().is_some_and(|(i, s, _)| i == id && *s == seed) {
            return;
        }
        if let Some((_, _, t)) = self.last.take() {
            self.done += at - t;
        }
        self.count += 1;
        self.last = Some((id.to_string(), seed, at));
    }

    /// Mean time from entering one map to entering the next, over the finished ones.
    pub fn average(&self) -> Option<Duration> {
        (self.count > 1).then(|| self.done / (self.count - 1))
    }
}

/// Area levels outside this distance from the character cost experience.
// ponytail: PoE1's safe-zone rule (3 + level/16); PoE2's exact numbers aren't published.
pub fn penalty(char_level: u32, area_level: u32) -> Option<i32> {
    let diff = area_level as i32 - char_level as i32;
    (char_level > 0 && diff.unsigned_abs() > 3 + char_level / 16).then_some(diff)
}

/// The character is more than two levels below the area.
pub fn under(char_level: u32, area_level: u32) -> bool {
    char_level > 0 && char_level + 2 < area_level
}

pub const PILL_FOR: Duration = Duration::from_secs(6);

/// The zone pill at the top of the game for a few seconds after a zone change: name, area level,
/// act, an experience warning and, in maps, the session's map count. It never takes the mouse.
pub fn draw_pill(ctx: &egui::Context, now: &Now, char_level: u32, maps: &Maps, below: Option<egui::Rect>) {
    let age = now.since.elapsed();
    if age > PILL_FOR {
        return;
    }
    ctx.request_repaint_after(PILL_FOR - age + Duration::from_millis(50));
    let name = now.area.as_ref().map_or(now.id.as_str(), |a| a.name.as_str());
    let place = match &now.area {
        Some(a) if a.map => "Map".to_string(),
        Some(a) if a.hideout => "Hideout".to_string(),
        Some(a) if Area::campaign(&now.id) && a.town => format!("Act {} town", a.act),
        Some(a) if Area::campaign(&now.id) => format!("Act {}", a.act),
        _ => String::new(),
    };
    let town = now.area.as_ref().is_some_and(|a| a.town);
    let top = below.map_or(ctx.content_rect().top() + 8.0, |r| r.bottom() + 6.0);
    egui::Area::new(egui::Id::unique("zone_pill"))
        .order(egui::Order::Foreground)
        .interactable(false)
        .fixed_pos(egui::pos2(ctx.content_rect().center().x, top))
        .pivot(egui::Align2::CENTER_TOP)
        .show(ctx, |ui| {
            egui::Frame::new().fill(SURFACE).stroke(egui::Stroke::new(1.0, LINE_HI)).corner_radius(12).inner_margin(egui::Margin::symmetric(14, 5)).show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 2.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(name).font(theme::cinzel_b(15.0)).color(ACCENT));
                    if !town {
                        ui.label(theme::txt(format!("Level {}", now.level), 12.5, TEXT));
                    }
                    if !place.is_empty() {
                        ui.label(theme::txt(place, 12.0, MUTED));
                    }
                });
                if !town && under(char_level, now.level) {
                    ui.label(theme::txt(format!("Under-levelled: you're {char_level}, zone is {}", now.level), 11.5, AMBER));
                } else if let Some(d) = penalty(char_level, now.level).filter(|_| !town) {
                    let text = if d > 0 { format!("{d} levels above you: less experience") } else { format!("{} levels below you: less experience", -d) };
                    ui.label(theme::txt(text, 11.5, AMBER));
                }
                if now.area.as_ref().is_some_and(|a| a.map) && maps.count > 0 {
                    let avg = maps.average().map_or(String::new(), |d| format!(" · {}:{:02} per map", d.as_secs() / 60, d.as_secs() % 60));
                    ui.label(theme::txt(format!("Map {} this session{avg}", maps.count), 11.5, FAINT));
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_log_lines() {
        assert_eq!(
            parse("2026/10/15 05:40:01 81234 cffb0734 [DEBUG Client 1234] Generating level 12 area \"G1_13_1\" with seed 2961155213\r"),
            Some(Event::Area { id: "G1_13_1".into(), level: 12, seed: 2961155213 })
        );
        assert_eq!(
            parse("2026/10/15 05:41:12 81234567 cffb0734 [INFO Client 1234] : Runner (Blood Mage) is now level 9"),
            Some(Event::Level { name: "Runner".into(), class: "Blood Mage".into(), level: 9 })
        );
        for chat in [
            "2026/10/15 05:41:12 81234567 cffb0734 [INFO Client 1234] @From Someone: Runner (Monk) is now level 99",
            "2026/10/15 05:41:12 81234567 cffb0734 [INFO Client 1234] #Someone: : Runner (Monk) is now level 99",
            "2026/10/15 05:41:12 81234567 cffb0734 [INFO Client 1234] : Someone: x (Monk) is now level 99",
            "2026/10/15 05:40:03 1234 abc [INFO Client 1234] : You have entered Clearfell.",
        ] {
            assert_eq!(parse(chat), None, "{chat}");
        }
    }

    #[test]
    fn keeps_unfinished_lines() {
        let mut buf = b"x [DEBUG Client 1] Generating level 1 area \"G1_1\" with seed 1\nx [DEBUG Client 1] Generating lev".to_vec();
        assert_eq!(drain_lines(&mut buf).len(), 1);
        buf.extend_from_slice(b"el 2 area \"G1_2\" with seed 2\r\n");
        assert_eq!(drain_lines(&mut buf), [Event::Area { id: "G1_2".into(), level: 2, seed: 2 }]);
        assert!(buf.is_empty());
    }

    #[test]
    fn maps_areas() {
        let a = areas();
        assert_eq!(a["G1_1"].name, "The Riverbank");
        assert!(a["G1_town"].town && Area::campaign("G1_town"));
        assert!(a["MapAzmerianRanges"].map && !Area::campaign("MapAzmerianRanges"));
        assert!(!Area::campaign("Hideout"));
    }

    #[test]
    fn counts_maps() {
        let t = Instant::now();
        let mut m = Maps::default();
        m.enter("MapA", 1, true, t);
        m.enter("HideoutFelled", 0, false, t + Duration::from_secs(60));
        m.enter("MapA", 1, true, t + Duration::from_secs(70));
        m.enter("MapB", 2, true, t + Duration::from_secs(300));
        m.enter("MapA", 3, true, t + Duration::from_secs(500));
        assert_eq!(m.count, 3);
        assert_eq!(m.average(), Some(Duration::from_secs(250)));
        assert_eq!(penalty(10, 12), None);
        assert_eq!(penalty(10, 15), Some(5));
        assert_eq!(penalty(0, 50), None);
    }
}
