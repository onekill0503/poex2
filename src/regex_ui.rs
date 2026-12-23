//! Regex page: pick mods to want / avoid and copy the generated stash or vendor search string.
//! Copying writes to the clipboard only; nothing is sent to the game.
use crate::theme::{
    self, ACCENT, AMBER, Btn, FAINT, GREEN, LINE, MUTED, RED, SP_M, TEXT, WELL, bold, button, heading, plated,
    row_hover, semi, txt, value_chip,
};
use eframe::egui::{self, Align, Color32, Id, Key, Layout, Margin, Rect, Sense, Shape, Stroke, UiBuilder, pos2, vec2};
use poex2_regex::{Category, Choice, Kind, MAX_LEN, Mod, ModList, Mode, Output, Preset, Presets, Selection, Threshold, Warning};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const COPIED_FOR: Duration = Duration::from_millis(1500);

#[derive(Default)]
struct Picks {
    choice: BTreeMap<String, Choice>,
    /// Threshold text per mod id ("≥ N" chip); empty or unparsable means none.
    min: BTreeMap<String, String>,
    mode: Mode,
}

enum Edit {
    None,
    Naming(String),
    Renaming { old: String, name: String },
    ConfirmDelete(String),
}

pub struct RegexUi {
    cat: Category,
    lists: Vec<ModList>,
    picks: Vec<Picks>,
    filter: String,
    out: Option<Output>,
    presets: Presets,
    /// None: presets live in memory only.
    path: Option<PathBuf>,
    edit: Edit,
    active: Option<String>,
    /// Message for the preset strip and whether it is an error.
    note: Option<(String, bool)>,
    copied: Option<Instant>,
    saved: Option<Instant>,
    copy_error: Option<String>,
}

/// Selections and thresholds in a fixed order, so a preset compares equal to the same picks.
fn normalized(mut s: Vec<Selection>, mut t: Vec<Threshold>, m: Mode) -> (Vec<Selection>, Vec<Threshold>, Mode) {
    s.sort_by(|a, b| a.mod_id.cmp(&b.mod_id));
    t.sort_by(|a, b| a.mod_id.cmp(&b.mod_id));
    (s, t, m)
}

fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.into() } else { format!("{}\u{2026}", s.chars().take(n - 1).collect::<String>()) }
}

fn index(c: Category) -> usize {
    Category::ALL.iter().position(|x| *x == c).unwrap_or(0)
}

fn label(c: Category) -> &'static str {
    match c {
        Category::Waystone => "Waystone",
        Category::Vendor => "Vendor",
        Category::Tablet => "Tablet",
        Category::Relic => "Relic",
    }
}

fn copy_to_clipboard(text: &str) -> Result<(), String> {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).map_err(|e| e.to_string())
}

impl RegexUi {
    pub fn new() -> Self {
        let path = poex2_regex::default_path();
        let (presets, note) = match path.as_ref().map(Presets::load) {
            Some(Ok(p)) => (p, None),
            Some(Err(e)) => (Presets::default(), Some((format!("Cannot read presets: {e}"), true))),
            None => (Presets::default(), None),
        };
        Self {
            cat: Category::Waystone,
            lists: Category::ALL.iter().map(|c| ModList::builtin(*c)).collect(),
            picks: Category::ALL.iter().map(|_| Picks::default()).collect(),
            filter: String::new(),
            out: None,
            presets,
            path,
            edit: Edit::None,
            active: None,
            note,
            copied: None,
            saved: None,
            copy_error: None,
        }
    }

    /// Keep presets in memory only (screenshots, tests).
    pub fn without_storage(mut self) -> Self {
        self.path = None;
        self.presets = Presets::default();
        self.note = None;
        self
    }

    pub fn set_category(&mut self, c: Category) {
        if self.cat != c {
            self.cat = c;
            self.filter.clear();
            self.edit = Edit::None;
            self.active = None;
            self.changed();
        }
    }

    /// Pick from a spec: `id` wants, `id!` avoids, `id>=70` wants with a minimum.
    pub fn pick(&mut self, spec: &str) {
        let spec = spec.trim();
        let p = &mut self.picks[index(self.cat)];
        if let Some(id) = spec.strip_suffix('!') {
            p.choice.insert(id.into(), Choice::Avoid);
        } else if let Some((id, n)) = spec.split_once(">=") {
            p.choice.insert(id.into(), Choice::Want);
            p.min.insert(id.into(), n.into());
        } else if !spec.is_empty() {
            p.choice.insert(spec.into(), Choice::Want);
        }
        self.changed();
    }

    /// Save the current picks as a named preset of the current category.
    pub fn save_preset(&mut self, name: &str) -> Result<(), String> {
        let (sels, thr, mode) = self.request();
        self.presets.add(Preset::new(name, self.cat, sels, thr, mode)).map_err(|e| e.to_string())?;
        self.active = Some(name.into());
        self.persist();
        Ok(())
    }

    /// Replace the stored picks of preset `name` with the current ones, keeping its place.
    fn update_preset(&mut self, name: &str) {
        let (sels, thr, mode) = self.request();
        let all: Vec<Preset> = self.presets.list(self.cat).into_iter().cloned().collect();
        for p in &all {
            let _ = self.presets.delete(self.cat, &p.name);
        }
        for mut p in all {
            if p.name == name {
                (p.selections, p.thresholds, p.mode) = (sels.clone(), thr.clone(), mode);
            }
            let _ = self.presets.add(p);
        }
        self.persist();
    }

    /// The loaded preset, when the picks no longer match it.
    fn modified(&self) -> Option<String> {
        let name = self.active.as_ref()?;
        let p = self.presets.get(self.cat, name)?;
        let (s, t, m) = self.request();
        let now = normalized(s, t, m);
        (now != normalized(p.selections.clone(), p.thresholds.clone(), p.mode)).then(|| name.clone())
    }

    /// Open the inline name field with a free default name.
    pub fn start_naming(&mut self) {
        let n = (1..).map(|i| format!("{} {i}", label(self.cat))).find(|n| self.presets.get(self.cat, n).is_none()).unwrap_or_default();
        self.edit = Edit::Naming(n);
        self.note = None;
    }

    fn mark_saved(&mut self, ctx: &egui::Context) {
        self.saved = Some(Instant::now());
        // One repaint to drop the "Saved" state; no loop.
        ctx.request_repaint_after(COPIED_FOR);
    }

    fn request(&self) -> (Vec<Selection>, Vec<Threshold>, Mode) {
        let p = &self.picks[index(self.cat)];
        let sels = p.choice.iter().map(|(id, c)| Selection { mod_id: id.clone(), choice: *c }).collect();
        let thr = p
            .min
            .iter()
            .filter(|(id, _)| p.choice.get(*id) == Some(&Choice::Want))
            .filter_map(|(id, v)| Some(Threshold { mod_id: id.clone(), min: v.trim().parse().ok()? }))
            .collect();
        (sels, thr, p.mode)
    }

    fn changed(&mut self) {
        self.out = None;
    }

    fn output(&mut self) -> &Output {
        if self.out.is_none() {
            let (sels, thr, mode) = self.request();
            self.out = Some(poex2_regex::generate(&self.lists[index(self.cat)], &sels, &thr, mode));
        }
        self.out.get_or_insert_with(Output::default)
    }

    fn persist(&mut self) {
        let Some(path) = &self.path else { return };
        self.note = self.presets.save(path).err().map(|e| (format!("Could not save presets: {e}"), true));
    }

    fn load_preset(&mut self, name: &str) {
        let Some(pr) = self.presets.get(self.cat, name).cloned() else { return };
        let p = &mut self.picks[index(self.cat)];
        p.choice = pr.selections.iter().map(|s| (s.mod_id.clone(), s.choice)).collect();
        p.min = pr.thresholds.iter().map(|t| (t.mod_id.clone(), t.min.to_string())).collect();
        for t in &pr.thresholds {
            p.choice.insert(t.mod_id.clone(), Choice::Want);
        }
        p.mode = pr.mode;
        self.active = Some(name.into());
        self.changed();
    }

    fn clear(&mut self) {
        self.picks[index(self.cat)] = Picks::default();
        self.active = None;
        self.changed();
    }

    /// Draws the page: categories and presets across the top, the mod list on the left and the
    /// result, always visible, on the right.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 6.0;
        self.tabs(ui);
        ui.add_space(4.0);
        let avail = ui.available_rect_before_wrap();
        let side = (avail.width() * 0.4).clamp(240.0, 320.0);
        let left = Rect::from_min_max(avail.min, pos2(avail.right() - side - 16.0, avail.bottom()));
        let right = Rect::from_min_max(pos2(avail.right() - side, avail.top()), avail.max);
        theme::plate(ui.painter(), left);
        ui.scope_builder(UiBuilder::new().max_rect(left.shrink2(vec2(12.0, 12.0))), |ui| {
            self.filter_row(ui);
            ui.add_space(4.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.mod_list(ui));
        });
        ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
            self.result_bar(ui);
            ui.add_space(SP_M);
            plated(ui, Margin { left: 12, right: 12, top: 12, bottom: 12 }, |ui| {
                ui.set_width(ui.available_width());
                self.preset_list(ui);
            });
            ui.add_space(SP_M);
            for tip in ["Click a mod once to want it, again to avoid it, a third time to clear it.", "Rows with a number take a minimum.", "\u{25C6} Red diamond: a dangerous mod that makes the map harder."] {
                ui.add(egui::Label::new(txt(tip, 11.5, FAINT)).wrap());
            }
        });
        ui.advance_cursor_after_rect(avail);
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            for c in Category::ALL {
                if theme::tab(ui, label(c), None, self.cat == c, 15.0).clicked() {
                    self.set_category(c);
                }
            }
        });
    }

    /// Saved presets of this category: click to load, "⋯" (or right-click) to rename or delete.
    fn preset_list(&mut self, ui: &mut egui::Ui) {
        let all: Vec<(String, usize)> = self.presets.list(self.cat).iter().map(|p| (p.name.clone(), p.selections.len())).collect();
        let modified = self.modified();
        heading(ui, &if all.is_empty() { "Presets".to_string() } else { format!("Presets  {}", all.len()) });
        ui.add_space(theme::SP_XS);
        if let Some((msg, err)) = &self.note {
            ui.add(egui::Label::new(txt(msg, 11.0, if *err { RED } else { MUTED })).wrap());
        }
        if all.is_empty() {
            ui.add(egui::Label::new(txt("No saved presets yet \u{2014} pick mods and press Save preset.", 11.5, FAINT)).wrap());
            return;
        }
        let mut load = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        for (n, picks) in &all {
            let id = Id::unique(("regex_preset", index(self.cat), n));
            if let Edit::Renaming { old, name } = &mut self.edit
                && old == n
            {
                let r = ui.add(egui::TextEdit::singleline(name).id(id.with("rename")).font(semi(12.0)).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 5)));
                if !r.has_focus() && !r.lost_focus() {
                    r.request_focus();
                }
                if r.lost_focus() {
                    let (old, new) = (old.clone(), name.trim().to_string());
                    if ui.input(|i| i.key_pressed(Key::Enter)) && !new.is_empty() {
                        match self.presets.rename(self.cat, &old, &new) {
                            Ok(()) => {
                                if self.active.as_deref() == Some(old.as_str()) {
                                    self.active = Some(new);
                                }
                                self.persist();
                            }
                            Err(e) => self.note = Some((e.to_string(), true)),
                        }
                    }
                    self.edit = Edit::None;
                }
                continue;
            }
            if let Edit::ConfirmDelete(d) = &self.edit
                && d == n
            {
                let n = n.clone();
                egui::Frame::new().fill(RED.gamma_multiply(0.08)).stroke(Stroke::new(1.0, RED.gamma_multiply(0.25))).corner_radius(2).inner_margin(Margin::symmetric(10, 5)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(txt(format!("Delete \u{201C}{}\u{201D}?", short(&n, 18)), 12.0, TEXT));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add(egui::Button::new(txt("Keep", 11.5, MUTED)).frame(false)).clicked() {
                                self.edit = Edit::None;
                            }
                            if ui.add(egui::Button::new(bold("Delete", 11.5, RED)).frame(false)).clicked() {
                                let _ = self.presets.delete(self.cat, &n);
                                if self.active.as_deref() == Some(n.as_str()) {
                                    self.active = None;
                                }
                                self.edit = Edit::None;
                                self.persist();
                            }
                        });
                    });
                });
                continue;
            }
            let on = self.active.as_deref() == Some(n.as_str());
            let changed = on && modified.is_some();
            let hov = row_hover(ui, id);
            let bg = ui.painter().add(Shape::Noop);
            let mut menu = None;
            let resp = ui
                .scope_builder(UiBuilder::new().id_salt(id).sense(Sense::click()), |ui| {
                    egui::Frame::new().inner_margin(Margin { left: 12, right: 4, top: 4, bottom: 4 }).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.set_min_height(20.0);
                            ui.label(if on { bold(short(n, 22), 12.5, TEXT) } else { txt(short(n, 22), 12.5, MUTED.lerp_to_gamma(TEXT, hov)) });
                            ui.label(txt(if changed { "edited".to_string() } else { format!("{picks} mod{}", if *picks == 1 { "" } else { "s" }) }, 11.0, if changed { AMBER } else { FAINT }));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                // Kebab: three painted dots in a frameless button that opens the menu.
                                let kebab = egui::Button::new("").frame(false).min_size(vec2(24.0, 20.0));
                                let (mr, _) = egui::containers::menu::MenuButton::from_button(kebab).ui(ui, |ui| {
                                    if ui.button("Rename").clicked() {
                                        menu = Some(false);
                                    }
                                    if ui.button(txt("Delete", 13.0, RED)).clicked() {
                                        menu = Some(true);
                                    }
                                });
                                let c = if mr.hovered() { TEXT } else { MUTED.gamma_multiply(0.5 + 0.5 * hov) };
                                for dx in [-5.0, 0.0, 5.0] {
                                    ui.painter().circle_filled(mr.rect.center() + vec2(dx, 0.0), 1.6, c);
                                }
                                mr.on_hover_text("Rename or delete");
                            });
                        });
                    });
                })
                .response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Load this preset");
            resp.context_menu(|ui| {
                if ui.button("Rename").clicked() {
                    menu = Some(false);
                    ui.close();
                }
                if ui.button(txt("Delete", 13.0, RED)).clicked() {
                    menu = Some(true);
                    ui.close();
                }
            });
            match menu {
                Some(false) => self.edit = Edit::Renaming { old: n.clone(), name: n.clone() },
                Some(true) => self.edit = Edit::ConfirmDelete(n.clone()),
                None => {}
            }
            if resp.clicked() {
                load = Some(n.clone());
            }
            let rect = resp.rect;
            ui.ctx().data_mut(|d| d.insert_temp(id, rect));
            let bar = Rect::from_min_max(pos2(rect.left() + 3.0, rect.top() + 6.0), pos2(rect.left() + 5.0, rect.bottom() - 6.0));
            ui.painter().set(
                bg,
                Shape::Vec(vec![
                    Shape::rect_filled(rect, 0, Color32::from_rgba_unmultiplied(255, 230, 180, (hov * 7.0) as u8)),
                    Shape::rect_filled(bar, 0, if on { ACCENT.gamma_multiply(0.85) } else { Color32::TRANSPARENT }),
                ]),
            );
        }
        if let Some(n) = load {
            self.load_preset(&n);
        }
    }

    fn filter_row(&mut self, ui: &mut egui::Ui) {
        let (p, list) = (&self.picks[index(self.cat)], &self.lists[index(self.cat)]);
        let (want, avoid) = p.choice.iter().filter(|(id, _)| list.get(id.as_str()).is_some()).fold((0, 0), |(w, a), (_, c)| if *c == Choice::Want { (w + 1, a) } else { (w, a + 1) });
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if avoid > 0 {
                    ui.label(txt(format!("{avoid} avoided"), 11.0, RED.gamma_multiply(0.85)));
                }
                if want > 0 {
                    ui.label(txt(format!("{want} wanted"), 11.0, GREEN));
                }
                theme::input(ui, &mut self.filter, Id::unique("regex_filter"), "Filter mods", f32::INFINITY);
            });
        });
    }

    fn mod_list(&mut self, ui: &mut egui::Ui) {
        let i = index(self.cat);
        let needle = self.filter.trim().to_lowercase();
        let list = &self.lists[i];
        let picks = &mut self.picks[i];
        let mut changed = false;
        ui.spacing_mut().item_spacing.y = 0.0;
        for (kind, title) in [(Kind::Property, "Properties"), (Kind::Mod, "Modifiers")] {
            let rows: Vec<&Mod> = list.mods.iter().filter(|m| m.kind == kind && (needle.is_empty() || m.text.to_lowercase().contains(&needle))).collect();
            if rows.is_empty() {
                continue;
            }
            ui.add_space(10.0);
            theme::subheading(ui, title, 12.0);
            ui.add_space(4.0);
            for m in rows {
                changed |= row(ui, m, picks, Id::unique(("regex_row", i, &m.id)));
            }
        }
        if needle.len() > 1 && !list.mods.iter().any(|m| m.text.to_lowercase().contains(&needle)) {
            ui.add_space(10.0);
            ui.vertical_centered(|ui| ui.label(txt("No mod matches that filter.", 12.0, MUTED)));
        }
        if changed {
            self.changed();
        }
    }

    /// Copy (primary) beside Save preset / Update (secondary).
    fn action_row(&self, ui: &mut egui::Ui, out: &Output, copied: bool, copy: &mut bool) -> Option<SaveAction> {
        let mut act = None;
        let picked = !self.picks[index(self.cat)].choice.is_empty();
        let modified = self.modified();
        let saved = self.saved.is_some_and(|t| t.elapsed() < COPIED_FOR);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let t = if copied { "Copied" } else { "Copy" };
                *copy = button(ui, t, Btn::Primary, !out.regex.is_empty(), 92.0).on_hover_text("Copy to the clipboard, then paste into the game's search box").clicked();
                ui.add_space(2.0);
                let label = if saved {
                    "Saved".to_string()
                } else if let Some(n) = &modified {
                    format!("Update \u{201C}{}\u{201D}", short(n, 12))
                } else {
                    "Save preset".to_string()
                };
                let r = button(ui, &label, Btn::Secondary, picked, 0.0);
                let r = if picked {
                    r.on_hover_text(if modified.is_some() { "Overwrite the loaded preset with these picks" } else { "Save these picks to reuse later" })
                } else {
                    r.on_disabled_hover_text("Pick some mods first")
                };
                if r.clicked() && !saved {
                    act = Some(match &modified {
                        Some(n) => SaveAction::Update(n.clone()),
                        None => SaveAction::New,
                    });
                }
            });
        });
        if modified.is_some() && !saved {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if button(ui, "Save as new", Btn::Ghost, true, 0.0).clicked() {
                    act = Some(SaveAction::New);
                }
            });
        }
        act
    }

    fn result_bar(&mut self, ui: &mut egui::Ui) {
        let copied = self.copied.is_some_and(|t| t.elapsed() < COPIED_FOR);
        let out = self.output().clone();
        let mut copy = false;
        let mut clear = false;
        let mut naming = None;
        let mut action = None;
        plated(ui, Margin { left: 12, right: 12, top: 12, bottom: 12 }, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            heading(ui, "Search string");
            egui::Frame::new().fill(WELL).stroke(Stroke::new(1.0, LINE)).corner_radius(2).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(40.0);
                if out.regex.is_empty() {
                    ui.label(txt("Pick mods on the left to build it.", 12.0, FAINT));
                } else {
                    ui.add(egui::Label::new(egui::RichText::new(&out.regex).monospace().color(TEXT)).wrap());
                }
            });
            let len = out.regex.chars().count();
            let over = len > MAX_LEN;
            for w in &out.warnings {
                if let Warning::UnknownMod(id) = w {
                    let mut drop = false;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(txt("One saved pick isn't in this mod list any more and was left out of the string.", 11.0, FAINT));
                        drop = ui.link(txt("Remove it", 11.0, ACCENT)).clicked();
                    });
                    if drop {
                        let p = &mut self.picks[index(self.cat)];
                        p.choice.remove(id);
                        p.min.remove(id);
                        self.changed();
                    }
                    continue;
                }
                let text = match w {
                    Warning::TooLong { len, limit } => format!("Too long for the search box by {} characters. Drop a few picks.", len - limit),
                    Warning::Ambiguous(id) => {
                        let t = self.lists[index(self.cat)].get(id).map_or(id.as_str(), |m| m.text.as_str());
                        format!("\u{201C}{t}\u{201D} can't be told apart from similar mods.")
                    }
                    other => other.to_string(),
                };
                ui.add(egui::Label::new(txt(text, 11.0, if over { RED } else { AMBER })).wrap());
            }
            ui.horizontal(|ui| {
                let c = if over {
                    RED
                } else if len > MAX_LEN * 9 / 10 {
                    AMBER
                } else {
                    MUTED
                };
                ui.label(bold(format!("{len}"), 12.0, c));
                ui.label(txt(format!("/ {MAX_LEN}"), 11.5, FAINT));
                ui.add_space(10.0);
                let p = &mut self.picks[index(self.cat)];
                let tip = "How wanted mods combine: all must be present, or any one of them. Rows with a minimum are always required.";
                ui.label(txt("Match", 11.5, FAINT)).on_hover_text(tip);
                for (m, l) in [(Mode::All, "all"), (Mode::Any, "any")] {
                    if theme::chip(ui, l, None, p.mode == m).on_hover_text(tip).clicked() && p.mode != m {
                        p.mode = m;
                        self.out = None;
                    }
                }
                if let Some(e) = &self.copy_error {
                    ui.label(txt(e, 11.0, RED)).on_hover_text(e);
                }
                if !out.regex.is_empty() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        clear = button(ui, "Clear", Btn::Ghost, true, 0.0).on_hover_text("Clear all picks").clicked();
                    });
                }
            });
            ui.label(txt("all = every wanted mod must match \u{00B7} any = at least one", 11.0, FAINT));
            if let Edit::Naming(name) = &mut self.edit {
                naming = Some(name_row(ui, name));
            } else {
                action = self.action_row(ui, &out, copied, &mut copy);
            }
        });
        match naming {
            Some(NameAction::Save) => {
                if let Edit::Naming(name) = &self.edit {
                    let n = name.trim().to_string();
                    if n.is_empty() {
                        self.note = Some(("Give the preset a name.".into(), true));
                    } else {
                        match self.save_preset(&n) {
                            Ok(()) => {
                                self.edit = Edit::None;
                                self.note = None;
                                self.mark_saved(ui.ctx());
                            }
                            Err(e) => self.note = Some((e, true)),
                        }
                    }
                }
            }
            Some(NameAction::Cancel) => self.edit = Edit::None,
            _ => {}
        }
        match action {
            Some(SaveAction::New) => self.start_naming(),
            Some(SaveAction::Update(n)) => {
                self.update_preset(&n);
                self.mark_saved(ui.ctx());
            }
            None => {}
        }
        if copy {
            match copy_to_clipboard(&out.regex) {
                Ok(()) => {
                    self.copied = Some(Instant::now());
                    self.copy_error = None;
                    // One repaint to drop the "Copied" state; no loop.
                    ui.ctx().request_repaint_after(COPIED_FOR);
                }
                Err(e) => self.copy_error = Some(format!("Copy failed: {e}")),
            }
        }
        if clear {
            self.clear();
        }
    }
}

enum NameAction {
    Typing,
    Save,
    Cancel,
}

enum SaveAction {
    New,
    Update(String),
}

/// Inline preset name field: Enter or Save confirms, Esc or Cancel drops it.
fn name_row(ui: &mut egui::Ui, name: &mut String) -> NameAction {
    let mut act = NameAction::Typing;
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if button(ui, "Save", Btn::Primary, true, 72.0).clicked() {
                act = NameAction::Save;
            }
            if button(ui, "Cancel", Btn::Ghost, true, 0.0).clicked() {
                act = NameAction::Cancel;
            }
            let id = Id::unique("regex_preset_name");
            let frame = egui::Frame::new().fill(WELL).stroke(Stroke::new(1.0, theme::BRONZE)).corner_radius(2).inner_margin(Margin::symmetric(8, 6));
            let r = ui.add(egui::TextEdit::singleline(name).id(id).frame(frame).font(semi(12.5)).hint_text(txt("Preset name", 12.5, FAINT)).desired_width(f32::INFINITY));
            if !r.has_focus() && !r.lost_focus() && matches!(act, NameAction::Typing) {
                r.request_focus();
            }
            if r.lost_focus() {
                if ui.input(|i| i.key_pressed(Key::Enter)) {
                    act = NameAction::Save;
                } else if ui.input(|i| i.key_pressed(Key::Escape)) {
                    act = NameAction::Cancel;
                }
            }
        });
    });
    act
}

/// One mod. Clicking the row cycles neutral, want, avoid. Rows with a number take a minimum.
fn row(ui: &mut egui::Ui, m: &Mod, picks: &mut Picks, id: Id) -> bool {
    let ctx = ui.ctx().clone();
    let choice = picks.choice.get(&m.id).copied();
    let want = ctx.animate_bool_with_time(id.with("want"), choice == Some(Choice::Want), 0.12);
    let avoid = ctx.animate_bool_with_time(id.with("avoid"), choice == Some(Choice::Avoid), 0.12);
    let hov = row_hover(ui, id);
    let numeric = m.text.contains('#');
    let mut changed = false;
    let bg = ui.painter().add(Shape::Noop);
    let resp = ui
        .scope_builder(UiBuilder::new().id_salt(id).sense(Sense::click()), |ui| {
            egui::Frame::new().inner_margin(Margin { left: 26, right: 6, top: 3, bottom: 3 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    // Same height with or without the minimum chip, so the list keeps one rhythm.
                    ui.set_min_height(22.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        // The minimum chip shows on wanted rows; on hover it offers itself.
                        let focused = ui.memory(|mem| mem.has_focus(id.with("min")));
                        if numeric && (choice == Some(Choice::Want) || focused || (hov > 0.5 && choice.is_none())) {
                            let min = picks.min.entry(m.id.clone()).or_default();
                            let r = value_chip(ui, min, id.with("min"), "min", want.max(0.35));
                            if r.changed() || r.gained_focus() {
                                changed = true;
                                picks.choice.insert(m.id.clone(), Choice::Want);
                            }
                            ui.label(txt("\u{2265}", 12.0, FAINT));
                        }
                        if m.dangerous {
                            let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                            theme::diamond(ui.painter(), r.center(), 3.5, RED.gamma_multiply(0.5 + 0.5 * avoid));
                            ui.interact(r, id.with("danger"), Sense::hover()).on_hover_text("Dangerous: makes the map harder");
                        }
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            let base = MUTED.lerp_to_gamma(TEXT, want).lerp_to_gamma(RED, avoid);
                            let mut job = egui::text::LayoutJob::default();
                            for (k, part) in m.text.split('#').enumerate() {
                                if k > 0 {
                                    job.append("#", 0.0, fmt(FAINT.lerp_to_gamma(base, 0.4), avoid));
                                }
                                job.append(part, 0.0, fmt(base, avoid));
                            }
                            ui.add(egui::Label::new(job).wrap().selectable(false));
                        });
                    });
                });
            });
        })
        .response
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        match choice {
            None => {
                if numeric && m.kind == Kind::Property {
                    ctx.memory_mut(|mem| mem.request_focus(id.with("min")));
                }
                picks.choice.insert(m.id.clone(), Choice::Want)
            }
            Some(Choice::Want) => picks.choice.insert(m.id.clone(), Choice::Avoid),
            Some(Choice::Avoid) => picks.choice.remove(&m.id),
        };
        changed = true;
    }
    let rect = resp.rect;
    ctx.data_mut(|d| d.insert_temp(id, rect));
    let bar = Rect::from_min_max(pos2(rect.left() + 3.0, rect.top() + 6.0), pos2(rect.left() + 5.0, rect.bottom() - 6.0));
    let tint = GREEN.gamma_multiply(0.8 * want) + RED.gamma_multiply(0.8 * avoid);
    let c = pos2(rect.left() + 15.0, rect.center().y);
    let mut shapes = vec![
        Shape::rect_filled(rect, 0, Color32::from_rgba_unmultiplied(255, 230, 180, (hov * 7.0) as u8) + GREEN.gamma_multiply(0.05 * want) + RED.gamma_multiply(0.06 * avoid)),
        Shape::rect_filled(bar, 0, tint),
    ];
    if want > 0.0 {
        let s = Stroke::new(1.6, GREEN.gamma_multiply(want));
        shapes.push(Shape::line(vec![c + vec2(-4.0, 0.0), c + vec2(-1.5, 3.0), c + vec2(4.0, -3.5)], s));
    }
    if avoid > 0.0 {
        let s = Stroke::new(1.6, RED.gamma_multiply(avoid));
        shapes.push(Shape::line_segment([c + vec2(-3.5, -3.5), c + vec2(3.5, 3.5)], s));
        shapes.push(Shape::line_segment([c + vec2(-3.5, 3.5), c + vec2(3.5, -3.5)], s));
    }
    ui.painter().set(bg, Shape::Vec(shapes));
    changed
}

fn fmt(c: Color32, strike: f32) -> egui::TextFormat {
    egui::TextFormat {
        font_id: egui::FontId::proportional(12.5),
        color: c,
        strikethrough: if strike > 0.5 { Stroke::new(1.0, c.gamma_multiply(0.8)) } else { Stroke::NONE },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_drive_the_generator() {
        let mut r = RegexUi::new().without_storage();
        r.pick("item_quantity>=70");
        r.pick("monsters_are_armoured!");
        let out = r.output().clone();
        assert!(!out.regex.is_empty(), "{out:?}");
        r.save_preset("juicy").unwrap();
        r.clear();
        assert!(r.output().regex.is_empty());
        r.load_preset("juicy");
        assert_eq!(r.output().regex, out.regex);
        assert_eq!(r.modified(), None);
        r.pick("pack_size>=20");
        assert_eq!(r.modified().as_deref(), Some("juicy"));
        r.update_preset("juicy");
        assert_eq!(r.modified(), None);
        r.start_naming();
        assert!(matches!(&r.edit, Edit::Naming(n) if n == "Waystone 1"));
    }
}
