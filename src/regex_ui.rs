//! Regex page: pick mods to want / avoid and copy the generated stash or vendor search string.
//! Copying writes to the clipboard only; nothing is sent to the game.
use crate::panel::{
    ACCENT, AMBER, BG, FAINT, GREEN, LINE, LINE_HI, MUTED, RAISED, RED, TEXT, WELL, bold, row_hover, semi, txt,
    value_chip,
};
use eframe::egui::{self, Align, Color32, Id, Key, Layout, Margin, Rect, Sense, Shape, Stroke, UiBuilder, pos2, vec2};
use poex2_regex::{Category, Choice, Kind, MAX_LEN, Mod, ModList, Mode, Output, Preset, Presets, Selection, Threshold, Warning};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const COPIED_FOR: Duration = Duration::from_millis(1500);

/// What the user picked in one category.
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
    copy_error: Option<String>,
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
        self.preset_strip(ui);
        ui.add_space(4.0);
        let avail = ui.available_rect_before_wrap();
        let side = (avail.width() * 0.4).clamp(240.0, 320.0);
        let left = Rect::from_min_max(avail.min, pos2(avail.right() - side - 20.0, avail.bottom()));
        let right = Rect::from_min_max(pos2(avail.right() - side, avail.top()), avail.max);
        ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
            self.filter_row(ui);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.mod_list(ui));
        });
        ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
            self.result_bar(ui);
            ui.add_space(6.0);
            for tip in [
                "Click a mod once to want it, again to avoid it, a third time to clear it.",
                "Rows with a number take a minimum.",
                "Right-click a preset to rename or delete it.",
            ] {
                ui.add(egui::Label::new(txt(tip, 11.5, FAINT)).wrap());
            }
        });
        ui.advance_cursor_after_rect(avail);
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            for c in Category::ALL {
                let on = self.cat == c;
                let r = ui.add(egui::Button::new(if on { bold(label(c), 13.0, TEXT) } else { txt(label(c), 13.0, FAINT) }).frame(false));
                if on {
                    ui.painter().hline(r.rect.x_range().shrink(4.0), r.rect.bottom() + 1.0, Stroke::new(1.5, ACCENT));
                }
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.set_category(c);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let p = &mut self.picks[index(self.cat)];
                let (t, tip) = match p.mode {
                    Mode::Any => ("match any", "Wanted mods: at least one must be present. Click for all."),
                    Mode::All => ("match all", "Wanted mods: every one must be present. Click for any."),
                };
                let b = egui::Button::new(txt(t, 11.5, MUTED)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0, LINE_HI)).corner_radius(4);
                if ui.add(b).on_hover_text(format!("{tip}\nRows with a minimum are always required.")).clicked() {
                    p.mode = if p.mode == Mode::Any { Mode::All } else { Mode::Any };
                    self.active = None;
                    self.out = None;
                }
            });
        });
    }

    fn preset_strip(&mut self, ui: &mut egui::Ui) {
        let names: Vec<String> = self.presets.list(self.cat).iter().map(|p| p.name.clone()).collect();
        let mut load = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            ui.label(txt("Presets", 11.0, FAINT));
            ui.add_space(4.0);
            for n in &names {
                if let Edit::Renaming { old, name } = &mut self.edit
                    && old == n
                {
                    let r = ui.add(egui::TextEdit::singleline(name).font(semi(11.5)).desired_width(90.0).margin(Margin::symmetric(6, 2)));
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
                let on = self.active.as_deref() == Some(n.as_str());
                let b = egui::Button::new(txt(n, 11.5, if on { BG } else { TEXT }))
                    .fill(if on { ACCENT } else { RAISED })
                    .corner_radius(4)
                    .min_size(vec2(0.0, 20.0));
                let r = ui.add(b).on_hover_text("Click to load. Right-click to rename or delete.");
                if r.clicked() {
                    load = Some(n.clone());
                }
                r.context_menu(|ui| {
                    if ui.button("Rename").clicked() {
                        self.edit = Edit::Renaming { old: n.clone(), name: n.clone() };
                        ui.close();
                    }
                    if ui.button(txt("Delete", 13.0, RED)).clicked() {
                        self.edit = Edit::ConfirmDelete(n.clone());
                        ui.close();
                    }
                });
            }
            match &mut self.edit {
                Edit::Naming(name) => {
                    let id = Id::unique("regex_preset_name");
                    let r = ui.add(
                        egui::TextEdit::singleline(name).id(id).hint_text(txt("Name", 11.5, FAINT)).font(semi(11.5)).desired_width(110.0).margin(Margin::symmetric(6, 2)),
                    );
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let save = ui.add(egui::Button::new(txt("Save", 11.5, ACCENT)).frame(false)).clicked() || enter;
                    let cancel = ui.add(egui::Button::new(txt("Cancel", 11.5, FAINT)).frame(false)).clicked();
                    if save {
                        let n = name.trim().to_string();
                        if n.is_empty() {
                            self.note = Some(("Give the preset a name.".into(), true));
                        } else {
                            match self.save_preset(&n) {
                                Ok(()) => self.edit = Edit::None,
                                Err(e) => self.note = Some((e, true)),
                            }
                        }
                    } else if cancel {
                        self.edit = Edit::None;
                    }
                }
                Edit::ConfirmDelete(n) => {
                    let n = n.clone();
                    ui.label(txt(format!("Delete \u{201C}{n}\u{201D}?"), 11.5, MUTED));
                    if ui.add(egui::Button::new(txt("Delete", 11.5, RED)).frame(false)).clicked() {
                        let _ = self.presets.delete(self.cat, &n);
                        if self.active.as_deref() == Some(n.as_str()) {
                            self.active = None;
                        }
                        self.edit = Edit::None;
                        self.persist();
                    }
                    if ui.add(egui::Button::new(txt("Keep", 11.5, FAINT)).frame(false)).clicked() {
                        self.edit = Edit::None;
                    }
                }
                _ => {
                    let r = ui.add(egui::Button::new(txt("+ Save", 11.5, MUTED)).frame(false));
                    if r.on_hover_text("Save the current picks as a preset").clicked() {
                        self.edit = Edit::Naming(String::new());
                        self.note = None;
                        ui.memory_mut(|m| m.request_focus(Id::unique("regex_preset_name")));
                    }
                }
            }
        });
        if let Some(n) = load {
            self.load_preset(&n);
        }
        if let Some((msg, err)) = &self.note {
            ui.label(txt(msg, 11.0, if *err { RED } else { MUTED }));
        }
    }

    fn filter_row(&mut self, ui: &mut egui::Ui) {
        let p = &self.picks[index(self.cat)];
        let (want, avoid) = p.choice.values().fold((0, 0), |(w, a), c| if *c == Choice::Want { (w + 1, a) } else { (w, a + 1) });
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if avoid > 0 {
                    ui.label(txt(format!("{avoid} avoided"), 11.0, RED.gamma_multiply(0.85)));
                }
                if want > 0 {
                    ui.label(txt(format!("{want} wanted"), 11.0, GREEN));
                }
                let frame = egui::Frame::new().fill(WELL).stroke(Stroke::new(1.0, LINE)).corner_radius(5).inner_margin(Margin::symmetric(8, 4));
                ui.add(
                    egui::TextEdit::singleline(&mut self.filter)
                        .frame(frame)
                        .hint_text(txt("Filter mods", 12.5, FAINT))
                        .font(egui::FontId::proportional(12.5))
                        .desired_width(f32::INFINITY),
                );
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
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.label(txt(title.to_uppercase(), 10.0, FAINT));
            });
            ui.add_space(2.0);
            for m in rows {
                changed |= row(ui, m, picks, Id::unique(("regex_row", i, &m.id)));
            }
        }
        if needle.len() > 1 && !list.mods.iter().any(|m| m.text.to_lowercase().contains(&needle)) {
            ui.add_space(10.0);
            ui.vertical_centered(|ui| ui.label(txt("No mod matches that filter.", 12.0, MUTED)));
        }
        if changed {
            self.active = None;
            self.changed();
        }
    }

    fn result_bar(&mut self, ui: &mut egui::Ui) {
        let copied = self.copied.is_some_and(|t| t.elapsed() < COPIED_FOR);
        let out = self.output().clone();
        let mut copy = false;
        let mut clear = false;
        egui::Frame::new().fill(RAISED).corner_radius(8).inner_margin(Margin::same(10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            egui::Frame::new().fill(WELL).corner_radius(5).inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(34.0);
                if out.regex.is_empty() {
                    ui.label(txt("Click a mod once to want it, twice to avoid it.", 12.0, FAINT));
                } else {
                    ui.add(egui::Label::new(egui::RichText::new(&out.regex).monospace().color(TEXT)).wrap());
                }
            });
            let len = out.regex.chars().count();
            let over = len > MAX_LEN;
            for w in &out.warnings {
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
                if let Some(e) = &self.copy_error {
                    ui.label(txt(e, 11.0, RED)).on_hover_text(e);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let enabled = !out.regex.is_empty();
                    let (t, fill) = if copied { ("Copied", GREEN) } else { ("Copy", ACCENT) };
                    let b = egui::Button::new(bold(t, 13.0, BG)).fill(fill).corner_radius(6).min_size(vec2(84.0, 28.0));
                    copy = ui.add_enabled(enabled, b).on_hover_text("Copy to the clipboard, then paste into the game's search box").clicked();
                    ui.add_space(6.0);
                    if enabled {
                        clear = ui.add(egui::Button::new(txt("Clear", 11.5, FAINT)).frame(false)).clicked();
                    }
                });
            });
        });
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
            egui::Frame::new().inner_margin(Margin { left: 12, right: 6, top: 3, bottom: 3 }).show(ui, |ui| {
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
                            ui.painter().circle_filled(r.center(), 3.0, RED.gamma_multiply(0.5 + 0.5 * avoid));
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
    let tint = ACCENT.gamma_multiply(0.8 * want) + RED.gamma_multiply(0.8 * avoid);
    ui.painter().set(
        bg,
        Shape::Vec(vec![
            Shape::rect_filled(rect, 6, Color32::from_white_alpha((hov * 9.0) as u8) + RED.gamma_multiply(0.06 * avoid)),
            Shape::rect_filled(bar, 1, tint),
        ]),
    );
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
    }
}
