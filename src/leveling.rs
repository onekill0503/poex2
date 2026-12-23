//! Leveling guide: each act's zones in order and its permanent rewards, ticked off per character.
//! The zone the game is in (from Client.txt) marks zones visited and highlights where you are.
use crate::theme::{self, ACCENT, AMBER, Btn, FAINT, GOLD_LIGHT, GREEN, LINE, LINE_HI, MUTED, SP_L, SP_M, SP_S, SURFACE, TEXT, button, plated, txt};
use crate::zone::{self, Area, Event, Maps, Now};
use eframe::egui::{self, Color32, Id, Margin, Rect, Sense, Stroke, pos2, vec2};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use std::time::Instant;

#[derive(Deserialize)]
pub struct Act {
    pub act: u32,
    /// Area ids in area-level order.
    pub zones: Vec<String>,
    pub rewards: Vec<Reward>,
}

#[derive(Deserialize)]
pub struct Reward {
    /// None: the wiki doesn't say where.
    pub area: Option<String>,
    pub source: String,
    /// The bonus, or the options to choose from.
    pub bonus: Vec<String>,
    pub choice: bool,
    pub kind: String,
}

impl Reward {
    fn key(&self, act: u32) -> String {
        format!("r{act}:{}", self.source)
    }
}

pub fn acts() -> &'static [Act] {
    static ACTS: OnceLock<Vec<Act>> = OnceLock::new();
    ACTS.get_or_init(|| serde_json::from_slice(&crate::data_file("leveling.json", include_bytes!("../data/leveling.json"))).unwrap_or_default())
}

fn zone_key(id: &str) -> String {
    format!("z:{id}")
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Default, Debug)]
#[serde(default)]
pub struct Progress {
    pub level: u32,
    pub done: BTreeSet<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Saved {
    /// Client.txt set by hand; empty: found from the running game.
    pub client_log: String,
    pub pill: bool,
    /// The next steps card over the game while in the campaign.
    pub overlay: bool,
    /// The character last seen levelling up ("" before any).
    pub character: String,
    pub class: String,
    pub characters: BTreeMap<String, Progress>,
}

impl Default for Saved {
    fn default() -> Self {
        Self { client_log: String::new(), pill: true, overlay: false, character: String::new(), class: String::new(), characters: BTreeMap::new() }
    }
}

fn saved_path() -> Option<std::path::PathBuf> {
    Some(crate::config::path()?.with_file_name("leveling-progress.json"))
}

#[derive(Default)]
pub struct Guide {
    pub saved: Saved,
    pub now: Option<Now>,
    pub maps: Maps,
    /// The act shown on the page; None follows the game.
    pick: Option<u32>,
    /// Saved to disk on change (off in tests and mock mode).
    persist: bool,
}

/// `act`'s rewards in route order; rewards with no known area go last.
fn in_route(act: &'static Act) -> Vec<&'static Reward> {
    let mut v: Vec<_> = act.rewards.iter().collect();
    v.sort_by_key(|r| r.area.as_deref().and_then(|a| act.zones.iter().position(|z| z == a)).unwrap_or(usize::MAX));
    v
}

impl Guide {
    pub fn load() -> Self {
        let saved: Saved = saved_path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        *zone::OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()) = saved.client_log.clone();
        Self { saved, persist: true, ..Default::default() }
    }

    fn save(&self) {
        if !self.persist {
            return;
        }
        let Some(path) = saved_path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&path, serde_json::to_vec_pretty(&self.saved).unwrap_or_default()) {
            eprintln!("poex2: cannot save {}: {e}", path.display());
        }
    }

    fn progress(&self) -> Option<&Progress> {
        self.saved.characters.get(&self.saved.character)
    }

    fn progress_mut(&mut self) -> &mut Progress {
        self.saved.characters.entry(self.saved.character.clone()).or_default()
    }

    fn done(&self, key: &str) -> bool {
        self.progress().is_some_and(|p| p.done.contains(key))
    }

    fn toggle(&mut self, key: String) {
        let d = &mut self.progress_mut().done;
        if !d.remove(&key) {
            d.insert(key);
        }
        self.save();
    }

    pub fn char_level(&self) -> u32 {
        self.progress().map_or(0, |p| p.level)
    }

    /// The guide's step for an area: the act's zone with the same name (the game has variants of
    /// some areas under other ids).
    fn step(id: &str) -> Option<(u32, &'static str)> {
        let a = zone::areas().get(id).filter(|_| Area::campaign(id))?;
        let act = acts().iter().find(|g| g.act == a.act)?;
        let z = act.zones.iter().find(|z| zone::areas().get(*z).is_some_and(|b| b.name == a.name))?;
        Some((act.act, z.as_str()))
    }

    pub fn on_event(&mut self, e: Event) {
        match e {
            Event::Area { id, level, seed } => {
                let area = zone::areas().get(&id).cloned();
                let at = Instant::now();
                self.maps.enter(&id, seed, area.as_ref().is_some_and(|a| a.map), at);
                if let Some((_, z)) = Self::step(&id)
                    && self.progress_mut().done.insert(zone_key(z))
                {
                    self.save();
                }
                self.now = Some(Now { id, level, area, since: at });
            }
            Event::Level { name, class, level } => {
                self.saved.character = name;
                self.saved.class = class;
                self.progress_mut().level = level;
                self.save();
            }
        }
    }

    /// The act the game is in, if it is in the campaign.
    fn current_act(&self) -> Option<u32> {
        self.now.as_ref().and_then(|n| Self::step(&n.id)).map(|(a, _)| a)
    }

    fn here(&self) -> Option<&'static str> {
        self.now.as_ref().and_then(|n| Self::step(&n.id)).map(|(_, z)| z)
    }

    /// Up to `n` zones after the current one and rewards of its act still to get.
    fn next_steps(&self, n: usize) -> Option<(u32, Vec<String>, Vec<&'static Reward>)> {
        let act = acts().iter().find(|g| Some(g.act) == self.current_act())?;
        let here = self.here()?;
        let at = act.zones.iter().position(|z| z == here).unwrap_or(0);
        let zones = act.zones[at + 1..].iter().filter(|z| !self.done(&zone_key(z))).take(n).filter_map(|z| zone::areas().get(z)).map(|a| a.name.clone()).collect();
        let rewards = in_route(act).into_iter().filter(|r| !self.done(&r.key(act.act))).take(n).collect();
        Some((act.act, zones, rewards))
    }

    /// Where the player is in `act`'s route, when they are in that act.
    fn at(&self, act: &Act) -> Option<usize> {
        self.here().and_then(|h| act.zones.iter().position(|z| z == h))
    }

    /// A zone behind the player in their act: walked past, entered or not.
    fn passed(&self, act: &Act, i: usize) -> bool {
        self.at(act).is_some_and(|at| i < at)
    }

    /// In `act`: the next zone not yet entered, the untaken rewards of the zone the player is in,
    /// and the next untaken reward ahead in route order (rewards with no known area count as ahead).
    fn next_up(&self, act: &'static Act) -> (Option<&'static str>, Vec<&'static Reward>, Option<&'static Reward>) {
        let at = self.at(act);
        let from = at.map_or(0, |i| i + 1);
        let zone = act.zones[from..].iter().find(|z| !self.done(&zone_key(z))).map(String::as_str);
        let pos = |r: &Reward| r.area.as_deref().and_then(|a| act.zones.iter().position(|z| z == a));
        let open: Vec<_> = in_route(act).into_iter().filter(|r| !self.done(&r.key(act.act))).collect();
        let here = open.iter().copied().filter(|r| at.is_some() && pos(r) == at).collect();
        let ahead = open.into_iter().find(|r| pos(r).is_none_or(|i| at.is_none_or(|at| i > at)));
        (zone, here, ahead)
    }

    /// Rewards not ticked in zones behind the player, with how many zones back.
    fn missed(&self, act: &'static Act) -> Vec<(&'static Reward, usize)> {
        let Some(at) = self.at(act) else { return Vec::new() };
        in_route(act)
            .into_iter()
            .filter(|r| !self.done(&r.key(act.act)))
            .filter_map(|r| Some((r, at - act.zones.iter().position(|z| Some(z.as_str()) == r.area.as_deref()).filter(|&i| i < at)?)))
            .collect()
    }

    /// Over the game: the zone pill after a zone change and, if on, the next-steps card.
    pub fn draw_overlay(&self, ctx: &egui::Context, below: Option<Rect>) {
        if self.saved.pill
            && let Some(now) = &self.now
        {
            zone::draw_pill(ctx, now, self.char_level(), &self.maps, below);
        }
        if !self.saved.overlay {
            return;
        }
        let Some((act, zones, rewards)) = self.next_steps(3) else { return };
        let at = ctx.content_rect().left_top() + vec2(16.0, 96.0);
        egui::Area::new(Id::unique("leveling_card")).order(egui::Order::Foreground).interactable(false).fixed_pos(at).show(ctx, |ui| {
            egui::Frame::new().fill(SURFACE.gamma_multiply(0.92)).stroke(Stroke::new(1.0, LINE_HI)).corner_radius(4).inner_margin(Margin::symmetric(12, 9)).show(ui, |ui| {
                ui.set_max_width(260.0);
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(theme::caps(&format!("Act {act} · next"), 10.5));
                for z in &zones {
                    ui.label(txt(format!("\u{203A} {z}"), 12.5, TEXT));
                }
                if zones.is_empty() {
                    ui.label(txt("Every zone of this act visited", 12.0, FAINT));
                }
                for r in rewards {
                    let place = r.area.as_deref().and_then(|a| zone::areas().get(a)).map_or(String::new(), |a| format!(" · {}", a.name));
                    ui.add(egui::Label::new(txt(format!("{}{place}", short(r)), 11.5, kind_color(&r.kind))).wrap());
                }
            });
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        let follow = self.current_act().unwrap_or(1);
        let shown = self.pick.unwrap_or(follow);
        ui.horizontal(|ui| {
            for g in acts() {
                let got = g.rewards.iter().filter(|r| self.done(&r.key(g.act))).count();
                let label = format!("Act {}", g.act);
                if theme::tab(ui, &label, Some(g.rewards.len() - got), g.act == shown, 13.5).on_hover_text(format!("{got} of {} rewards collected", g.rewards.len())).clicked() {
                    self.pick = (g.act != follow).then_some(g.act);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, "Reset", Btn::Ghost, self.progress().is_some_and(|p| !p.done.is_empty()), 0.0).on_hover_text("Clear this character's ticks").clicked() {
                    self.progress_mut().done.clear();
                    self.save();
                }
                let who = match (self.saved.character.as_str(), self.saved.class.as_str()) {
                    ("", _) => "Character: seen at the next level-up".to_string(),
                    (n, "") => format!("Character: {n} · Level {}", self.char_level()),
                    (n, c) => format!("Character: {n} ({c}) · Level {}", self.char_level()),
                };
                ui.label(txt(who, 12.5, MUTED));
            });
        });
        ui.add_space(SP_M);
        let Some(act) = acts().iter().find(|g| g.act == shown) else {
            theme::status(ui, theme::RED, "Leveling data could not be read.");
            return;
        };
        self.next_strip(ui, act);
        ui.add_space(SP_M);
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            let wide = ui.available_width() >= 760.0;
            if wide {
                ui.columns(2, |c| {
                    self.route(&mut c[0], act);
                    self.rewards(&mut c[1], act);
                });
            } else {
                self.route(ui, act);
                ui.add_space(SP_L);
                self.rewards(ui, act);
            }
            ui.add_space(SP_L);
            self.log_settings(ui);
        });
    }

    fn next_strip(&mut self, ui: &mut egui::Ui, act: &'static Act) {
        let (zone, here, reward) = self.next_up(act);
        let level = self.char_level();
        let mut tick = None;
        egui::Frame::new().fill(theme::WELL).stroke(Stroke::new(1.0, LINE_HI)).corner_radius(2).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for r in &here {
                let place = r.area.as_deref().and_then(|a| zone::areas().get(a)).map_or(String::new(), |a| format!(" \u{2014} {}", a.name));
                ui.horizontal(|ui| {
                    caption(ui, "Now");
                    let resp = ui.add(egui::Label::new(txt(format!("Get {} here{place}", short(r)), 13.0, kind_color(&r.kind))).wrap().sense(Sense::click()));
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("In the zone you are in. Click to tick it once you have it.").clicked() {
                        tick = Some(r.key(act.act));
                    }
                });
            }
            ui.horizontal(|ui| {
                caption(ui, "Next");
                match zone.and_then(|z| zone::areas().get(z)) {
                    Some(a) => {
                        ui.label(txt(format!("Go to {}", a.name), 13.0, GOLD_LIGHT));
                        if !a.town {
                            ui.label(txt(format!("Lv {}", a.level), 11.5, FAINT));
                        }
                        if !a.town && zone::under(level, a.level) {
                            ui.label(txt(format!("Under-levelled: you're {level}, zone is {}", a.level), 11.5, AMBER));
                        }
                    }
                    None => {
                        ui.label(txt(format!("Every zone of act {} visited", act.act), 13.0, MUTED));
                    }
                }
            });
            if let Some(r) = reward {
                let place = r.area.as_deref().and_then(|a| zone::areas().get(a)).map_or(String::new(), |a| format!(" in {}", a.name));
                ui.horizontal(|ui| {
                    caption(ui, "Then");
                    ui.add(egui::Label::new(txt(format!("Get {}{place}", short(r)), 12.5, kind_color(&r.kind))).wrap());
                });
            }
            for (i, (r, back)) in self.missed(act).into_iter().enumerate() {
                let place = r.area.as_deref().and_then(|a| zone::areas().get(a)).map_or(String::new(), |a| a.name.clone());
                let text = format!("{} ({place}, {back} zone{} back)", short(r), if back > 1 { "s" } else { "" });
                ui.horizontal(|ui| {
                    caption(ui, if i == 0 { "Missed" } else { "" });
                    let resp = ui.add(egui::Label::new(txt(text, 12.0, MUTED)).wrap().sense(Sense::click()));
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Behind you and not ticked. Click to tick it if you have it.").clicked() {
                        tick = Some(r.key(act.act));
                    }
                });
            }
        });
        if let Some(k) = tick {
            self.toggle(k);
        }
    }

    fn route(&mut self, ui: &mut egui::Ui, act: &'static Act) {
        theme::subheading(ui, "Route", 0.0);
        ui.horizontal(|ui| {
            let (d, _) = ui.allocate_exact_size(vec2(8.0, 12.0), Sense::hover());
            theme::diamond(ui.painter(), d.center(), 3.0, theme::BRONZE);
            ui.add(egui::Label::new(txt("waypoint  \u{b7}  Lv = area level  \u{b7}  zones tick when you enter them, small dot = passed", 11.0, FAINT)).wrap());
        });
        ui.add_space(SP_S);
        let here = self.here();
        for (i, z) in act.zones.iter().enumerate() {
            let Some(a) = zone::areas().get(z) else { continue };
            let key = zone_key(z);
            let done = self.done(&key);
            let passed = !done && self.passed(act, i);
            let current = here == Some(z.as_str());
            let rewards = act.rewards.iter().filter(|r| r.area.as_deref() == Some(z.as_str())).count();
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
            let p = ui.painter();
            if current {
                theme::wash(p, r, ACCENT.gamma_multiply(0.16));
            } else if resp.hovered() {
                p.rect_filled(r, 2, Color32::from_rgba_unmultiplied(255, 230, 180, 6));
            }
            p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, LINE));
            let c = pos2(r.left() + 10.0, r.center().y);
            if done {
                p.circle_filled(c, 4.0, GREEN.gamma_multiply(0.8));
            } else if passed {
                p.circle_filled(c, 3.0, FAINT);
            } else {
                p.circle_stroke(c, 4.0, Stroke::new(1.2, if current { ACCENT } else { FAINT }));
            }
            let color = if current { GOLD_LIGHT } else if done || passed { MUTED } else { TEXT };
            let g = p.layout_no_wrap(a.name.clone(), egui::FontId::proportional(13.0), color);
            p.galley(pos2(r.left() + 24.0, r.center().y - g.size().y / 2.0), g, color);
            // A town's area level in the data is the act's highest, not where it sits in the route.
            let lvl = p.layout_no_wrap(if a.town { "town".into() } else { format!("Lv {}", a.level) }, egui::FontId::proportional(11.5), FAINT);
            p.galley(pos2(r.right() - 6.0 - lvl.size().x, r.center().y - lvl.size().y / 2.0), lvl.clone(), FAINT);
            let mut x = r.right() - 14.0 - lvl.size().x;
            if a.waypoint {
                theme::diamond(p, pos2(x - 3.0, r.center().y), 3.0, theme::BRONZE);
                x -= 12.0;
            }
            let tip = format!(
                "{}{}Click to tick or untick. Zones you enter are ticked.",
                if a.waypoint { "Waypoint. " } else { "" },
                if current { "You are here. " } else if passed { "Passed: behind you, not entered. " } else { "" }
            );
            if rewards > 0 {
                let g = p.layout_no_wrap(format!("{rewards} reward{}", if rewards > 1 { "s" } else { "" }), egui::FontId::proportional(11.0), AMBER);
                p.galley(pos2(x - g.size().x, r.center().y - g.size().y / 2.0), g, AMBER);
            }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked() {
                self.toggle(key);
            }
        }
    }

    fn rewards(&mut self, ui: &mut egui::Ui, act: &'static Act) {
        theme::subheading(ui, "Permanent rewards", 0.0);
        ui.add_space(SP_S);
        if act.rewards.is_empty() {
            ui.label(txt("No permanent rewards listed for this act.", 12.5, FAINT));
        }
        for r in in_route(act) {
            let key = r.key(act.act);
            let done = self.done(&key);
            let resp = plated(ui, Margin::symmetric(12, 8), |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.horizontal(|ui| {
                    let (c, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    let p = ui.painter();
                    p.rect_stroke(c, 2, Stroke::new(1.2, if done { GREEN } else { FAINT }), egui::StrokeKind::Inside);
                    if done {
                        p.line(vec![c.left_center() + vec2(3.0, 0.0), c.center_bottom() + vec2(-1.0, -3.5), c.right_top() + vec2(-3.0, 3.0)], Stroke::new(1.6, GREEN));
                    }
                    theme::tag(ui, &r.kind, kind_color(&r.kind), if done { 0.3 } else { 1.0 }, false);
                    let place = r.area.as_deref().and_then(|a| zone::areas().get(a)).map_or("Area not named on the wiki".to_string(), |a| a.name.clone());
                    ui.label(txt(place, 12.0, if r.area.is_some() { MUTED } else { FAINT }));
                });
                let c = if done { MUTED } else { TEXT };
                if r.choice {
                    ui.label(txt("Choose one:", 11.5, FAINT));
                }
                for b in &r.bonus {
                    ui.add(egui::Label::new(txt(if r.choice { format!("\u{2022} {b}") } else { b.clone() }, 12.5, c)).wrap());
                }
                ui.add(egui::Label::new(txt(&r.source, 11.5, FAINT)).wrap());
            });
            let hit = ui.interact(resp.response.rect, Id::unique(("reward", &key)), Sense::click());
            if hit.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Click to tick or untick").clicked() {
                self.toggle(key);
            }
            ui.add_space(SP_S);
        }
    }

    fn log_settings(&mut self, ui: &mut egui::Ui) {
        plated(ui, Margin::symmetric(16, 12), |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            theme::subheading(ui, "Client.txt", 0.0);
            let reading = zone::READING.lock().unwrap_or_else(|e| e.into_inner()).clone();
            match reading {
                Some(p) => ui.add(egui::Label::new(txt(format!("Reading {}", p.display()), 12.0, MUTED)).wrap()),
                None => ui.add(egui::Label::new(txt("Not found yet. Start the game, or set the path to its logs\\Client.txt.", 12.0, AMBER)).wrap()),
            };
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 8.0).max(120.0);
                if theme::input(ui, &mut self.saved.client_log, Id::unique("client_log"), "Client.txt path (empty: find it)", w).changed() {
                    *zone::OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()) = self.saved.client_log.clone();
                    self.save();
                }
            });
            for (label, on) in [("Zone name and level at the top of the game on each zone change", 0), ("Next steps card over the game in the campaign", 1)] {
                ui.horizontal(|ui| {
                    let v = if on == 0 { &mut self.saved.pill } else { &mut self.saved.overlay };
                    if theme::switch(ui, v).changed() {
                        self.save();
                    }
                    ui.label(txt(label, 12.5, TEXT));
                });
            }
            if self.maps.count > 0 {
                let avg = self.maps.average().map_or(String::new(), |d| format!(", {}:{:02} each on average", d.as_secs() / 60, d.as_secs() % 60));
                ui.label(txt(format!("{} maps this session{avg}", self.maps.count), 12.0, FAINT));
            }
        });
    }
}

/// The fixed-width caption column of the Next strip, so its lines share one indent.
fn caption(ui: &mut egui::Ui, text: &str) {
    ui.allocate_ui_with_layout(vec2(58.0, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_width(58.0);
        ui.label(theme::caps(text, 10.5));
    });
}

fn short(r: &Reward) -> String {
    if r.choice { format!("Choice: {}", r.bonus.iter().map(|b| b.rsplit(" - ").next().unwrap_or(b)).collect::<Vec<_>>().join(" or ")) } else { r.bonus.join("; ") }
}

fn kind_color(kind: &str) -> Color32 {
    match kind {
        "passive" => ACCENT,
        "spirit" => Color32::from_rgb(0x9C, 0xB8, 0xE0),
        "resistance" => theme::AMBER,
        "life" => theme::RED,
        "mana" => Color32::from_rgb(0x6F, 0x95, 0xD8),
        _ => MUTED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(id: &str) -> Event {
        Event::Area { id: id.into(), level: 1, seed: 1 }
    }

    #[test]
    fn data_covers_the_campaign() {
        let a = acts();
        assert_eq!(a.iter().map(|g| g.act).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6]);
        assert_eq!(a[0].zones[0], "G1_1");
        assert!(a.iter().all(|g| g.zones.iter().all(|z| zone::areas().contains_key(z))));
        let books = a.iter().flat_map(|g| &g.rewards).filter(|r| r.kind == "passive").count();
        assert_eq!(books * 2, 24, "weapon set points from the campaign");
        assert!(a[0].rewards.iter().any(|r| r.area.as_deref() == Some("G1_2") && r.bonus == ["+10% to Cold Resistance"]));
    }

    #[test]
    fn follows_the_game() {
        let mut g = Guide::default();
        g.on_event(area("G1_1"));
        g.on_event(area("G1_town"));
        assert!(g.done(&zone_key("G1_1")) && g.done(&zone_key("G1_town")));
        assert_eq!((g.current_act(), g.here()), (Some(1), Some("G1_town")));
        let (act, zones, rewards) = g.next_steps(3).unwrap();
        assert_eq!((act, zones.len()), (1, 3));
        assert!(!zones.contains(&"The Riverbank".to_string()));
        assert_eq!(rewards.len(), 3);
        // A variant id of a zone ticks the guide's zone of that name.
        g.on_event(area("G2_3a"));
        assert!(g.done(&zone_key("G2_3")));
        let (z, _, r) = g.next_up(&acts()[1]);
        assert!(z.is_some_and(|z| z != "G2_3") && r.is_some());
        // In Freythorn: earlier zones are passed, untaken rewards behind are missed, NEXT looks ahead.
        g.on_event(area("G1_12"));
        let a1 = &acts()[0];
        assert!(g.passed(a1, 2) && !g.passed(a1, 12));
        let missed: Vec<_> = g.missed(a1).iter().map(|(r, back)| (r.area.as_deref(), *back)).collect();
        assert_eq!(missed, [(Some("G1_2"), 9), (Some("G1_11"), 1)]);
        let (z, here, r) = g.next_up(a1);
        assert_eq!(z, Some("G1_13_1"));
        assert_eq!(here.iter().map(|r| r.area.as_deref()).collect::<Vec<_>>(), [Some("G1_12")]);
        assert!(r.is_some_and(|r| r.area.as_deref() != Some("G1_12")));
        // Rewards follow the route.
        let order: Vec<_> = in_route(a1).iter().map(|r| r.area.as_ref().and_then(|a| a1.zones.iter().position(|z| z == a)).unwrap_or(usize::MAX)).collect();
        assert!(order.is_sorted());
        assert!(zone::under(9, 12) && !zone::under(9, 11) && !zone::under(0, 12));
        g.on_event(area("MapAzmerianRanges"));
        assert_eq!(g.current_act(), None);
        assert!(g.next_steps(3).is_none());
        // Progress is per character.
        g.on_event(Event::Level { name: "Runner".into(), class: "Monk".into(), level: 5 });
        assert_eq!((g.char_level(), g.saved.class.as_str()), (5, "Monk"));
        let (z, _, _) = g.next_up(&acts()[0]);
        assert_eq!(z, Some("G1_1"));
        assert!(!g.done(&zone_key("G1_1")));
        let key = acts()[0].rewards[0].key(1);
        g.toggle(key.clone());
        assert!(g.done(&key));
        g.toggle(key.clone());
        assert!(!g.done(&key));
    }

    #[test]
    fn saved_round_trips() {
        let mut s = Saved::default();
        s.characters.entry("Runner".into()).or_default().done.insert("z:G1_1".into());
        let back: Saved = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        assert!(serde_json::from_str::<Saved>("{}").unwrap().pill);
    }

    #[test]
    fn page_text_never_overlaps() {
        let ctx = egui::Context::default();
        theme::apply_theme(&ctx);
        let mut g = Guide::default();
        g.on_event(area("G1_12"));
        g.on_event(Event::Level { name: "Runner".into(), class: "Monk".into(), level: 11 });
        g.on_event(area("G1_12"));
        g.toggle(acts()[0].rewards[1].key(1));
        g.saved.overlay = true;
        let mut o = ctx.run_ui(Default::default(), |ui| g.draw_overlay(ui.ctx(), None));
        for _ in 0..2 {
            o.textures_delta.clear();
            o = ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 900.0))), ..Default::default() }, |ui| g.draw_overlay(ui.ctx(), None));
        }
        o.textures_delta.clear();
        let shown: Vec<String> = o.shapes.iter().filter_map(|s| match &s.shape { egui::Shape::Text(t) => Some(t.galley.text().to_string()), _ => None }).collect();
        assert!(shown.iter().any(|t| t == "Freythorn") && shown.iter().any(|t| t.contains("Ogham Farmlands")), "{shown:?}");
        for size in [vec2(700.0, 900.0), vec2(1180.0, 900.0)] {
            for act in [1, 4] {
                g.pick = Some(act);
                let rect = Rect::from_min_size(egui::Pos2::ZERO, size);
                let mut out = None;
                for _ in 0..3 {
                    let mut o = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ui| g.show(ui));
                    o.textures_delta.clear();
                    out = Some(o);
                }
                let texts: Vec<Rect> = out.unwrap().shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Text(t) if !t.galley.text().is_empty())).map(|s| s.shape.visual_bounding_rect().intersect(s.clip_rect)).filter(|r| r.is_positive()).collect();
                assert!(texts.len() > 20, "{size:?} act {act}: {}", texts.len());
                for (i, a) in texts.iter().enumerate() {
                    for b in &texts[i + 1..] {
                        assert!(!a.shrink(1.0).intersects(b.shrink(1.0)), "{size:?} act {act}: {a:?} overlaps {b:?}");
                    }
                }
            }
        }
    }
}
