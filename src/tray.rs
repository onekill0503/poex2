//! Tray icon (Windows): left click reopens the main window; the menu opens a page or quits.
use eframe::egui;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Open,
    Regex,
    Settings,
    Quit,
}

const ACTIONS: [(&str, Action); 4] = [("open", Action::Open), ("regex", Action::Regex), ("settings", Action::Settings), ("quit", Action::Quit)];

/// Last tray action, as index + 1 into `ACTIONS`; 0 is none.
static PENDING: AtomicU8 = AtomicU8::new(0);

pub fn take() -> Option<Action> {
    ACTIONS.get((PENDING.swap(0, Relaxed) as usize).checked_sub(1)?).map(|(_, a)| *a)
}

fn post(id: &str, ctx: &egui::Context) {
    if let Some(i) = ACTIONS.iter().position(|(k, _)| *k == id) {
        PENDING.store(i as u8 + 1, Relaxed);
        // The overlay (root) viewport runs `logic`, which acts on it.
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

/// Call on the main thread, inside the eframe app creator: the icon's hidden window is serviced
/// by winit's message loop on that thread. Keep the returned icon alive for the app's lifetime.
pub fn install(ctx: &egui::Context) -> Result<TrayIcon, String> {
    let menu = Menu::new();
    let item = |id: &str, text: &str| MenuItem::with_id(id, text, true, None);
    menu.append_items(&[
        &item("open", "Open PoEx2"),
        &item("regex", "Regex"),
        &item("settings", "Settings"),
        &PredefinedMenuItem::separator(),
        &item("quit", "Quit PoEx2"),
    ])
    .map_err(|e| e.to_string())?;
    let (size, rgba) = crate::panel::decode_png(include_bytes!("../assets/logo/poex2-32.png")).ok_or("cannot decode tray icon")?;
    let icon = tray_icon::Icon::from_rgba(rgba, size[0] as u32, size[1] as u32).map_err(|e| e.to_string())?;
    let c = ctx.clone();
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            post("open", &c);
        }
    }));
    let c = ctx.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| post(e.id.as_ref(), &c))));
    TrayIconBuilder::new()
        .with_icon(icon)
        .with_tooltip("PoEx2")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .map_err(|e| e.to_string())
}
