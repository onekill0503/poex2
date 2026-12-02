mod config;
mod copy;
mod win;

use eframe::egui;
use global_hotkey::hotkey::{Code, HotKey};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};

const ABOUT: &str = "This product isn't affiliated with or endorsed by Grinding Gear Games in any way.";

static ESC_PRESSED: AtomicBool = AtomicBool::new(false);

struct Panel {
    text: String,
    /// Window-local position in physical pixels.
    cursor: (i32, i32),
    advanced: bool,
}

struct App {
    league: String,
    panel: Option<Panel>,
    passthrough: bool,
    rx: Receiver<copy::Copied>,
    hotkeys: GlobalHotKeyManager,
    esc: HotKey,
}

impl App {
    fn close(&mut self) {
        if self.panel.take().is_some() {
            let _ = self.hotkeys.unregister(self.esc);
            win::return_focus_to_game();
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if win::CLOSE_PANEL.swap(false, Relaxed) || ESC_PRESSED.swap(false, Relaxed) {
            self.close();
        }
        while let Ok(c) = self.rx.try_recv() {
            if self.panel.is_none() {
                let _ = self.hotkeys.register(self.esc);
            }
            self.panel = Some(Panel { text: c.text, cursor: c.cursor, advanced: c.advanced });
        }
        let want = self.panel.is_none();
        if want != self.passthrough {
            self.passthrough = want;
            ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(want));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let Some(panel) = &self.panel else { return };
        let ppp = ctx.pixels_per_point();
        let pos = egui::pos2(panel.cursor.0 as f32 / ppp + 12.0, panel.cursor.1 as f32 / ppp + 12.0);
        let shown = egui::Area::new(egui::Id::unique("panel")).fixed_pos(pos).show(&ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(420.0);
                let mode = if panel.advanced { "advanced" } else { "price check" };
                ui.heading(format!("PoEx2 - {mode} - {}", self.league));
                egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                    ui.monospace(&panel.text);
                });
                ui.separator();
                ui.small(ABOUT);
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
        let (tx, rx) = channel();
        let hotkeys = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
        let price = parse(&cfg.price_check_hotkey, "ctrl+d");
        let adv = parse(&cfg.advanced_hotkey, "ctrl+alt+d");
        for hk in [price, adv] {
            if let Err(e) = hotkeys.register(hk) {
                eprintln!("poex2: cannot register hotkey: {e}");
            }
        }
        let esc = HotKey::new(None, Code::Escape);
        let (price_id, adv_id, esc_id) = (price.id(), adv.id(), esc.id());
        let handler_ctx = ctx.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state != HotKeyState::Pressed {
                return;
            }
            if e.id == esc_id {
                ESC_PRESSED.store(true, Relaxed);
                handler_ctx.request_repaint();
            } else if e.id == price_id || e.id == adv_id {
                copy::on_hotkey(e.id == adv_id, tx.clone(), handler_ctx.clone());
            }
        }));
        win::install(ctx);
        Ok(Box::new(App {
            league: cfg.league,
            panel: None,
            passthrough: true,
            rx,
            hotkeys,
            esc,
        }))
    }))
}
