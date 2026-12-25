//! The icon in the menu bar or system tray, while OffSync starts at sign-in.

use crate::{window, Shared};
use offsync_core::i18n::Msg;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};

const ID: &str = "offsync";

/// The parts that change.
struct Parts {
    status: MenuItem<Wry>,
    open: MenuItem<Wry>,
    pause: CheckMenuItem<Wry>,
    quit: MenuItem<Wry>,
}

fn build(handle: &AppHandle) -> tauri::Result<()> {
    let lang = handle.state::<Shared>().lang();
    let text = |key| Msg::new(key).text(&lang);
    let parts = Parts {
        status: MenuItem::with_id(handle, "status", "OffSync", false, None::<&str>)?,
        open: MenuItem::with_id(handle, "open", text("tray.open"), true, None::<&str>)?,
        pause: CheckMenuItem::with_id(
            handle,
            "pause",
            text("tray.pause"),
            true,
            false,
            None::<&str>,
        )?,
        quit: MenuItem::with_id(handle, "quit", text("tray.quit"), true, None::<&str>)?,
    };
    let lines = (PredefinedMenuItem::separator(handle)?, PredefinedMenuItem::separator(handle)?);
    let menu = Menu::with_items(
        handle,
        &[&parts.status, &lines.0, &parts.open, &parts.pause, &lines.1, &parts.quit],
    )?;
    let mut tray = TrayIconBuilder::with_id(ID).menu(&menu).on_menu_event(|handle, event| {
        match event.id().as_ref() {
            "open" => window::open(handle),
            "pause" => pause(handle),
            "quit" => handle.exit(0),
            _ => {}
        }
    });
    if let Some(icon) = handle.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(handle)?;
    // Replaced when the icon was switched off and on again.
    if let Some(kept) = handle.try_state::<std::sync::Mutex<Parts>>() {
        *kept.lock().unwrap_or_else(|e| e.into_inner()) = parts;
    } else {
        handle.manage(std::sync::Mutex::new(parts));
    }
    // The first look at the sign-in can wait for the user, so not on the main thread.
    let handle = handle.clone();
    std::thread::spawn(move || {
        handle.state::<Shared>().session.signed_in();
        let at = handle.clone();
        let _ = handle.run_on_main_thread(move || refresh(&at));
    });
    Ok(())
}

/// Show or remove the icon.
pub fn show(handle: &AppHandle, on: bool) {
    let at = handle.clone();
    let _ = handle.run_on_main_thread(move || {
        if !on {
            at.remove_tray_by_id(ID);
        } else if at.tray_by_id(ID).is_none() {
            // Linux without a library for such icons: that panics, and OffSync works without.
            let made = catch_unwind(AssertUnwindSafe(|| build(&at)));
            if !matches!(made, Ok(Ok(()))) {
                at.state::<Shared>().state.write("no icon in the system tray");
            }
        }
    });
}

fn pause(handle: &AppHandle) {
    let app = handle.state::<Shared>();
    match app.store.change(|c| c.paused = !c.paused) {
        Ok(cfg) if cfg.paused => app.state.pause(),
        Ok(_) => {}
        Err(e) => app.state.write(&format!("settings not saved: {e}")),
    }
    refresh(handle);
}

/// Bring the icon up to date: what is going on, and a mark when the user has to look.
fn refresh(handle: &AppHandle) {
    let (Some(tray), Some(parts)) =
        (handle.tray_by_id(ID), handle.try_state::<std::sync::Mutex<Parts>>())
    else {
        return;
    };
    let app = handle.state::<Shared>();
    let cfg = app.store.load();
    let text = |key| Msg::new(key).text(&cfg.language);
    let (status, look) = app.state.summary(&cfg, app.session.signed_in());
    let status = status.text(&cfg.language);
    let parts = parts.lock().unwrap_or_else(|e| e.into_inner());
    let _ = parts.status.set_text(&status);
    let _ = parts.open.set_text(text("tray.open"));
    let _ = parts.pause.set_text(text("tray.pause"));
    let _ = parts.pause.set_checked(cfg.paused);
    let _ = parts.quit.set_text(text("tray.quit"));
    let _ = tray.set_tooltip(Some(format!("OffSync: {status}")));
    let _ = tray.set_title(look.then_some("!"));
}

/// Keep the icon up to date, without redrawing it for nothing.
pub fn follow(handle: AppHandle, app: Shared) {
    std::thread::spawn(move || {
        let mut shown = None;
        loop {
            let cfg = app.store.load();
            let now = (app.state.summary(&cfg, app.session.signed_in()), cfg.paused, cfg.language);
            if shown.as_ref() != Some(&now) {
                shown = Some(now);
                let at = handle.clone();
                let _ = handle.run_on_main_thread(move || refresh(&at));
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}
