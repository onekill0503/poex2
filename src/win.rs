//! Game window tracking and key simulation: Windows here, macOS in `mac.rs`; others get inert stubs.

#[cfg(windows)]
mod imp {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
    use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    const GAME_TITLE: &str = "Path of Exile 2";

    use global_hotkey::hotkey::{HotKey, Modifiers};
    use std::sync::Mutex;

    static POE: AtomicIsize = AtomicIsize::new(0);
    static OVERLAY: AtomicIsize = AtomicIsize::new(0);
    static GAME_FG: AtomicBool = AtomicBool::new(false);
    /// Set when the result panel should close (game regained focus, or overlay hidden).
    pub static CLOSE_PANEL: AtomicBool = AtomicBool::new(false);
    static CTX: OnceLock<eframe::egui::Context> = OnceLock::new();
    type FocusFn = Option<Box<dyn Fn(bool)>>;
    thread_local! {
        static ON_FOCUS: std::cell::RefCell<FocusFn> = const { std::cell::RefCell::new(None) };
    }

    /// `f(game_foreground)` on every change, on the UI thread (where the WinEvent hook runs).
    /// Set it before `install`.
    pub fn on_game_focus(f: impl Fn(bool) + 'static) {
        ON_FOCUS.with(|c| *c.borrow_mut() = Some(Box::new(f)));
    }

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
            let old = unsafe { SetWindowLongPtrW(w, GWLP_WNDPROC, no_activate as *const () as isize) };
            OLD_PROC.store(old, Relaxed);
        }
        h(&OVERLAY)
    }

    static OLD_PROC: AtomicIsize = AtomicIsize::new(0);
    /// While on, keys meant for the game go to the overlay's pages instead.
    static CAPTURE: AtomicBool = AtomicBool::new(false);
    static KEYS: Mutex<Vec<eframe::egui::Event>> = Mutex::new(Vec::new());

    /// Typing into the overlay without activating it (activation paints it black).
    pub fn capture_keys(on: bool) {
        CAPTURE.store(on, Relaxed);
        if !on {
            KEYS.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
    }

    fn egui_mods() -> eframe::egui::Modifiers {
        let (ctrl, shift, alt) = (held(VK_CONTROL), held(VK_SHIFT), held(VK_MENU));
        eframe::egui::Modifiers { alt, ctrl, shift, mac_cmd: false, command: ctrl }
    }

    /// Hands the captured keys to the root viewport's input; on the UI thread.
    pub fn feed_keys(raw: &mut eframe::egui::RawInput) {
        if !CAPTURE.load(Relaxed) {
            return;
        }
        raw.focused = true;
        raw.events.push(eframe::egui::Event::ModifiersChanged(egui_mods()));
        let keys = std::mem::take(&mut *KEYS.lock().unwrap_or_else(|e| e.into_inner()));
        for mut e in keys {
            if let eframe::egui::Event::Paste(s) = &mut e {
                match arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
                    Ok(t) => *s = t,
                    Err(_) => continue,
                }
            }
            raw.events.push(e);
        }
    }

    /// Modifiers, and anything with Alt or Win held, stay with the system and game (Alt+Tab, accurate key state).
    fn passes(vk: u32) -> bool {
        matches!(vk, 0x10..=0x12 | 0x14 | 0x5B | 0x5C | 0xA0..=0xA5) || held(VK_MENU) || held(VK_LWIN) || held(VK_RWIN)
    }

    fn queue_key(k: &KBDLLHOOKSTRUCT, pressed: bool, repeat: bool) {
        use eframe::egui::Event;
        let modifiers = egui_mods();
        let mut out = Vec::new();
        if let Some(key) = super::egui_key(k.vkCode) {
            out.push(Event::Key { key, physical_key: None, pressed, repeat, modifiers });
        }
        if pressed && modifiers.ctrl {
            match k.vkCode {
                0x43 => out.push(Event::Copy),
                0x58 => out.push(Event::Cut),
                0x56 => out.push(Event::Paste(String::new())),
                _ => {}
            }
        } else if pressed {
            let mut state = [0u8; 256];
            if modifiers.shift {
                state[VK_SHIFT.0 as usize] = 0x80;
            }
            state[VK_CAPITAL.0 as usize] = (unsafe { GetKeyState(VK_CAPITAL.0 as i32) } & 1) as u8;
            let mut buf = [0u16; 8];
            let layout = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None)) };
            let n = unsafe { ToUnicodeEx(k.vkCode, k.scanCode, &state, &mut buf, 0, Some(layout)) };
            if n > 0 {
                let text: String = String::from_utf16_lossy(&buf[..n as usize]).chars().filter(|c| !c.is_control()).collect();
                if !text.is_empty() {
                    out.push(Event::Text(text));
                }
            }
        }
        if !out.is_empty() {
            KEYS.lock().unwrap_or_else(|e| e.into_inner()).extend(out);
            if let Some(ctx) = CTX.get() {
                ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
            }
        }
    }

    /// Clicks on the overlay never activate it: activating another window minimizes a
    /// fullscreen game, and the game must keep keyboard focus anyway.
    unsafe extern "system" fn no_activate(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg == WM_MOUSEACTIVATE {
            return LRESULT(MA_NOACTIVATE as isize);
        }
        let old: WNDPROC = unsafe { std::mem::transmute(OLD_PROC.load(Relaxed)) };
        unsafe { CallWindowProcW(old, hwnd, msg, wp, lp) }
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
        if !ov.0.is_null() && fg == ov && !poe.0.is_null() {
            // winit re-shows the overlay with SW_SHOW whenever click-through changes, which
            // activates it. The overlay never needs focus (Esc comes from the keyboard hook),
            // so it goes straight back to the game, which then keeps reading keys and clicks.
            let _ = unsafe { SetForegroundWindow(poe) };
            return;
        }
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
        if was != game_fg {
            ON_FOCUS.with(|c| {
                if let Some(f) = &*c.borrow() {
                    f(game_fg);
                }
            });
        }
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

    type Handler = Box<dyn Fn(u32) + Send + Sync>;
    static HANDLER: OnceLock<Handler> = OnceLock::new();
    /// (virtual key, modifiers, hotkey id) of every registered hotkey.
    static GRABBED: Mutex<Vec<(u32, Modifiers, u32)>> = Mutex::new(Vec::new());
    /// Keys whose press was taken from the game, so their repeats and release are taken too.
    static TAKEN: [AtomicBool; 256] = [const { AtomicBool::new(false) }; 256];

    /// Called with the hotkey id when the keyboard hook takes a hotkey press from the game.
    pub fn on_hotkey(f: impl Fn(u32) + Send + Sync + 'static) {
        let _ = HANDLER.set(Box::new(f));
    }

    pub fn grab(k: &HotKey, on: bool) {
        let mut g = GRABBED.lock().unwrap_or_else(|e| e.into_inner());
        g.retain(|e| e.2 != k.id());
        if on && let Some(vk) = vk_of(&k.key.to_string()) {
            g.push((vk, k.mods & MODS, k.id()));
        }
    }

    const MODS: Modifiers = Modifiers::CONTROL.union(Modifiers::ALT).union(Modifiers::SHIFT).union(Modifiers::META);

    fn vk_of(code: &str) -> Option<u32> {
        let one = |s: &str| (s.len() == 1).then(|| s.as_bytes()[0] as u32);
        let num = |s: &str| s.parse::<u32>().ok();
        if let Some(c) = code.strip_prefix("Key").and_then(one).or_else(|| code.strip_prefix("Digit").and_then(one)) {
            return Some(c);
        }
        if let Some(n) = code.strip_prefix("Numpad").and_then(num).filter(|n| *n <= 9) {
            return Some(0x60 + n);
        }
        if let Some(n) = code.strip_prefix('F').and_then(num).filter(|n| (1..=24).contains(n)) {
            return Some(0x6F + n);
        }
        Some(match code {
            "Escape" => 0x1B,
            "Space" => 0x20,
            "Tab" => 0x09,
            "Backquote" => 0xC0,
            "Minus" => 0xBD,
            "Equal" => 0xBB,
            "BracketLeft" => 0xDB,
            "BracketRight" => 0xDD,
            "Backslash" => 0xDC,
            "Semicolon" => 0xBA,
            "Quote" => 0xDE,
            "Comma" => 0xBC,
            "Period" => 0xBE,
            "Slash" => 0xBF,
            "Insert" => 0x2D,
            "Delete" => 0x2E,
            "Home" => 0x24,
            "End" => 0x23,
            "PageUp" => 0x21,
            "PageDown" => 0x22,
            _ => return None,
        })
    }

    fn mods_held() -> Modifiers {
        let mut m = Modifiers::empty();
        for (vk, f) in [(VK_CONTROL, Modifiers::CONTROL), (VK_MENU, Modifiers::ALT), (VK_SHIFT, Modifiers::SHIFT), (VK_LWIN, Modifiers::META), (VK_RWIN, Modifiers::META)] {
            if held(vk) {
                m |= f;
            }
        }
        m
    }

    /// The game reads keys through raw input, which RegisterHotKey does not stop: without this
    /// the D of Ctrl+D would also move the character. A blocked press never reaches
    /// RegisterHotKey either, so the hotkey runs from here instead.
    unsafe extern "system" fn keyboard(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let k = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
            let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            if k.flags.0 & LLKHF_INJECTED.0 == 0 && k.vkCode < 256 {
                let taken = &TAKEN[k.vkCode as usize];
                if !down && taken.swap(false, Relaxed) {
                    if CAPTURE.load(Relaxed) {
                        queue_key(k, false, false);
                    }
                    return LRESULT(1);
                }
                if down && GAME_FG.load(Relaxed) {
                    let mods = mods_held();
                    let id = GRABBED.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|g| g.0 == k.vkCode && g.1 == mods).map(|g| g.2);
                    if let Some(id) = id {
                        if !taken.swap(true, Relaxed)
                            && let Some(f) = HANDLER.get()
                        {
                            f(id);
                        }
                        return LRESULT(1);
                    }
                    if CAPTURE.load(Relaxed) && !passes(k.vkCode) {
                        let repeat = taken.swap(true, Relaxed);
                        queue_key(k, true, repeat);
                        return LRESULT(1);
                    }
                }
            }
        }
        unsafe { CallNextHookEx(None, code, wp, lp) }
    }

    static SCROLL_CLICK: AtomicBool = AtomicBool::new(false);
    /// Overlay ignores the mouse (cursor is over the game, not our UI).
    static PASSTHROUGH: AtomicBool = AtomicBool::new(false);

    pub fn set_scroll_click(on: bool) {
        SCROLL_CLICK.store(on, Relaxed);
    }

    /// Ctrl + wheel tick becomes exactly one click; the wheel is swallowed. Injected events are skipped, so the click cannot loop.
    unsafe extern "system" fn mouse(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 && wp.0 as u32 == WM_MOUSEWHEEL {
            let m = unsafe { &*(lp.0 as *const MSLLHOOKSTRUCT) };
            if m.flags & LLMHF_INJECTED == 0
                && super::scroll_gate(
                    SCROLL_CLICK.load(Relaxed),
                    held(VK_CONTROL),
                    held(VK_MENU) || held(VK_LWIN) || held(VK_RWIN),
                    GAME_FG.load(Relaxed),
                    PASSTHROUGH.load(Relaxed),
                )
            {
                let click = |flags| INPUT {
                    r#type: INPUT_MOUSE,
                    Anonymous: INPUT_0 {
                        mi: MOUSEINPUT {
                            dwFlags: flags,
                            ..Default::default()
                        },
                    },
                };
                unsafe {
                    SendInput(
                        &[click(MOUSEEVENTF_LEFTDOWN), click(MOUSEEVENTF_LEFTUP)],
                        std::mem::size_of::<INPUT>() as i32,
                    )
                };
                return LRESULT(1);
            }
        }
        unsafe { CallNextHookEx(None, code, wp, lp) }
    }

    /// Must run on the thread that pumps messages (the UI thread).
    pub fn install(ctx: eframe::egui::Context) {
        let _ = CTX.set(ctx);
        std::thread::spawn(|| unsafe {
            if let Err(e) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), None, 0) {
                eprintln!("poex2: no keyboard hook, hotkeys also reach the game: {e}");
                return;
            }
            if let Err(e) = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), None, 0) {
                eprintln!("poex2: no mouse hook, scroll click is off: {e}");
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
        });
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

    /// UI-thread work each pass; Windows does it all in its event hooks.
    pub fn pump() {}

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

    /// Toggles only WS_EX_TRANSPARENT; winit's switch drops WS_EX_LAYERED, which flickers and blackens the overlay.
    pub fn set_passthrough(_ctx: &eframe::egui::Context, on: bool) {
        PASSTHROUGH.store(on, Relaxed);
        let ov = overlay();
        if ov.0.is_null() {
            return;
        }
        let (layered, transparent) = (WS_EX_LAYERED.0 as isize, WS_EX_TRANSPARENT.0 as isize);
        unsafe {
            let ex = GetWindowLongPtrW(ov, GWL_EXSTYLE);
            let want = (ex | layered) & !transparent | if on { transparent } else { 0 };
            if want != ex {
                SetWindowLongPtrW(ov, GWL_EXSTYLE, want);
            }
            if ex & layered == 0 || !LAYERED_SET.swap(true, Relaxed) {
                let _ = SetLayeredWindowAttributes(ov, windows::Win32::Foundation::COLORREF(0), 255, LWA_ALPHA);
            }
        }
    }

    static LAYERED_SET: AtomicBool = AtomicBool::new(false);

    /// Left or right mouse button held.
    pub fn mouse_down() -> bool {
        held(VK_LBUTTON) || held(VK_RBUTTON)
    }

    /// Changes on every clipboard write, by any program.
    pub fn clipboard_seq() -> u32 {
        unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() }
    }

    /// Removes the Windows 11 system frame (flashes white when inactive); once per run.
    pub fn plain_frame(title: &str) {
        static DONE: AtomicBool = AtomicBool::new(false);
        if DONE.load(Relaxed) {
            return;
        }
        let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
        let Ok(w) = (unsafe { FindWindowW(None, windows::core::PCWSTR(title.as_ptr())) }) else { return };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(w, Some(&mut pid)) };
        if pid != std::process::id() {
            return;
        }
        use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DwmSetWindowAttribute};
        let none = DWMWA_COLOR_NONE;
        // Fails on Windows 10 (no such frame).
        let _ = unsafe { DwmSetWindowAttribute(w, DWMWA_BORDER_COLOR, (&raw const none).cast(), 4) };
        DONE.store(true, Relaxed);
    }

    pub fn focus_game() {
        let poe = h(&POE);
        if !poe.0.is_null() {
            let _ = unsafe { SetForegroundWindow(poe) };
        }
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

    fn tap(vk: VIRTUAL_KEY, ctrl: bool) {
        let mut seq = vec![key(vk, false), key(vk, true)];
        if ctrl {
            seq.insert(0, key(VK_CONTROL, false));
            seq.push(key(VK_CONTROL, true));
        }
        unsafe { SendInput(&seq, std::mem::size_of::<INPUT>() as i32) };
        std::thread::sleep(std::time::Duration::from_millis(30));
    }

    /// Enter (Ctrl+Enter for `reply`) to open chat, Ctrl+V, then Enter when `send`.
    pub fn send_chat(reply: bool, send: bool) {
        // A held hotkey modifier would turn Enter into Alt+Enter (fullscreen) or Ctrl+Enter.
        let mods = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN];
        let start = std::time::Instant::now();
        while mods.iter().any(|m| held(*m)) && start.elapsed() < std::time::Duration::from_millis(400) {
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        let up: Vec<INPUT> = mods.iter().filter(|m| held(**m)).map(|m| key(*m, true)).collect();
        if !up.is_empty() {
            unsafe { SendInput(&up, std::mem::size_of::<INPUT>() as i32) };
        }
        tap(VK_RETURN, reply);
        tap(VIRTUAL_KEY(0x56), true);
        if send {
            tap(VK_RETURN, false);
        }
    }
}

#[cfg(target_os = "macos")]
#[path = "mac.rs"]
mod imp;

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use std::sync::atomic::AtomicBool;

    pub static CLOSE_PANEL: AtomicBool = AtomicBool::new(false);

    pub fn install(_ctx: eframe::egui::Context) {}
    pub fn pump() {}
    pub fn on_hotkey(_f: impl Fn(u32) + Send + Sync + 'static) {}
    pub fn grab(_k: &global_hotkey::hotkey::HotKey, _on: bool) {}
    pub fn on_game_focus(_f: impl Fn(bool) + 'static) {}
    pub fn game_foreground() -> bool {
        false
    }
    pub fn cursor_in_game() -> Option<(i32, i32)> {
        None
    }
    pub fn return_focus_to_game() {}
    pub fn focus_game() {}
    pub fn plain_frame(_title: &str) {}
    pub fn take_focus(_on: bool) {}
    pub fn capture_keys(_on: bool) {}
    pub fn set_scroll_click(_on: bool) {}
    pub fn feed_keys(_raw: &mut eframe::egui::RawInput) {}
    pub fn mouse_down() -> bool {
        false
    }
    pub fn set_passthrough(ctx: &eframe::egui::Context, on: bool) {
        ctx.send_viewport_cmd(eframe::egui::ViewportCommand::MousePassthrough(on));
    }
    pub fn clipboard_seq() -> u32 {
        0
    }
    pub fn send_copy(_alt: bool) {}
    pub fn send_chat(_reply: bool, _send: bool) {}
}

pub use imp::*;

/// Scroll click fires only for a plain Ctrl, over the game and not over our own UI.
#[cfg(any(windows, test))]
fn scroll_gate(
    enabled: bool,
    ctrl: bool,
    alt_or_win: bool,
    game_fg: bool,
    passthrough: bool,
) -> bool {
    enabled && ctrl && !alt_or_win && game_fg && passthrough
}

/// egui key for a Windows virtual-key code.
#[cfg(any(windows, test))]
fn egui_key(vk: u32) -> Option<eframe::egui::Key> {
    let name = match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from(vk as u8).to_string(),
        0x60..=0x69 => format!("Numpad{}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => match vk {
            0x08 => "Backspace",
            0x09 => "Tab",
            0x0D => "Enter",
            0x1B => "Escape",
            0x20 => "Space",
            0x21 => "PageUp",
            0x22 => "PageDown",
            0x23 => "End",
            0x24 => "Home",
            0x25 => "Left",
            0x26 => "Up",
            0x27 => "Right",
            0x28 => "Down",
            0x2D => "Insert",
            0x2E => "Delete",
            0x6B => "Plus",
            0x6D => "Minus",
            0x6E => "Period",
            0x6F => "Slash",
            0xBA => "Semicolon",
            0xBB => "Equal",
            0xBC => "Comma",
            0xBD => "Minus",
            0xBE => "Period",
            0xBF => "Slash",
            0xC0 => "Backquote",
            0xDB => "BracketLeft",
            0xDC => "Backslash",
            0xDD => "BracketRight",
            0xDE => "Quote",
            _ => return None,
        }
        .into(),
    };
    eframe::egui::Key::from_name(&name)
}

/// Global hotkeys that, while the game is in front, the game itself never sees.
pub struct Hotkeys(global_hotkey::GlobalHotKeyManager);

impl Hotkeys {
    pub fn new() -> Result<Self, global_hotkey::Error> {
        global_hotkey::GlobalHotKeyManager::new().map(Self)
    }

    pub fn register(&self, k: global_hotkey::hotkey::HotKey) -> Result<(), global_hotkey::Error> {
        self.0.register(k)?;
        grab(&k, true);
        Ok(())
    }

    pub fn unregister(&self, k: global_hotkey::hotkey::HotKey) -> Result<(), global_hotkey::Error> {
        grab(&k, false);
        self.0.unregister(k)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn scroll_gate_needs_everything() {
        assert!(super::scroll_gate(true, true, false, true, true));
        for g in [
            (false, true, false, true, true),
            (true, false, false, true, true),
            (true, true, true, true, true),
            (true, true, false, false, true),
            (true, true, false, true, false),
        ] {
            assert!(!super::scroll_gate(g.0, g.1, g.2, g.3, g.4));
        }
    }

    use eframe::egui::Key;

    #[test]
    fn maps_virtual_keys() {
        for (vk, key) in [(0x41, Key::A), (0x5A, Key::Z), (0x30, Key::Num0), (0x69, Key::Num9), (0x08, Key::Backspace), (0x0D, Key::Enter), (0x1B, Key::Escape), (0x25, Key::ArrowLeft), (0x2E, Key::Delete), (0x70, Key::F1), (0xDB, Key::OpenBracket), (0xC0, Key::Backtick)] {
            assert_eq!(super::egui_key(vk), Some(key), "vk {vk:#x}");
        }
        assert_eq!(super::egui_key(0x10), None);
    }
}
