//! Desktop integration: system notifications, the Dock badge and the menu-bar icon.

use std::cell::RefCell;
use std::sync::{Mutex, OnceLock};

use rune::{AppHandle, Taskbar, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, WindowHandle};

use crate::State;

/// Set once in `main`, for callbacks from other threads (tray, notification clicks).
pub static APP: OnceLock<AppHandle<State>> = OnceLock::new();
/// The thread a clicked notification belongs to, picked up by `poll`.
static CLICKED: Mutex<Option<String>> = Mutex::new(None);

thread_local! {
    static WINDOW: RefCell<Option<WindowHandle>> = const { RefCell::new(None) };
    /// Latest badge count asked for: replayed as soon as `remember_window` binds the window.
    static BADGE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

pub fn remember_window(h: &WindowHandle) {
    WINDOW.with(|w| *w.borrow_mut() = Some(h.clone()));
    let count = BADGE.with(|b| b.get());
    if count > 0 {
        set_badge(count);
    }
}

pub fn install_click_handler() {
    rune_notify::on_click(|click| {
        if let Some(key) = click.get("thread")
            && let Ok(mut c) = CLICKED.lock()
        {
            *c = Some(key.to_string());
        }
        if let Some(app) = APP.get() {
            app.open();
            app.wake();
        }
    });
}

pub fn take_clicked() -> Option<String> {
    CLICKED.lock().ok()?.take()
}

/// Notifications need a bundled app on macOS (`scripts/install-app.sh`).
pub fn notifications_available() -> bool {
    rune_notify::available()
}

pub fn notify(id: &str, thread: &str, title: &str, body: &str, sound: bool) {
    let n = rune_notify::Notification::new(id, title).body(body).info("thread", thread).sound(sound);
    rune_notify::post(&n);
}

pub fn clear_notifications(ids: &[String]) {
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    rune_notify::remove(&ids);
}

/// Unread count on the Dock icon (0 clears it).
pub fn set_badge(count: u32) {
    BADGE.with(|b| b.set(count));
    WINDOW.with(|w| {
        if let Some(h) = w.borrow().as_ref() {
            crate::prefs::diag(&format!("badge: {count}"));
            h.set_taskbar(Taskbar::new().badge(count, trf!("{count} 条未读", "{count} unread")));
        }
    });
}

/// The menu-bar icon: click opens the window; its menu opens or quits.
pub fn tray() -> Option<Tray> {
    let spec = TraySpec::new("sr", "sr", icon())
        .tooltip("sr")
        .menu(vec![TrayItem::action("open", tr!("打开 sr", "Open sr")), TrayItem::action("quit", tr!("退出 sr", "Quit sr"))]);
    Tray::new(spec, |e| {
        let Some(app) = APP.get() else { return };
        match e {
            TrayEvent::Activate { .. } => app.open(),
            TrayEvent::Menu(id) if id == "open" => app.open(),
            TrayEvent::Menu(id) if id == "quit" => app.quit(),
            _ => {}
        }
    })
    .ok()
}

/// A speech bubble, drawn as a template image (AppKit tints it for the menu bar).
fn icon() -> TrayIcon {
    const N: u32 = 36;
    const SS: u32 = 4;
    let inside = |x: f32, y: f32| {
        let bubble = ((x - 18.0) / 14.5).powi(2) + ((y - 15.5) / 11.0).powi(2) <= 1.0;
        // Tail: triangle (9,21) (17,24) (6,32).
        let (ax, ay, bx, by, cx, cy) = (9.0, 21.0, 17.0, 24.0, 6.0, 32.0);
        let d = |px: f32, py: f32, qx: f32, qy: f32| (x - qx) * (py - qy) - (px - qx) * (y - qy);
        let (d1, d2, d3) = (d(ax, ay, bx, by), d(bx, by, cx, cy), d(cx, cy, ax, ay));
        let tail = !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0));
        bubble || tail
    };
    let mut px = vec![0u8; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            let mut hits = 0;
            for sy in 0..SS {
                for sx in 0..SS {
                    let fx = x as f32 + (sx as f32 + 0.5) / SS as f32;
                    let fy = y as f32 + (sy as f32 + 0.5) / SS as f32;
                    hits += u32::from(inside(fx, fy));
                }
            }
            let i = ((y * N + x) * 4) as usize;
            px[i + 3] = (hits * 255 / (SS * SS)) as u8;
        }
    }
    TrayIcon::rgba(N, N, px).template(true)
}
