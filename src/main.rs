mod config;
mod copy;
mod mock;
mod panel;
mod regex_ui;
mod win;

use eframe::egui;
use global_hotkey::hotkey::{Code, HotKey};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use poex2_parser::Data;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};

static ESC_PRESSED: AtomicBool = AtomicBool::new(false);
static REGEX_TOGGLE: AtomicBool = AtomicBool::new(false);

struct Panel {
    state: panel::PanelState,
    /// Window-local position in physical pixels.
    cursor: (i32, i32),
    advanced: bool,
}

/// Parser data: `data` next to the executable, else the one in the source tree.
pub fn data_dir() -> PathBuf {
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("data")));
    beside.filter(|p| p.is_dir()).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("parser/data"))
}

struct App {
    league: String,
    data: Result<Data, String>,
    panel: Option<Panel>,
    /// The Regex window keeps its picks while hidden.
    regex: regex_ui::RegexUi,
    regex_open: bool,
    passthrough: bool,
    rx: Receiver<copy::Copied>,
    hotkeys: GlobalHotKeyManager,
    esc: HotKey,
}

impl App {
    fn close(&mut self) {
        let was_open = self.panel.take().is_some() | std::mem::take(&mut self.regex_open);
        if was_open {
            let _ = self.hotkeys.unregister(self.esc);
            win::return_focus_to_game();
        }
    }

    fn open_regex(&mut self) {
        if self.panel.take().is_none() {
            let _ = self.hotkeys.register(self.esc);
        }
        self.regex_open = true;
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if win::CLOSE_PANEL.swap(false, Relaxed) || ESC_PRESSED.swap(false, Relaxed) {
            self.close();
        }
        if REGEX_TOGGLE.swap(false, Relaxed) {
            if self.regex_open {
                self.close();
            } else if win::game_foreground() || self.panel.is_some() {
                self.open_regex();
            }
        }
        while let Ok(c) = self.rx.try_recv() {
            self.regex_open = false;
            if self.panel.is_none() {
                let _ = self.hotkeys.register(self.esc);
            }
            let state = match &self.data {
                Ok(d) => panel::PanelState::from_text(c.text, d),
                Err(e) => panel::PanelState::error(c.text, e.clone()),
            };
            self.panel = Some(Panel { state, cursor: c.cursor, advanced: c.advanced });
        }
        let want = self.panel.is_none() && !self.regex_open;
        if want != self.passthrough {
            self.passthrough = want;
            ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(want));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.regex_open {
            let screen = ctx.content_rect();
            let pos = egui::pos2(screen.center().x - 210.0, screen.top() + 60.0);
            egui::Area::new(egui::Id::unique("regex")).fixed_pos(pos).constrain(true).show(&ctx, |ui| {
                egui::Frame::popup(ui.style()).fill(panel::BG).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                    ui.set_width(396.0);
                    let list_h = (screen.height() - 360.0).clamp(160.0, 420.0);
                    self.regex.show(ui, list_h);
                });
            });
            // Esc arrives through the global hotkey; returning to the game also closes it.
            return;
        }
        let Some(panel) = &mut self.panel else { return };
        let ppp = ctx.pixels_per_point();
        let pos = egui::pos2(panel.cursor.0 as f32 / ppp + 12.0, panel.cursor.1 as f32 / ppp + 12.0);
        let shown = egui::Area::new(egui::Id::unique("panel")).fixed_pos(pos).show(&ctx, |ui| {
            egui::Frame::popup(ui.style()).fill(panel::BG).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                ui.set_width(372.0);
                if panel.advanced {
                    ui.label(egui::RichText::new("advanced").size(10.5).color(panel::FAINT));
                }
                egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| {
                    if panel::show(ui, &mut panel.state, None, &self.league, true) {
                        // ponytail: no price client yet; Search reports that instead of querying.
                        panel.state.search = panel::Search::Failed("Trade search is not connected yet.".into());
                    }
                });
            });
        });
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|p| !shown.response.rect.contains(p))
        });
        if outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.close();
            // MousePassthrough(true) is sent from logic() on the next pass.
            ctx.request_repaint();
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
}

fn parse(s: &str, fallback: &str) -> HotKey {
    s.parse().unwrap_or_else(|e| {
        eprintln!("poex2: bad hotkey {s:?}: {e}; using {fallback}");
        fallback.parse().expect("default hotkey")
    })
}

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--mock") || !cfg!(windows) {
        let h = if std::env::var("POEX2_SCREENSHOT").is_ok() { 1000.0 } else { 760.0 };
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title("poex2 (mock)")
                .with_inner_size([396.0, h])
                .with_min_inner_size([396.0, 400.0])
                .with_max_inner_size([396.0, 4000.0]),
            ..Default::default()
        };
        return eframe::run_native(
            "poex2",
            options,
            Box::new(|cc| {
                panel::apply_theme(&cc.egui_ctx);
                Ok(Box::new(mock::MockApp::new()))
            }),
        );
    }
    let cfg = config::load();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("poex2 overlay")
            .with_inner_size([800.0, 600.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_mouse_passthrough(true),
        ..Default::default()
    };
    eframe::run_native("poex2", options, Box::new(move |cc| {
        let ctx = cc.egui_ctx.clone();
        panel::apply_theme(&ctx);
        let (tx, rx) = channel();
        let hotkeys = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
        let price = parse(&cfg.price_check_hotkey, "ctrl+d");
        let adv = parse(&cfg.advanced_hotkey, "ctrl+alt+d");
        let regex = parse(&cfg.regex_hotkey, "ctrl+shift+r");
        for hk in [price, adv, regex] {
            if let Err(e) = hotkeys.register(hk) {
                eprintln!("poex2: cannot register hotkey: {e}");
            }
        }
        let esc = HotKey::new(None, Code::Escape);
        let (price_id, adv_id, esc_id, regex_id) = (price.id(), adv.id(), esc.id(), regex.id());
        let handler_ctx = ctx.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state != HotKeyState::Pressed {
                return;
            }
            if e.id == esc_id {
                ESC_PRESSED.store(true, Relaxed);
                handler_ctx.request_repaint();
            } else if e.id == regex_id {
                // Opens or closes the window only; never sends input to the game.
                REGEX_TOGGLE.store(true, Relaxed);
                handler_ctx.request_repaint();
            } else if e.id == price_id || e.id == adv_id {
                copy::on_hotkey(e.id == adv_id, tx.clone(), handler_ctx.clone());
            }
        }));
        win::install(ctx);
        Ok(Box::new(App {
            league: cfg.league,
            data: Data::load(data_dir()).map_err(|e| format!("cannot load parser data: {e}")),
            panel: None,
            regex: regex_ui::RegexUi::new(),
            regex_open: false,
            passthrough: true,
            rx,
            hotkeys,
            esc,
        }))
    }))
}
