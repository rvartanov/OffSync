//! The window around `offsync-core`. Only the own page may call the commands here; the sign-in
//! window shows a page of YouTube and gets no access to them.

mod commands;
mod keychain;
mod tray;
mod window;

use commands::Fresh;
use offsync_core::apple::AppleMusic;
use offsync_core::config::{Config, Device, Store};
use offsync_core::device::{
    find_volume, is_paired_watch, mount_points, room, volumes, watch_on_usb, Volume,
};
use offsync_core::i18n::Msg;
use offsync_core::known::{Known, Room};
use offsync_core::links::{Memory, Runner, Service, Start, YouTube};
use offsync_core::local;
use offsync_core::mtp::Watch;
use offsync_core::podcast::{self, Feeds, Podcasts};
use offsync_core::proc::run;
use offsync_core::rip::Rip;
use offsync_core::rules::Rules;
use offsync_core::session::Session;
use offsync_core::shop::Shop;
use offsync_core::startup::{Startup, BACKGROUND};
use offsync_core::state::{Stand, State, Task};
use offsync_core::sync::{How, Sync};
use offsync_core::tools::Env;
use offsync_core::transcode::Rates;
use offsync_core::update::Update;
use offsync_core::ytm::Web;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};
use tauri::Manager;

#[derive(Default)]
pub struct Devices {
    pub volumes: Vec<Volume>,
    pub watch: Option<Watch>,
    /// Why the watch could not be read.
    pub watch_error: Option<Msg>,
}

pub struct App {
    pub env: Env,
    pub state: State,
    pub store: Store,
    pub session: Session,
    pub rates: Rates,
    pub known: Known,
    /// What is known of the songs of rules between music services.
    pub links: Memory,
    feeds: Feeds,
    pub startup: Startup,
    devices: Mutex<Devices>,
    /// A playlist changed since the last automatic sync.
    news: AtomicBool,
    /// A new version is being fetched, or is ready and waits until nothing runs.
    updating: AtomicBool,
    /// What the last look for new versions found.
    fresh: Mutex<Fresh>,
    /// One look or update at a time.
    versions: Mutex<()>,
}

pub type Shared = Arc<App>;

impl App {
    /// `Ok(None)`: OffSync runs already. Two at once would work on the same player.
    fn new(bins: Vec<PathBuf>) -> std::io::Result<Option<(Self, std::fs::File)>> {
        let home = dirs::home_dir().unwrap_or_default();
        let (data, log) = if cfg!(target_os = "macos") {
            (
                home.join("Library/Application Support/OffSync"),
                home.join("Library/Logs/offsync.log"),
            )
        } else {
            let data = dirs::data_dir().unwrap_or_default().join("offsync");
            (data.clone(), data.join("offsync.log"))
        };
        offsync_core::files::private_dir(&data)?;
        // Before anything else: `Session` cleans up what an earlier run left.
        let lock = std::fs::File::create(data.join("lock"))?;
        if lock.try_lock().is_err() {
            if !in_background() {
                window::ask_to_open(&data);
            }
            return Ok(None);
        }
        let app = App {
            state: State::new(log),
            store: Store {
                path: data.join("config.json"),
                older: home.join(".config/shokz-sync/config.json"),
            },
            session: Session::new(Box::new(keychain::Keychain), &data),
            rates: Rates::default(),
            known: Known::load(data.join("known.json")),
            links: Memory::load(data.join("links.json")),
            feeds: Feeds::default(),
            startup: Startup::new(&home, &dirs::config_dir().unwrap_or_default(), program()?),
            devices: Mutex::default(),
            news: AtomicBool::new(false),
            updating: AtomicBool::new(false),
            fresh: Mutex::default(),
            versions: Mutex::default(),
            env: Env { home, data, bins },
        };
        if app.store.is_older() {
            app.known.follow_older_version();
        }
        app.share_podcast_folder();
        Ok(Some((app, lock)))
    }

    pub fn devices(&self) -> MutexGuard<'_, Devices> {
        self.devices.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn look_for_volumes(&self) {
        let begin = Instant::now();
        let found = volumes();
        for d in &self.store.load().devices {
            if find_volume(d, &found).is_some() {
                self.state.is_back(&d.key(), begin);
            }
        }
        self.saw(&found);
        self.devices().volumes = found;
    }

    fn saw(&self, volumes: &[Volume]) {
        let cfg = self.store.load();
        for d in cfg.devices.iter().filter(|d| d.kind == "mass") {
            if let Some(v) = find_volume(d, volumes) {
                self.rules().saw(&cfg, d, v);
            }
        }
    }

    /// The user can put something on a disk or take it off at any moment.
    fn look_at_room(&self) {
        let mut volumes = self.devices().volumes.clone();
        let mut changed = false;
        for v in &mut volumes {
            if let Some(now) = room(&v.path).filter(|r| (r.free, r.total) != (v.free, v.total)) {
                (v.free, v.total, changed) = (now.free, now.total, true);
            }
        }
        if changed {
            self.saw(&volumes);
            // Another look can have found other disks meanwhile.
            for v in &mut self.devices().volumes {
                if let Some(now) = volumes.iter().find(|n| (&n.uuid, &n.path) == (&v.uuid, &v.path))
                {
                    (v.free, v.total) = (now.free, now.total);
                }
            }
        }
    }

    /// Look at the watch itself, which other programs then cannot use for a moment. Not during a
    /// sync: that would break off a transfer.
    pub fn look_for_watch(&self) {
        let busy = || self.state.running(Task::Sync);
        let Some(found) = offsync_core::mtp::detect_unless(&self.env, &busy) else {
            return;
        };
        let (watch, error) = match found {
            Ok(w) => (w, None),
            Err(e) => (None, Some(e)),
        };
        if let Some((w, (free, total))) =
            watch.as_ref().and_then(|w| Some((w, w.free.zip(w.total)?)))
        {
            let cfg = self.store.load();
            for d in cfg.devices.iter().filter(|d| d.kind == "mtp" && is_paired_watch(d, w)) {
                self.known.saw(&d.key(), Room { free, total });
            }
        }
        let mut d = self.devices();
        d.watch = watch;
        d.watch_error = error;
    }

    pub fn rules(&self) -> Rules<'_> {
        Rules {
            env: &self.env,
            state: &self.state,
            store: &self.store,
            rates: &self.rates,
            known: &self.known,
        }
    }

    /// Settings of a version that gave each podcast its own folder on a device: from now on they share
    /// one. The next sync brings the episodes over.
    fn share_podcast_folder(&self) {
        let named = |c: &mut Config| {
            let used = |device: &str, folder: &str, playlist: &str| {
                self.known.filled(device, folder).is_some_and(|f| f.playlist != playlist)
            };
            c.name_folders(used, |device, playlist| self.known.folder_of(device, playlist));
        };
        let before = self.store.load();
        let mut now = before.clone();
        named(&mut now);
        if now.playlists != before.playlists {
            let _ = self.store.change(named);
        }
    }

    /// Settings from the window, with folders for the rules that are new. `None` when the window had
    /// an older copy.
    pub fn save(&self, cfg: Config) -> std::io::Result<Option<Config>> {
        let used = |device: &str, folder: &str, playlist: &str| {
            self.known.filled(device, folder).is_some_and(|f| f.playlist != playlist)
        };
        let saved = self.store.replace(cfg, |c| {
            c.name_folders(used, |device, playlist| self.known.folder_of(device, playlist));
            c.number_links();
        })?;
        if saved.as_ref().is_some_and(|c| c.paused) {
            self.state.pause();
        }
        Ok(saved)
    }

    pub fn lang(&self) -> String {
        self.store.load().language
    }

    /// Songs and episodes, beside each other. `quiet`: OffSync started this itself.
    pub fn download(&self, quiet: bool) {
        std::thread::scope(|both| {
            both.spawn(|| self.download_podcasts(quiet, None));
            self.download_songs(quiet, None);
        });
    }

    /// The devices hear of it when something new came in.
    pub fn download_songs(&self, quiet: bool, only: Option<&str>) {
        let rip = Rip {
            env: &self.env,
            state: &self.state,
            store: &self.store,
            session: &self.session,
            pause: Duration::from_millis(1200),
            quiet,
            only,
        };
        if rip.run(&mut Web::new(&self.session, &self.lang())) == Some(true) {
            self.something_new();
        }
    }

    pub fn download_podcasts(&self, quiet: bool, only: Option<&str>) {
        let podcasts = Podcasts {
            env: &self.env,
            state: &self.state,
            store: &self.store,
            feeds: &self.feeds,
            web: &podcast::Web,
            pause: Duration::from_secs(5),
            quiet,
            only,
        };
        if podcasts.start() == Some(true) {
            self.something_new();
        }
    }

    /// Music came in or left: the devices do not have everything any more.
    fn something_new(&self) {
        self.news.store(true, Ordering::Relaxed);
        self.state.something_new();
    }

    /// Before a device is filled: begin to look for what is new. The sync sees that this runs, so a
    /// player is ejected only when that is on it too.
    pub fn look_first(self: &Shared) {
        if !self.store.load().live {
            return;
        }
        self.feeds.ask_all();
        let (songs, podcasts) = (self.clone(), self.clone());
        let looks = [
            (Task::Download, std::thread::spawn(move || songs.download_songs(true, None))),
            (Task::Podcast, std::thread::spawn(move || podcasts.download_podcasts(true, None))),
        ];
        for _ in 0..40 {
            if looks.iter().all(|(task, look)| look.is_finished() || self.state.running(*task)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// False when it could not begin, because of another one or a removal.
    pub fn sync(&self, how: How) -> bool {
        let sync = Sync {
            env: &self.env,
            state: &self.state,
            store: &self.store,
            session: &self.session,
            rates: &self.rates,
            known: &self.known,
        };
        let mut web = Web::new(&self.session, &self.lang());
        let mut begun = sync.run(&mut web, how);
        // One that only takes along what comes in makes way.
        while !begun && self.state.end_following() {
            std::thread::sleep(Duration::from_millis(200));
            begun = sync.run(&mut web, how);
        }
        self.look_for_volumes();
        if self.devices().watch.is_some() {
            self.look_for_watch();
        }
        begun
    }

    /// A sync that the user wants. When something else is first, it follows after that.
    pub fn sync_asked(&self, devices: Option<&[String]>) {
        if self.sync(devices.map_or(How::All, How::Only)) {
            return;
        }
        match devices {
            Some(devices) => devices.iter().for_each(|d| self.state.ask_sync(d)),
            None => {
                let there = self.there(&self.store.load(), watch_on_usb());
                there.iter().for_each(|d| self.state.ask_sync(d));
            }
        }
    }

    /// Bring to these devices what comes in, for as long as the download goes on.
    fn sync_what_comes(&self, devices: &[String], asked: bool) {
        let sync = Sync {
            env: &self.env,
            state: &self.state,
            store: &self.store,
            session: &self.session,
            rates: &self.rates,
            known: &self.known,
        };
        sync.follow(devices, asked);
        self.look_for_volumes();
    }

    /// Ask a music service. `None` for a name that OffSync does not know.
    pub fn with_service<T>(
        &self,
        service: &str,
        work: impl FnOnce(&mut dyn Service) -> T,
    ) -> Option<T> {
        match service {
            "apple" => {
                let shop = self.session.apple().map(Shop::new);
                Some(work(&mut AppleMusic::default().and_shop(shop)))
            }
            "youtube" => {
                let mut web = Web::new(&self.session, &self.lang());
                let pause = Duration::from_millis(400);
                Some(work(&mut YouTube { web: &mut web, pause }))
            }
            _ => None,
        }
    }

    /// Bring the target of a rule between music services up to date.
    /// False when something else was busy.
    pub fn link(&self, id: &str, start: Start) -> bool {
        let cfg = self.store.load();
        let Some(link) = cfg.links.iter().find(|l| l.id == id) else { return true };
        let runner = Runner { state: &self.state, store: &self.store, memory: &self.links };
        self.with_service(&link.source.service, |source| {
            self.with_service(&link.target.service, |target| runner.run(id, start, source, target))
        })
        .flatten()
        .unwrap_or(true)
    }

    /// The same for a rule that the user asked for, as soon as it is its turn.
    pub fn link_in_turn(&self, id: &str) {
        while let Some(now) = self.state.link_turn(id) {
            if now && self.link(id, Start::Now) {
                // Also when the rule is gone.
                self.state.link_had_turn(id);
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// Only while the Music app is open: OffSync does not start it by itself.
    fn follow_links(&self, cfg: &Config) {
        let due: Vec<_> = cfg.links.iter().filter(|l| l.enabled).collect();
        if due.is_empty() || !AppleMusic::default().is_running() {
            return;
        }
        for link in due {
            self.link(&link.id, Start::Automatic);
        }
    }

    /// Before anything uses these folders.
    fn gather_podcasts(&self) {
        let home = &self.env.home;
        if self.store.load().gather_podcasts(home) {
            // Asked again: the folders have moved by now, so this only writes down where they are.
            let kept = self.store.change(|c| _ = c.gather_podcasts(home));
            if let Err(why) = kept {
                self.state.write(&format!("the folders of podcasts: {why}"));
            }
        }
    }

    /// Things left by an earlier version or before an update of the app.
    fn tidy_up(&self) {
        self.session.take_over_file(&self.env.data.join("cookies.txt"));
        // Converted copies are no longer kept.
        let _ = std::fs::remove_dir_all(self.env.data.join("transcode"));
        let own = self.env.data.join("bin").join("yt-dlp");
        if own.is_file() {
            let r = run(&own, &["--version"], Duration::from_secs(60));
            self.env.drop_older_downloader(r.out.trim());
        }
    }

    /// What can renew this app; nothing on Linux, and nothing when it runs from a disk image.
    fn update(&self) -> Option<Update> {
        let exe = std::env::current_exe().ok().filter(|_| cfg!(target_os = "macos"))?;
        Update::new(&exe, &self.env.data)
    }

    /// The paired devices that are connected.
    fn there(&self, cfg: &Config, watch: bool) -> BTreeSet<String> {
        self.present(cfg, watch, |d| d.enabled)
    }

    /// The ones that sync by themselves.
    fn ready(&self, cfg: &Config, watch: bool) -> BTreeSet<String> {
        let mut ready = self.present(cfg, watch, |d| d.enabled && d.auto_sync);
        ready.retain(|d| !self.state.is_let_go(d));
        ready
    }

    fn present(&self, cfg: &Config, watch: bool, which: fn(&Device) -> bool) -> BTreeSet<String> {
        let volumes = &self.devices().volumes;
        cfg.devices
            .iter()
            .filter(|d| which(d))
            .filter(|d| if d.kind == "mtp" { watch } else { find_volume(d, volumes).is_some() })
            .map(|d| d.key())
            .collect()
    }

    /// Did the user change the music in a folder that a rule brings to a device?
    fn folders_changed(&self, cfg: &Config, before: &mut HashMap<String, u64>) -> bool {
        let mut changed = false;
        for rule in cfg.playlists.iter().filter(|r| r.enabled && r.is_folder()) {
            if let Some(now) = local::state(cfg, rule, &self.env.home) {
                changed |= before.insert(rule.id.clone(), now).is_some_and(|was| was != now);
            }
        }
        changed
    }

    /// Once a day, is there a new version? It is only said, never installed by itself.
    fn follow_versions(&self) {
        const EVERY: Duration = Duration::from_secs(24 * 60 * 60);
        const AGAIN: Duration = Duration::from_secs(60 * 60);
        // By the clock of the wall: the other one stands still while the computer sleeps.
        let mut looked: Option<(SystemTime, Duration)> = None;
        loop {
            std::thread::sleep(Duration::from_secs(10));
            let cfg = self.store.load();
            // Also when the clock was put back.
            let due = looked.is_none_or(|(at, wait)| {
                at.elapsed().is_ok_and(|gone| gone >= wait) || at > SystemTime::now()
            });
            if cfg.check_updates && !cfg.paused && due {
                let known = commands::look(self).known;
                looked = Some((SystemTime::now(), if known { EVERY } else { AGAIN }));
            }
        }
    }

    fn fresh(&self) -> MutexGuard<'_, Fresh> {
        self.fresh.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Do this again and again, as often as the user chose, unless automatic sync is paused.
    fn follow(&self, any: fn(&Config) -> bool, mut look: impl FnMut(&Config)) {
        let mut looked: Option<Instant> = None;
        loop {
            let cfg = self.store.load();
            let due = looked.is_none_or(|at| at.elapsed() >= cfg.every());
            if due && cfg.live && !cfg.paused && any(&cfg) {
                look(&cfg);
                // From its end, so that the devices have time to finish in between.
                looked = Some(Instant::now());
            }
            std::thread::sleep(Duration::from_secs(10));
        }
    }

    /// Playlists and folders of the user, and the rules between music services.
    fn follow_playlists(&self) {
        let mut folders = HashMap::new();
        let any =
            |cfg: &Config| !cfg.links.is_empty() || cfg.playlists.iter().any(|r| !r.is_podcast());
        self.follow(any, |cfg| {
            self.follow_links(cfg);
            if self.folders_changed(cfg, &mut folders) {
                self.something_new();
            }
            if cfg.playlists.iter().any(|r| !r.is_podcast()) {
                self.download_songs(true, None);
            }
        });
    }

    fn follow_podcasts(&self) {
        let any = |cfg: &Config| cfg.playlists.iter().any(|r| r.is_podcast());
        self.follow(any, |_| self.download_podcasts(true, None));
    }

    /// Sync a paired device when it is connected, and again when its playlists changed, unless
    /// automatic sync is paused.
    fn follow_devices(self: &Shared) {
        let mut mounted: HashSet<PathBuf> = mount_points().into_iter().collect();
        self.look_for_volumes();
        let cfg = self.store.load();
        let watches =
            |cfg: &Config| cfg.devices.iter().any(|d| d.kind == "mtp" && d.enabled && d.auto_sync);
        // What was connected before OffSync started waits for "Sync now" or for a new song.
        let mut before = self.ready(&cfg, watches(&cfg) && watch_on_usb());
        // The last answer, and the one for which the watch itself was looked at.
        let mut seen = false;
        let mut garmin = false;
        let mut round = 0u32;
        let mut tries = 0;
        let mut waiting = BTreeSet::new();
        let mut arrived = false;
        loop {
            std::thread::sleep(Duration::from_secs(4));
            let cfg = self.store.load();
            let now: HashSet<PathBuf> = mount_points().into_iter().collect();
            // An ejected device can be back between two looks, and then its cable has to stay again.
            let ejected = |d: &Device| self.state.leaving(&d.key()) == Some(Stand::Ejected);
            if now != mounted || cfg.devices.iter().any(ejected) {
                self.look_for_volumes();
                mounted = now;
            } else {
                self.look_at_room();
            }
            // Asked less often when no sync waits for it.
            let often = watches(&cfg);
            let on_usb = if often || round.is_multiple_of(4) { watch_on_usb() } else { seen };
            seen = on_usb;
            round = round.wrapping_add(1);
            // Shown without a question, once each time it is connected. A sync has the watch for itself.
            // It can be busy at first, or in its other way of talking and switched over a bit later.
            let again = on_usb
                && tries < 8
                && round.is_multiple_of(4)
                && self.devices().watch_error.is_some();
            if on_usb != garmin {
                self.state.end_following();
            }
            if (on_usb != garmin || again) && !self.state.running(Task::Sync) {
                tries = if on_usb == garmin { tries + 1 } else { 0 };
                garmin = on_usb;
                self.look_for_watch();
            }
            let ready = self.ready(&cfg, often && on_usb);
            self.state.connected(&self.there(&cfg, on_usb));
            let fresh: Vec<String> = ready.difference(&before).cloned().collect();
            if !fresh.is_empty() && cfg.paused {
                self.state.note(Msg::new("sync.paused"));
            }
            arrived |= !fresh.is_empty() && !cfg.paused;
            waiting.extend(fresh);
            if self.news.swap(false, Ordering::Relaxed) {
                waiting.extend(ready.iter().cloned());
            }
            waiting.retain(|d| ready.contains(d));
            before = ready.clone();
            if cfg.paused {
                waiting.clear();
            }
            // A sync that could not do everything goes on, also one that the user asked for.
            let mut rest = self.state.take_unfinished(cfg.paused);
            if !rest.is_empty() {
                let there = self.there(&cfg, watch_on_usb());
                rest.retain(|d, _| there.contains(d) && !self.state.is_let_go(d));
            }
            // A sync or a removal that is still busy goes first.
            if self.state.running(Task::Sync) {
                rest.iter().for_each(|(d, asked)| _ = self.state.sync_later(d, *asked));
                // A device that was just connected does not wait for the whole download.
                if !waiting.is_empty() {
                    self.state.end_following();
                }
            } else if !waiting.is_empty() || !rest.is_empty() {
                let mut all = rest;
                std::mem::take(&mut waiting)
                    .into_iter()
                    .for_each(|d| _ = all.entry(d).or_default());
                let app = self.clone();
                // While paused there is only what the user asked for.
                let asked = cfg.paused;
                let look = std::mem::take(&mut arrived);
                std::thread::spawn(move || {
                    if look {
                        app.look_first();
                    }
                    let devices: Vec<String> = all.keys().cloned().collect();
                    let how = if asked { How::Only(&devices) } else { How::Automatic(&devices) };
                    if !app.sync(how) {
                        // Something else was first.
                        all.iter().for_each(|(d, asked)| _ = app.state.sync_later(d, *asked));
                    }
                });
            } else if self.state.has_come() {
                // While paused only what the user asked for.
                let mut devices = self.state.asked();
                devices
                    .retain(|d| self.there(&cfg, on_usb).contains(d) && !self.state.is_let_go(d));
                if !cfg.paused {
                    devices.extend(ready);
                }
                if devices.is_empty() {
                    // They go along with the sync after the next connection.
                    self.state.take_came();
                } else {
                    let (app, asked) = (self.clone(), cfg.paused);
                    let devices: Vec<String> = devices.into_iter().collect();
                    std::thread::spawn(move || app.sync_what_comes(&devices, asked));
                }
            }
        }
    }
}

/// The file that starts this app. An AppImage runs from a place that is gone afterwards.
fn program() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    // Another AppImage that started this app leaves the same names.
    let inside = std::env::var_os("APPDIR").is_some_and(|dir| exe.starts_with(dir));
    Ok(std::env::var_os("APPIMAGE").filter(|_| inside).map(PathBuf::from).unwrap_or(exe))
}

/// Started at sign-in, without a window.
fn in_background() -> bool {
    std::env::args().skip(1).any(|a| a == BACKGROUND)
}

fn main() {
    tauri::Builder::default()
        .setup(|tauri_app| {
            let arch = match std::env::consts::ARCH {
                "aarch64" => "arm64",
                _ => "x64",
            };
            let mut bins = Vec::new();
            if let Ok(resources) = tauri_app.path().resource_dir() {
                bins.push(resources.join("bin").join(arch));
            }
            // Left out of a real build, that would otherwise name this folder.
            #[cfg(debug_assertions)]
            {
                let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
                bins.push(here.join("../bin").join(arch));
            }
            if let (true, Ok(program)) = (cfg!(target_os = "linux"), std::env::current_exe()) {
                bins.extend(program.parent().map(|p| p.join("bin").join(arch)));
            }
            let Some((app, lock)) = App::new(bins)? else {
                eprintln!("OffSync is already running");
                std::process::exit(0);
            };
            let app: Shared = Arc::new(app);
            tauri_app.manage(lock);

            app.state.write(&format!("OffSync {} started", env!("CARGO_PKG_VERSION")));
            tauri_app.manage(app.clone());
            app.gather_podcasts();
            window::look(tauri_app.handle(), &app.store.load().theme);
            // Before the page can ask for another update.
            if let Some(update) = app.update() {
                update.clean();
            }
            let handle = tauri_app.handle();
            window::listen(handle, &app.env.data);
            app.startup.renew();
            tray::show(handle, in_background() || app.startup.is_on());
            if in_background() {
                window::without_dock(handle);
            } else {
                window::open(handle);
            }
            tray::follow(handle.clone(), app.clone());
            let devices = app.clone();
            std::thread::spawn(move || devices.follow_devices());
            let podcasts = app.clone();
            std::thread::spawn(move || podcasts.follow_podcasts());
            let versions = app.clone();
            std::thread::spawn(move || versions.follow_versions());
            std::thread::spawn(move || {
                app.tidy_up();
                app.follow_playlists();
            });
            Ok(())
        })
        .on_window_event(window::on_event)
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::set_config,
            commands::get_status,
            commands::find_devices,
            commands::fetch_playlists,
            commands::list_folders,
            commands::pick_folder,
            commands::get_startup,
            commands::set_startup,
            commands::close_window,
            commands::quit,
            commands::space,
            commands::service_playlists,
            commands::podcast_search,
            commands::link_matches,
            commands::link_search,
            commands::link_choose,
            commands::link_run,
            commands::eject_device,
            commands::open_apple_search,
            commands::remove_rule,
            commands::repair_rule,
            commands::retry_songs,
            commands::rule_songs,
            commands::open_about,
            commands::open_episode,
            commands::start,
            commands::stop,
            commands::open_login,
            commands::open_apple_login,
            commands::apple_logout,
            commands::import_chrome,
            commands::import_apple_chrome,
            commands::open_chrome_access,
            commands::logout,
            commands::versions,
            commands::check_update,
            commands::update,
        ])
        .build(tauri::generate_context!())
        .expect("OffSync could not start")
        .run(|handle, event| {
            match &event {
                // The last window closed. Quitting has a code.
                tauri::RunEvent::ExitRequested { code: None, api, .. }
                    if handle.state::<Shared>().startup.is_on() =>
                {
                    api.prevent_exit();
                }
                #[cfg(target_os = "macos")]
                tauri::RunEvent::Reopen { .. } => window::open(handle),
                _ => {}
            }
            // Stop what runs, so that no program goes on and no cookie file is left.
            if let (tauri::RunEvent::Exit, Some(app)) = (event, handle.try_state::<Shared>()) {
                let tasks = [Task::Download, Task::Podcast, Task::Sync];
                tasks.iter().for_each(|t| app.state.cancel(*t));
                for _ in 0..50 {
                    if !tasks.iter().any(|t| app.state.running(*t)) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                // Also when a sign-in is being taken over from Chrome.
                app.session.remove_files();
            }
        });
}
