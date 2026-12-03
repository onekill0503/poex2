//! Game window tracking and key simulation. Windows only; other platforms get inert stubs.

#[cfg(windows)]
mod imp {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
    use windows::Win32::Foundation::{HMODULE, HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    const GAME_TITLE: &str = "Path of Exile 2";

    static POE: AtomicIsize = AtomicIsize::new(0);
    static OVERLAY: AtomicIsize = AtomicIsize::new(0);
    static GAME_FG: AtomicBool = AtomicBool::new(false);
    /// Set when the result panel should close (game regained focus, or overlay hidden).
    pub static CLOSE_PANEL: AtomicBool = AtomicBool::new(false);
    static CTX: OnceLock<eframe::egui::Context> = OnceLock::new();

    fn h(v: &AtomicIsize) -> HWND {
        HWND(v.load(Relaxed) as *mut _)
    }

    fn is_poe(hwnd: HWND) -> bool {
        if hwnd.0.is_null() {
            return false;
        }
        let mut buf = [0u16; 64];
        let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
        n > 0 && String::from_utf16_lossy(&buf[..n as usize]) == GAME_TITLE
    }

    fn overlay() -> HWND {
        if OVERLAY.load(Relaxed) == 0
            && let Ok(w) = unsafe { FindWindowW(None, w!("poex2 overlay")) }
        {
            OVERLAY.store(w.0 as isize, Relaxed);
        }
        h(&OVERLAY)
    }

    /// Client area of the game in screen pixels: (x, y, w, h).
    fn game_rect(poe: HWND) -> Option<(i32, i32, i32, i32)> {
        let mut r = RECT::default();
        let mut p = POINT::default();
        unsafe {
            GetClientRect(poe, &mut r).ok()?;
            if !ClientToScreen(poe, &mut p).as_bool() {
                return None;
            }
        }
        Some((p.x, p.y, r.right - r.left, r.bottom - r.top))
    }

    fn refresh() {
        let fg = unsafe { GetForegroundWindow() };
        if is_poe(fg) {
            POE.store(fg.0 as isize, Relaxed);
        }
        let mut poe = h(&POE);
        if !poe.0.is_null() && !unsafe { IsWindow(Some(poe)) }.as_bool() {
            POE.store(0, Relaxed);
            poe = h(&POE);
        }
        let ov = overlay();
        let game_fg = !poe.0.is_null() && fg == poe && !unsafe { IsIconic(poe) }.as_bool();
        let show = game_fg || (!ov.0.is_null() && fg == ov);
        if !ov.0.is_null() {
            unsafe {
                match game_rect(poe).filter(|_| show) {
                    Some((x, y, w, hh)) => {
                        let _ = SetWindowPos(
                            ov,
                            Some(HWND_TOPMOST),
                            x,
                            y,
                            w,
                            hh,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    }
                    None => {
                        let _ = ShowWindow(ov, SW_HIDE);
                    }
                }
            }
        }
        let was = GAME_FG.swap(game_fg, Relaxed);
        if (game_fg && !was) || !show {
            CLOSE_PANEL.store(true, Relaxed);
        }
        if let Some(ctx) = CTX.get() {
            ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
        }
    }

    unsafe extern "system" fn on_event(
        _hook: HWINEVENTHOOK,
        event: u32,
        hwnd: HWND,
        id_object: i32,
        _id_child: i32,
        _thread: u32,
        _time: u32,
    ) {
        if event == EVENT_OBJECT_LOCATIONCHANGE
            && (id_object != OBJID_WINDOW.0 || hwnd.0 as isize != POE.load(Relaxed))
        {
            return;
        }
        refresh();
    }

    /// Must run on the thread that pumps messages (the UI thread).
    pub fn install(ctx: eframe::egui::Context) {
        let _ = CTX.set(ctx);
        unsafe {
            for ev in [EVENT_SYSTEM_FOREGROUND, EVENT_OBJECT_LOCATIONCHANGE] {
                SetWinEventHook(ev, ev, Some(HMODULE::default()), Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT);
            }
        }
        refresh();
    }

    pub fn game_foreground() -> bool {
        GAME_FG.load(Relaxed)
    }

    pub fn game_window() -> Option<HWND> {
        Some(h(&POE)).filter(|w| !w.0.is_null())
    }

    /// Cursor position relative to the game client area, in physical pixels.
    pub fn cursor_in_game() -> Option<(i32, i32)> {
        let (x, y, _, _) = game_rect(h(&POE))?;
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p).ok()? };
        Some((p.x - x, p.y - y))
    }

    /// Give focus back to the game if the overlay holds it.
    pub fn return_focus_to_game() {
        let (ov, poe) = (overlay(), h(&POE));
        if !poe.0.is_null() && unsafe { GetForegroundWindow() } == ov {
            let _ = unsafe { SetForegroundWindow(poe) };
        }
    }

    fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                    ..Default::default()
                },
            },
        }
    }

    fn held(vk: VIRTUAL_KEY) -> bool {
        (unsafe { GetAsyncKeyState(vk.0 as i32) }) < 0
    }

    /// One Ctrl+C (or Ctrl+Alt+C) press. Modifiers the user already holds are left alone.
    pub fn send_copy(alt: bool) {
        let mut mods = vec![VK_CONTROL];
        if alt {
            mods.push(VK_MENU);
        }
        mods.retain(|m| !held(*m));
        let mut seq: Vec<INPUT> = mods.iter().map(|m| key(*m, false)).collect();
        seq.push(key(VIRTUAL_KEY(0x43), false));
        seq.push(key(VIRTUAL_KEY(0x43), true));
        seq.extend(mods.iter().rev().map(|m| key(*m, true)));
        unsafe { SendInput(&seq, std::mem::size_of::<INPUT>() as i32) };
    }
}

#[cfg(not(windows))]
mod imp {
    use std::sync::atomic::AtomicBool;

    pub static CLOSE_PANEL: AtomicBool = AtomicBool::new(false);

    pub fn install(_ctx: eframe::egui::Context) {}
    pub fn game_foreground() -> bool {
        false
    }
    pub fn cursor_in_game() -> Option<(i32, i32)> {
        None
    }
    pub fn return_focus_to_game() {}
    pub fn send_copy(_alt: bool) {}
}

pub use imp::*;
