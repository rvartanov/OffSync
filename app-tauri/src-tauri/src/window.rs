//! The window: opening it, closing it while OffSync goes on, and a second start of the app.

use crate::Shared;
use std::io::ErrorKind;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Manager, Window, WindowEvent};

const MAIN: &str = "main";

/// Show the window, or make it when it was closed.
pub fn open(handle: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = handle.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(w) = handle.get_webview_window(MAIN) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let settings = handle.config().app.windows.iter().find(|w| w.label == MAIN);
    let made = settings.map(|s| tauri::WebviewWindowBuilder::from_config(handle, s)?.build());
    if let Some(Err(e)) = made {
        handle.state::<Shared>().state.write(&format!("window: {e}"));
    }
}

/// Light or dark, for the frame of every window too.
pub fn look(handle: &AppHandle, theme: &str) {
    handle.set_theme(match theme {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    });
}

/// On macOS an app without a window has no place in the Dock either.
pub fn without_dock(_handle: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = _handle.set_activation_policy(tauri::ActivationPolicy::Accessory);
}

pub fn on_event(window: &Window, event: &WindowEvent) {
    if window.label() != MAIN {
        return;
    }
    let handle = window.app_handle();
    let app = handle.state::<Shared>();
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            if app.store.load().told_background || !app.startup.is_on() {
                return;
            }
            // Saved first: whatever happens to the page, the second time the window closes.
            if app.store.change(|c| c.told_background = true).is_err() {
                return;
            }
            let page = handle.get_webview_window(MAIN);
            if page.is_some_and(|w| w.eval("sayBackground()").is_ok()) {
                api.prevent_close();
            }
        }
        WindowEvent::Destroyed => without_dock(handle),
        _ => {}
    }
}

fn door(data: &Path) -> PathBuf {
    data.join("open.sock")
}

/// A second start of the app asks this one to show its window. The socket is in the private folder of
/// the app; nothing is read from it.
pub fn listen(handle: &AppHandle, data: &Path) {
    let door = door(data);
    // Of an earlier run: this one holds the lock.
    let _ = std::fs::remove_file(&door);
    let listener = match UnixListener::bind(&door) {
        Ok(l) => l,
        Err(e) => {
            handle.state::<Shared>().state.write(&format!("second start: {e}"));
            return;
        }
    };
    let handle = handle.clone();
    std::thread::spawn(move || {
        for knock in listener.incoming() {
            if knock.is_err() {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
            let at = handle.clone();
            let _ = handle.run_on_main_thread(move || open(&at));
        }
    });
}

/// From the second start. The first can still be starting itself.
pub fn ask_to_open(data: &Path) {
    for _ in 0..20 {
        match UnixStream::connect(door(data)) {
            Err(e) if [ErrorKind::NotFound, ErrorKind::ConnectionRefused].contains(&e.kind()) => {
                std::thread::sleep(Duration::from_millis(250));
            }
            _ => return,
        }
    }
}
