//! What the page can ask. Everything that can take time runs outside the window's own thread.

use crate::{tray, Shared};
use offsync_core::apple::AppleMusic;
use offsync_core::config::{expand_home, Config, Device};
use offsync_core::device::{find_volume, is_paired_watch, Volume};
use offsync_core::files::{audio_files, write_private};
use offsync_core::i18n::Msg;
use offsync_core::known::Room;
use offsync_core::library::{songs_of, Listed};
use offsync_core::links::{Count, Match, Playlist, Service, Start};
use offsync_core::mtp::Watch;
use offsync_core::podcast::{self, Found};
use offsync_core::proc::run;
use offsync_core::rules::Space;
use offsync_core::session::{parse_cookie_file, Cookie};
use offsync_core::songs::Song;
use offsync_core::state::{Stand, Task, View};
use offsync_core::sync::How;
use offsync_core::tools::bundled_version;
use offsync_core::ytm::{library, RemotePlaylist, Web};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};

async fn background<T: Send + 'static>(
    app: &State<'_, Shared>,
    work: impl FnOnce(&crate::App) -> T + Send + 'static,
) -> Result<T, String> {
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || work(&app))
        .await
        .map_err(|_| "error.generic".to_string())
}

#[tauri::command]
pub fn get_config(app: State<Shared>) -> Config {
    app.store.load()
}

#[tauri::command]
pub fn set_config(handle: AppHandle, app: State<Shared>, cfg: Config) -> Result<Config, String> {
    match app.save(cfg) {
        Ok(Some(saved)) => {
            crate::window::look(&handle, &saved.theme);
            Ok(saved)
        }
        // The page tries again from the settings as they are now.
        Ok(None) => Err("save.stale".into()),
        Err(e) => {
            app.state.write(&format!("settings not saved: {e}"));
            Err(Msg::new("save.failed").text(&app.lang()))
        }
    }
}

#[derive(Serialize)]
pub struct Status {
    signed_in: bool,
    /// Of the settings, so that the page notices a change from elsewhere.
    revision: u64,
    fresh: Fresh,
    #[serde(flatten)]
    view: View,
    /// The last message that still holds.
    latest: Option<String>,
    volumes: Vec<Volume>,
    watch: Option<Watch>,
    watch_error: Option<String>,
    /// For each paired device, in the order of the settings.
    paired: Vec<Paired>,
    /// Can this computer use Apple Music?
    apple: bool,
    /// Signed in at Apple Music, for songs that are not in the library.
    apple_in: bool,
    links: HashMap<String, Count>,
}

#[derive(Serialize)]
pub struct Paired {
    connected: bool,
    stand: Stand,
    /// As last seen, also when it is not connected now.
    room: Option<Room>,
}

#[tauri::command]
pub async fn get_status(app: State<'_, Shared>) -> Result<Status, String> {
    // The first look at the sign-in asks the keychain, which can wait for the user.
    background(&app, |app| {
        let cfg = app.store.load();
        let signed_in = app.session.signed_in();
        let d = app.devices();
        let connected = |dev: &Device| {
            if dev.kind == "mtp" {
                d.watch.as_ref().is_some_and(|w| is_paired_watch(dev, w))
            } else {
                find_volume(dev, &d.volumes).is_some()
            }
        };
        let latest = app.state.latest(&cfg, &connected);
        // Something came in, and the devices get it in a moment.
        let soon = app.news.load(Ordering::Relaxed) && !cfg.paused;
        Status {
            latest: latest.map(|(at, m)| format!("{at}  {}", m.text(&cfg.language))),
            signed_in,
            apple: AppleMusic::default().is_there(),
            apple_in: app.session.apple().is_some(),
            links: cfg.links.iter().map(|l| (l.id.clone(), app.links.count(&l.id))).collect(),
            revision: cfg.revision,
            fresh: app.fresh().clone(),
            view: app.state.view(&cfg.language),
            paired: cfg
                .devices
                .iter()
                .map(|dev| Paired {
                    // While it is being ejected its disk is gone before the system is done with it.
                    connected: connected(dev)
                        || app.state.leaving(&dev.key()) == Some(Stand::Ejecting),
                    stand: app.state.stand(&cfg, dev, soon && dev.auto_sync),
                    room: app.known.room(&dev.key()),
                })
                .collect(),
            volumes: d.volumes.clone(),
            watch: d.watch.clone(),
            watch_error: d.watch_error.as_ref().map(|m| m.text(&cfg.language)),
        }
    })
    .await
}

#[tauri::command]
pub async fn find_devices(app: State<'_, Shared>) -> Result<(), String> {
    background(&app, |app| {
        app.look_for_volumes();
        app.look_for_watch();
    })
    .await
}

#[tauri::command]
pub async fn fetch_playlists(app: State<'_, Shared>) -> Result<Vec<RemotePlaylist>, String> {
    background(&app, |app| {
        let lang = app.lang();
        library(&mut Web::new(&app.session, &lang)).map_err(|m| m.text(&lang))
    })
    .await?
}

/// Ask a music service something for the page.
async fn ask_service<T: Send + 'static>(
    app: State<'_, Shared>,
    service: String,
    work: impl FnOnce(&mut dyn Service) -> Result<T, Msg> + Send + 'static,
) -> Result<T, String> {
    background(&app, move |app| {
        let answer = app.with_service(&service, work).ok_or("error.generic")?;
        answer.map_err(|m| m.text(&app.lang()))
    })
    .await?
}

#[tauri::command]
pub async fn service_playlists(
    app: State<'_, Shared>,
    service: String,
) -> Result<Vec<Playlist>, String> {
    ask_service(app, service, |s| s.playlists()).await
}

#[tauri::command]
pub async fn link_search(
    app: State<'_, Shared>,
    service: String,
    text: String,
) -> Result<Vec<Song>, String> {
    ask_service(app, service, move |s| s.search(&text)).await
}

/// Find podcasts by name, or by an address that the user gives.
#[tauri::command]
pub async fn podcast_search(app: State<'_, Shared>, text: String) -> Result<Vec<Found>, String> {
    background(&app, move |app| {
        let lang = app.lang();
        podcast::search(&podcast::Web, &text, &lang).map_err(|m| m.text(&lang))
    })
    .await?
}

#[tauri::command]
pub async fn link_matches(app: State<'_, Shared>, id: String) -> Result<Vec<Match>, String> {
    background(&app, move |app| app.links.matches(&id)).await
}

/// The user's own choice for one song. Nothing: do not bring it over.
#[tauri::command]
pub async fn link_choose(
    app: State<'_, Shared>,
    id: String,
    song: String,
    pick: Option<Song>,
) -> Result<(), String> {
    background(&app, move |app| {
        app.links.choose(&app.state, &id, &song, pick).map_err(|m| m.text(&app.lang()))
    })
    .await?
}

/// `automatic`: OffSync goes on by itself after a choice, so a pause holds.
#[tauri::command]
pub fn link_run(app: State<Shared>, id: String, automatic: bool) {
    let app = app.inner().clone();
    if automatic {
        std::thread::spawn(move || app.link(&id, Start::Automatic));
    // Known before the page asks how it goes.
    } else if app.state.ask_link(&id) {
        std::thread::spawn(move || app.link_in_turn(&id));
    }
}

/// Look for a song in Apple Music, so that the user can add it to the library.
#[tauri::command]
pub async fn open_apple_search(app: State<'_, Shared>, text: String) -> Result<(), String> {
    background(&app, move |app| {
        offsync_core::apple::open_search(&text).map_err(|m| m.text(&app.lang()))
    })
    .await?
}

#[derive(Serialize)]
pub struct Folder {
    name: String,
    path: PathBuf,
    tracks: usize,
}

#[derive(Serialize)]
pub struct Folders {
    path: PathBuf,
    parent: Option<PathBuf>,
    folders: Vec<Folder>,
}

/// The nearest folder that exists, starting from a path of the settings.
fn existing(app: &crate::App, path: &str) -> PathBuf {
    let mut at = expand_home(path, &app.env.home);
    while !at.is_dir() {
        if !at.pop() {
            return app.env.home.clone();
        }
    }
    if at.is_absolute() {
        at
    } else {
        app.env.home.clone()
    }
}

#[tauri::command]
pub async fn list_folders(app: State<'_, Shared>, path: String) -> Result<Folders, String> {
    background(&app, move |app| {
        let path = existing(app, &path);
        let mut folders: Vec<Folder> = std::fs::read_dir(&path)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
            .filter(|(name, _)| !name.starts_with('.'))
            .map(|(name, path)| Folder { tracks: audio_files(&path).len(), name, path })
            .collect();
        folders.sort_by_key(|f| f.name.to_lowercase());
        Folders { parent: path.parent().map(Path::to_path_buf), path, folders }
    })
    .await
}

#[tauri::command]
pub async fn pick_folder(app: State<'_, Shared>, start: String) -> Result<Option<String>, String> {
    background(&app, move |app| {
        let start = existing(app, &start);
        let start = start.to_string_lossy();
        // The path goes along as an argument, never as a part of the script.
        let script = [
            "-e",
            "on run argv",
            "-e",
            "POSIX path of (choose folder with prompt \"OffSync\" default location (POSIX file (item 1 of argv)))",
            "-e",
            "end run",
        ];
        let choices: Vec<(&str, Vec<&str>)> = if cfg!(target_os = "macos") {
            vec![("/usr/bin/osascript", [&script[..], &[&start]].concat())]
        } else {
            vec![
                (
                    "/usr/bin/zenity",
                    vec!["--file-selection", "--directory", "--filename", &start],
                ),
                ("/usr/bin/kdialog", vec!["--getexistingdirectory", &start]),
            ]
        };
        let (exe, args) = choices.into_iter().find(|(e, _)| Path::new(e).exists())?;
        let r = run(Path::new(exe), &args, Duration::from_secs(600));
        let picked = r.out.trim_end_matches('\n');
        let picked = match picked.trim_end_matches('/') {
            "" => picked,
            shorter => shorter,
        };
        (r.ok && !picked.is_empty()).then(|| picked.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_startup(app: State<'_, Shared>) -> Result<bool, String> {
    background(&app, |app| app.startup.is_on()).await
}

/// Returns what the system has afterwards.
#[tauri::command]
pub async fn set_startup(
    handle: AppHandle,
    app: State<'_, Shared>,
    on: bool,
) -> Result<bool, String> {
    let now = background(&app, move |app| {
        app.startup.set(on).map_err(|e| {
            app.state.write(&format!("start at sign-in: {e}"));
            Msg::new("startup.failed").text(&app.lang())
        })?;
        Ok::<bool, String>(app.startup.is_on())
    })
    .await??;
    tray::show(&handle, now);
    Ok(now)
}

/// Close the window; OffSync goes on in the background.
#[tauri::command]
pub fn close_window(handle: AppHandle) {
    if let Some(w) = handle.get_webview_window("main") {
        let _ = w.close();
    }
}

#[tauri::command]
pub fn quit(handle: AppHandle) {
    handle.exit(0);
}

/// How much room a choice takes, before it is saved.
#[tauri::command]
pub async fn space(
    app: State<'_, Shared>,
    cfg: Config,
    counts: HashMap<String, u32>,
) -> Result<Vec<Space>, String> {
    background(&app, move |app| app.rules().space(&cfg.tidy(), &counts)).await
}

#[tauri::command]
pub async fn remove_rule(
    app: State<'_, Shared>,
    id: String,
    device: String,
    on_device: bool,
    downloads: bool,
) -> Result<Config, String> {
    background(&app, move |app| {
        let done = app.rules().remove(&id, &device, on_device, downloads);
        app.look_for_volumes();
        done.map_err(|m| m.text(&app.lang()))
    })
    .await?
}

/// Try a broken rule again. A folder that disappeared from the device is then made again.
#[tauri::command]
pub fn repair_rule(app: State<Shared>, id: String, devices: Vec<String>) {
    let app = app.inner().clone();
    std::thread::spawn(move || {
        for device in &devices {
            if app.state.broken(&id, device) == Some("rule.folder_gone") {
                app.rules().start_again(&id, device);
            }
        }
        app.download(false);
        if !devices.is_empty() {
            app.sync(How::Only(&devices));
        }
    });
}

/// Every song of a rule, for the list on the page.
#[tauri::command]
pub async fn rule_songs(app: State<'_, Shared>, id: String) -> Result<Vec<Listed>, String> {
    background(&app, move |app| songs_of(&app.store.load(), &id, &app.env.home)).await
}

/// The site of the maker, or the source of OffSync, in the browser of the user.
#[tauri::command]
pub async fn open_about(app: State<'_, Shared>, page: String) -> Result<(), String> {
    let page = match page.as_str() {
        "maker" => "https://megavibe.nl/",
        "source" => "https://github.com/rvartanov/OffSync",
        _ => return Err("error.generic".into()),
    };
    background(&app, move |app| offsync_core::podcast::open(page).map_err(|m| m.text(&app.lang())))
        .await?
}

/// The page of an episode, with its show notes, in the browser of the user.
#[tauri::command]
pub async fn open_episode(app: State<'_, Shared>, id: String, name: String) -> Result<(), String> {
    background(&app, move |app| {
        let cfg = app.store.load();
        let rule = cfg.playlists.iter().find(|r| r.id == id && r.is_podcast());
        let page = rule
            .ok_or_else(|| Msg::new("error.generic"))
            .and_then(|r| app.feeds.page(&offsync_core::podcast::Web, &r.feed, &name));
        page.and_then(|p| offsync_core::podcast::open(&p)).map_err(|m| m.text(&cfg.language))
    })
    .await?
}

/// Another try for the songs of a playlist that did not come in. After a download that is busy.
#[tauri::command]
pub fn retry_songs(app: State<Shared>, id: String) {
    let app = app.inner().clone();
    if !app.state.ask_missed(&id) {
        return;
    }
    std::thread::spawn(move || {
        let podcast = app.store.load().playlists.iter().any(|r| r.id == id && r.is_podcast());
        let task = if podcast { Task::Podcast } else { Task::Download };
        while app.state.missed_asked(&id, false) {
            if app.state.running(task) {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
            if podcast {
                app.download_podcasts(false, Some(&id));
            } else {
                app.download_songs(false, Some(&id));
            }
            // Tried, stopped or signed out: the next one is up to the user.
            if !app.state.running(task) {
                app.state.missed_asked(&id, true);
            }
        }
    });
}

#[tauri::command]
pub fn start(app: State<Shared>, task: String) {
    let app = app.inner().clone();
    std::thread::spawn(move || match task.as_str() {
        "download" => app.download(false),
        "sync" => {
            app.look_first();
            app.sync(How::All);
        }
        _ => {}
    });
}

/// Eject a player. `stop`: end a sync that is busy first.
#[tauri::command]
pub async fn eject_device(
    app: State<'_, Shared>,
    device: String,
    stop: bool,
) -> Result<(), String> {
    background(&app, move |app| {
        let done = app.rules().eject(&device, stop);
        app.look_for_volumes();
        // The page asks what to do then, so it gets the key.
        done.map_err(|m| match m.key {
            "dev.sync_busy" => m.key.to_string(),
            _ => m.text(&app.lang()),
        })
    })
    .await?
}

#[tauri::command]
pub fn stop(app: State<Shared>, task: String) {
    let tasks: &[Task] = match task.as_str() {
        "download" => &[Task::Download, Task::Podcast],
        "link" => &[Task::Link],
        _ => &[Task::Sync],
    };
    tasks.iter().for_each(|task| app.state.cancel(*task));
}

/// Keep a sign-in and say how that went.
fn keep_sign_in(app: &crate::App, cookies: Vec<Cookie>, done: Msg) -> bool {
    match app.session.replace(cookies) {
        Ok(false) => return false,
        Ok(true) => app.state.note(done),
        Err(e) => {
            app.state.write(&format!("keychain: {e}"));
            app.state.note(Msg::new("login.no_keychain"));
        }
    }
    true
}

/// A window to sign in at a service. `keep` gets its cookies until it says that it has the sign-in;
/// it says nothing when the window did not give them.
fn sign_in_window(
    handle: &AppHandle,
    app: &Shared,
    (label, address, title): (&str, &str, &'static str),
    keep: impl Fn(&crate::App, &dyn Fn() -> Option<Vec<Cookie>>) -> Option<bool> + Send + 'static,
) -> Result<(), String> {
    if let Some(w) = handle.get_webview_window(label) {
        let _ = w.set_focus();
        return Ok(());
    }
    let url = address.parse().map_err(|_| "error.generic")?;
    // `incognito`: nothing of this window is left on the disk when it closes.
    let window = WebviewWindowBuilder::new(handle, label, WebviewUrl::External(url))
        .title(Msg::new(title).text(&app.lang()))
        .inner_size(900.0, 680.0)
        .incognito(true)
        .on_navigation(|url| url.scheme() == "https" || url.as_str() == "about:blank")
        .user_agent(offsync_core::ytm::USER_AGENT)
        .build()
        .map_err(|e| e.to_string())?;
    let gone = Arc::new(AtomicBool::new(false));
    let closed = gone.clone();
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            closed.store(true, Ordering::Relaxed);
        }
    });
    let (app, name) = (app.clone(), label.to_string());
    std::thread::spawn(move || {
        let gone = || gone.load(Ordering::Relaxed);
        let read = || -> Option<Vec<Cookie>> {
            // Signing out closes the window: then nothing of it is kept.
            let cookies = window.cookies().ok().filter(|_| !gone())?;
            Some(
                cookies
                    .iter()
                    .map(|c| Cookie {
                        domain: c.domain().unwrap_or_default().into(),
                        path: c.path().unwrap_or("/").into(),
                        name: c.name().into(),
                        value: c.value().into(),
                        secure: c.secure().unwrap_or(false),
                    })
                    .collect(),
            )
        };
        // Until the window closes, or half an hour.
        let pause = Duration::from_secs(2);
        match offsync_core::session::wait_for_sign_in(900, pause, gone, || keep(&app, &read)) {
            Ok(()) => {
                let _ = window.close();
            }
            Err(unread) => app.state.write(&format!(
                "{name}: no sign-in found in the window; it gave no answer {unread} times"
            )),
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn open_login(handle: AppHandle, app: State<'_, Shared>) -> Result<(), String> {
    let window = ("login", "https://music.youtube.com/", "login.title");
    sign_in_window(&handle, app.inner(), window, |app, read| {
        if !offsync_core::session::holds_sign_in(&read()?) {
            return Some(false);
        }
        // The last cookies arrive with the page that follows the sign-in.
        std::thread::sleep(Duration::from_secs(3));
        Some(keep_sign_in(app, read()?, Msg::new("login.done")))
    })
}

/// Say how it went to keep or forget the sign-in at Apple Music.
fn keep_apple(app: &crate::App, cookie: Option<Cookie>, done: &'static str, not: &'static str) {
    match app.session.set_apple(cookie) {
        Ok(()) => app.state.note(Msg::new(done)),
        Err(e) => {
            app.state.write(&format!("keychain: {e}"));
            app.state.note(Msg::new(not));
        }
    }
}

#[tauri::command]
pub async fn open_apple_login(handle: AppHandle, app: State<'_, Shared>) -> Result<(), String> {
    let window = ("apple-login", "https://music.apple.com/", "apple.login_title");
    sign_in_window(&handle, app.inner(), window, |app, read| {
        let Some(cookie) = offsync_core::session::apple_sign_in(&read()?) else {
            return Some(false);
        };
        keep_apple(app, Some(cookie), "apple.login_done", "login.no_keychain");
        Some(true)
    })
}

#[tauri::command]
pub async fn apple_logout(handle: AppHandle, app: State<'_, Shared>) -> Result<(), String> {
    if let Some(w) = handle.get_webview_window("apple-login") {
        let _ = w.close();
    }
    background(&app, |app| keep_apple(app, None, "apple.login_out", "login.not_out")).await
}

/// The cookies of Chrome, of every site: the caller keeps only what it needs. `None`: not read. The
/// downloader wants an address to go to, and takes the cookies of that site along.
fn chrome_cookies(
    app: &crate::App,
    name: &str,
    address: &str,
) -> Option<(Vec<Cookie>, Vec<String>)> {
    let downloader = app.env.tool("yt-dlp")?;
    // The downloader writes the cookies of every site, so the file is private from the start and
    // gone as soon as it is read.
    let file = app.session.private_file(name).ok()?;
    write_private(&file, b"# Netscape HTTP Cookie File\n").ok()?;
    let path = file.to_string_lossy();
    let args = [
        "--ignore-config",
        "--cookies-from-browser",
        "chrome",
        "--cookies",
        &path,
        "--skip-download",
        "--flat-playlist",
        "--playlist-items",
        "0",
        address,
    ];
    let r = run(&downloader, &args, Duration::from_secs(180));
    let text = std::fs::read_to_string(&file);
    let _ = std::fs::remove_file(&file);
    let why = if r.stopped { "it took too long" } else { r.err.as_str() };
    // That nobody answers at the address on this computer is meant to be so.
    let why = why.lines().filter(|l| !l.trim().is_empty() && !l.contains("127.0.0"));
    Some((parse_cookie_file(&text.ok()?), why.take(3).map(str::to_string).collect()))
}

/// The sign-in was not in what came from Chrome. The messages of the downloader hold no cookie.
fn say_why(app: &crate::App, why: &[String]) {
    why.iter().for_each(|l| app.state.write(&format!("chrome: {l}")));
}

/// What came of taking over a sign-in from Chrome.
#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Taken {
    Done,
    /// It was not found, and what was there stays.
    None,
    /// macOS keeps the data of Chrome from other apps, without asking the user.
    Blocked,
}

fn chrome_blocked(app: &crate::App) -> bool {
    let folder = app.env.home.join("Library/Application Support/Google/Chrome");
    let blocked = cfg!(target_os = "macos") && offsync_core::session::kept_from(&folder);
    if blocked {
        app.state.note(Msg::new("chrome.blocked"));
    }
    blocked
}

/// The place in the settings of macOS where the user can allow it.
#[tauri::command]
pub async fn open_chrome_access(app: State<'_, Shared>) -> Result<(), String> {
    background(&app, |_| {
        let page =
            "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders";
        run(Path::new("/usr/bin/open"), &[page], Duration::from_secs(20));
    })
    .await
}

#[tauri::command]
pub async fn import_chrome(app: State<'_, Shared>) -> Result<Taken, String> {
    background(&app, |app| {
        if chrome_blocked(app) {
            return Taken::Blocked;
        }
        let (cookies, why) =
            chrome_cookies(app, "chrome", "https://music.youtube.com/").unwrap_or_default();
        let ok = keep_sign_in(app, cookies, Msg::new("login.imported"));
        if !ok {
            say_why(app, &why);
            app.state.note(Msg::new("login.not_imported"));
            return Taken::None;
        }
        Taken::Done
    })
    .await
}

/// In Chrome a passkey works, and in a window of OffSync it does not. Only the one cookie of Apple
/// Music is kept.
#[tauri::command]
pub async fn import_apple_chrome(app: State<'_, Shared>) -> Result<Taken, String> {
    background(&app, |app| {
        if chrome_blocked(app) {
            return Taken::Blocked;
        }
        // Nobody answers at this address: nothing of Chrome leaves the computer.
        let (cookies, why) =
            chrome_cookies(app, "chrome-apple", "http://127.0.0.1:9/").unwrap_or_default();
        match offsync_core::session::apple_sign_in(&cookies) {
            Some(cookie) => {
                keep_apple(app, Some(cookie), "apple.login_done", "login.no_keychain");
                return Taken::Done;
            }
            None if cookies.is_empty() => app.state.note(Msg::new("apple.chrome_unread")),
            None => app.state.note(Msg::new("apple.chrome_none")),
        }
        say_why(app, &why);
        Taken::None
    })
    .await
}

#[tauri::command]
pub async fn logout(handle: AppHandle, app: State<'_, Shared>) -> Result<(), String> {
    app.state.cancel(Task::Download);
    if let Some(w) = handle.get_webview_window("login") {
        let _ = w.close();
    }
    // An earlier version left its sign-in in the shared storage of the windows.
    if let Some(w) = handle.get_webview_window("main") {
        let _ = w.clear_all_browsing_data();
    }
    background(&app, |app| {
        let _ = std::fs::remove_file(app.env.data.join("cookies.txt"));
        match app.session.sign_out() {
            Ok(()) => app.state.note(Msg::new("login.out")),
            Err(e) => {
                app.state.write(&format!("keychain: {e}"));
                app.state.note(Msg::new("login.not_out"));
            }
        }
    })
    .await
}

#[derive(Serialize)]
pub struct Version {
    name: &'static str,
    version: String,
}

#[tauri::command]
pub async fn versions(app: State<'_, Shared>) -> Result<Vec<Version>, String> {
    background(&app, |app| {
        let mut list = vec![Version { name: "OffSync", version: env!("CARGO_PKG_VERSION").into() }];
        for name in ["yt-dlp", "deno", "ffmpeg", "libmtp"] {
            let version = match (name, app.env.tool(name)) {
                ("yt-dlp", Some(t)) => {
                    run(&t, &["--version"], Duration::from_secs(60)).out.trim().into()
                }
                _ => bundled_version(name),
            };
            list.push(Version { name, version });
        }
        list
    })
    .await
}

/// The highest version in GitHub's list of releases, a beta too. The list has no promised order.
fn newest(releases: &serde_json::Value) -> Option<(semver::Version, Changes)> {
    let all = releases.as_array()?.iter().filter_map(|r| {
        let tag = r.get("tag_name")?.as_str()?;
        Some((semver::Version::parse(tag.trim_start_matches('v')).ok()?, r))
    });
    let (version, release) = all.max_by(|a, b| a.0.cmp(&b.0))?;
    let text = release.get("body").and_then(|b| b.as_str()).unwrap_or_default();
    Some((version, Changes { nl: listed(text, "**Nieuw**"), en: listed(text, "**New**") }))
}

/// What is new in a version, in a few short lines.
#[derive(Serialize, Clone, Default, PartialEq, Debug)]
pub struct Changes {
    nl: Vec<String>,
    en: Vec<String>,
}

/// The list right under a heading in the text of a release, without its marks.
fn listed(text: &str, heading: &str) -> Vec<String> {
    let under = text.lines().map(str::trim).skip_while(|l| *l != heading).skip(1);
    let lines = under.skip_while(|l| l.is_empty()).map_while(|l| l.strip_prefix("- "));
    lines.take(12).map(|l| l.replace("**", "").chars().take(400).collect()).collect()
}

fn github(limit: u64) -> Option<reqwest::blocking::Client> {
    let client = reqwest::blocking::Client::builder().https_only(true).user_agent("OffSync");
    client.timeout(Duration::from_secs(limit)).build().ok()
}

fn latest() -> Option<(semver::Version, Changes)> {
    let url = "https://api.github.com/repos/rvartanov/OffSync/releases?per_page=30";
    newest(&github(20)?.get(url).send().ok()?.error_for_status().ok()?.json().ok()?)
}

/// The version of the downloader that its own update would take.
fn latest_downloader() -> Option<String> {
    let url = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
    let answer: serde_json::Value =
        github(20)?.get(url).send().ok()?.error_for_status().ok()?.json().ok()?;
    Some(answer.get("tag_name")?.as_str()?.to_string())
}

/// "2026.12.08" as numbers; `None` for anything else.
fn dated(version: &str) -> Option<Vec<u32>> {
    version.trim().split('.').map(|n| n.parse().ok()).collect()
}

/// New versions that are there to take.
#[derive(Serialize, Clone, Default, PartialEq)]
pub struct Fresh {
    offsync: Option<String>,
    /// What is new in that version of OffSync.
    changes: Changes,
    downloader: Option<String>,
    /// GitHub gave an answer about both.
    pub known: bool,
}

/// Look for new versions, and keep the answer for the page.
pub fn look(app: &crate::App) -> Fresh {
    // Not while an update changes what is there.
    let _one = app.versions.lock().unwrap_or_else(|e| e.into_inner());
    let own = semver::Version::parse(env!("CARGO_PKG_VERSION")).ok();
    // For each: `None` without an answer, then what was found before still counts.
    let offsync = latest().map(|(v, changes)| {
        own.is_some_and(|own| v > own).then(|| (v.to_string(), changes)).unzip()
    });
    let have = app.env.tool("yt-dlp").and_then(|t| {
        // A look changes nothing, so it does not make the copy that can be updated.
        dated(&run(&t, &["--version"], Duration::from_secs(60)).out)
    });
    let downloader = have.and_then(|have| {
        let new = latest_downloader()?;
        Some(dated(&new).is_some_and(|n| n > have).then_some(new))
    });
    let known = offsync.is_some() && downloader.is_some();
    let mut kept = app.fresh();
    if let Some((found, changes)) = offsync.filter(|_| !app.updating.load(Ordering::SeqCst)) {
        if let Some(v) = found.as_ref().filter(|_| kept.offsync != found) {
            app.state.note(Msg::new("update.there").with("version", v));
        }
        kept.offsync = found;
        kept.changes = changes.unwrap_or_default();
    }
    if let Some(found) = downloader {
        kept.downloader = found;
    }
    kept.known = known;
    kept.clone()
}

/// Is there something new? The user decides about installing it.
#[tauri::command]
pub async fn check_update(app: State<'_, Shared>) -> Result<Fresh, String> {
    background(&app, look).await
}

/// Get and check the new version. When nothing runs any more it takes the place of this one.
fn renew(app: &Shared, handle: &AppHandle, version: &semver::Version) -> Msg {
    let fetch = |name: &str, to: &Path| {
        let url =
            format!("https://github.com/rvartanov/OffSync/releases/download/v{version}/{name}");
        let client = github(1800).ok_or_else(|| std::io::Error::other("no client"))?;
        let answer = client.get(url).send().and_then(|a| a.error_for_status());
        let mut file = std::fs::File::create(to)?;
        answer.and_then(|mut a| a.copy_to(&mut file)).map(|_| ()).map_err(std::io::Error::other)
    };
    let Some(update) = app.update() else {
        return Msg::new(if cfg!(target_os = "macos") { "update.moved" } else { "update.new" })
            .with("version", version);
    };
    if app.updating.swap(true, Ordering::SeqCst) {
        return Msg::new("update.ready").with("version", version);
    }
    if let Err(why) = update.prepare(&version.to_string(), &fetch) {
        app.updating.store(false, Ordering::SeqCst);
        return why;
    }
    let (app, handle, version) = (app.clone(), handle.clone(), version.clone());
    let ready = Msg::new("update.ready").with("version", &version);
    std::thread::spawn(move || {
        // Never in the middle of a copy, and with time for a sync that follows a download to begin.
        let mut quiet = 0;
        while quiet < 10 {
            std::thread::sleep(Duration::from_secs(1));
            quiet = if app.state.idle() { quiet + 1 } else { 0 };
        }
        match update.replace().and_then(|()| update.start_after(std::process::id())) {
            Ok(()) => handle.exit(0),
            Err(why) => {
                app.state.write(&format!("update failed: {why}"));
                app.state.note(Msg::new("update.failed").with("version", &version));
                app.updating.store(false, Ordering::SeqCst);
                // It is still there to take.
                app.fresh().offsync = Some(version.to_string());
            }
        }
    });
    ready
}

/// One button for everything: the downloader by itself, because YouTube changes often, and OffSync
/// with the other programs that it brings along.
#[tauri::command]
pub async fn update(app: State<'_, Shared>, handle: AppHandle) -> Result<Vec<String>, String> {
    let shared = app.inner().clone();
    background(&app, move |app| {
        let _one = app.versions.lock().unwrap_or_else(|e| e.into_inner());
        // The downloader checks the checksum of its own release before it replaces itself.
        let updated = app.env.updatable_downloader().and_then(|t| {
            let limit = Duration::from_secs(180);
            let ok = run(&t, &["--ignore-config", "--update-to", "stable"], limit).ok;
            let version = run(&t, &["--version"], limit).out.trim().to_string();
            (ok && !version.is_empty()).then_some(version)
        });
        let own = env!("CARGO_PKG_VERSION");
        let offsync = match latest() {
            Some((v, _)) if semver::Version::parse(own).is_ok_and(|own| v > own) => {
                renew(&shared, &handle, &v)
            }
            Some(_) => Msg::new("update.current").with("version", own),
            None => Msg::new("update.unknown"),
        };
        {
            let mut fresh = app.fresh();
            if updated.is_some() {
                fresh.downloader = None;
            }
            if app.updating.load(Ordering::SeqCst) {
                fresh.offsync = None;
            }
        }
        let downloader = match updated {
            Some(v) => Msg::new("update.downloader").with("version", v),
            None => Msg::new("update.downloader_failed"),
        };
        let lang = app.lang();
        [offsync, downloader].iter().map(|m| m.text(&lang)).collect()
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::{dated, newest, Changes};
    use serde_json::json;

    #[test]
    fn a_later_date_is_a_newer_downloader() {
        assert!(dated("2026.12.08") > dated("2026.11.30\n"));
        assert!(dated("2026.12.08.1") > dated("2026.12.08"));
        assert_eq!(dated("2026.12.08"), dated("2026.12.8"));
        assert_eq!(dated("nightly"), None);
    }

    #[test]
    fn nothing_that_breaks_a_sign_in_page_is_in_every_window() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        // Tauri would put it in the page of Apple too, which then never shows its sign-in button.
        assert_ne!(conf["app"]["security"]["freezePrototype"], true);
        // The own page does it itself, before its other scripts.
        let page = include_str!("../../frontend/index.html");
        let first = page.find("<script").unwrap();
        assert!(page[first..].starts_with("<script src=\"first.js\">"));
    }

    #[test]
    fn the_highest_release_is_the_newest_whatever_the_order() {
        let of = |tags: &[&str]| {
            let list: Vec<_> = tags.iter().map(|t| json!({ "tag_name": t })).collect();
            newest(&json!(list)).map(|(v, _)| v.to_string())
        };
        assert_eq!(
            of(&["v0.1.0-beta.1", "v0.1.0-beta.10", "v0.1.0-beta.2"]).unwrap(),
            "0.1.0-beta.10"
        );
        assert_eq!(of(&["v0.1.1", "v0.2.0-beta.1"]).unwrap(), "0.2.0-beta.1");
        assert_eq!(of(&["v0.1.0-beta.2", "v0.1.0"]).unwrap(), "0.1.0");
        assert_eq!(of(&["nonsense", "v0.1.0"]).unwrap(), "0.1.0");
        assert_eq!(of(&[]), None);
        assert_eq!(newest(&json!({ "message": "Not Found" })), None);
    }

    #[test]
    fn a_new_release_says_what_is_new_in_both_languages() {
        let body = "**New**\r\n\r\n- **One:** first.\r\n- Second.\r\n\r\nText.\r\n- no\r\n\r\n---\r\n**Nieuw**\r\n- Eerste.";
        let list = json!([{ "tag_name": "v1.0.0", "body": body }, { "tag_name": "v0.9.0" }]);
        let new = newest(&list).unwrap().1;
        assert_eq!(new.en, ["One: first.", "Second."]);
        assert_eq!(new.nl, ["Eerste."]);
        let none = json!([{ "tag_name": "v1.0.0", "body": null }]);
        assert_eq!(newest(&none).unwrap().1, Changes::default());
    }

    #[test]
    fn this_version_says_what_is_new() {
        let all: serde_json::Value =
            serde_json::from_str(include_str!("../../frontend/changes.json")).unwrap();
        let all = all.as_array().unwrap();
        assert_eq!(all[0]["version"], env!("CARGO_PKG_VERSION"));
        for one in all {
            let count = |lang: &str| one[lang].as_array().map_or(0, Vec::len);
            assert!(count("nl") > 0 && count("nl") == count("en"), "{}", one["version"]);
        }
    }
}
