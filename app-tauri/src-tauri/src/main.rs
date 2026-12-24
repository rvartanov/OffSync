//! The window around `offsync-core`. Only the own page may call the commands here; the sign-in
//! window shows a page of YouTube and gets no access to them.

mod commands;
mod keychain;

use offsync_core::config::Store;
use offsync_core::device::{find_volume, mount_points, volumes, Volume};
use offsync_core::i18n::Msg;
use offsync_core::mtp::Watch;
use offsync_core::proc::run;
use offsync_core::rip::Rip;
use offsync_core::session::Session;
use offsync_core::state::{State, Task};
use offsync_core::sync::{How, Sync};
use offsync_core::tools::Env;
use offsync_core::transcode::Rates;
use offsync_core::ytm::Web;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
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
    devices: Mutex<Devices>,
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
            devices: Mutex::default(),
            env: Env { home, data, bins },
        };
        Ok(Some((app, lock)))
    }

    pub fn devices(&self) -> MutexGuard<'_, Devices> {
        self.devices.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn look_for_volumes(&self) {
        let found = volumes();
        self.devices().volumes = found;
    }

    pub fn lang(&self) -> String {
        self.store.load().language
    }

    pub fn download(&self) {
        let rip = Rip {
            env: &self.env,
            state: &self.state,
            store: &self.store,
            session: &self.session,
            pause: Duration::from_millis(1200),
        };
        rip.run(&mut Web::new(&self.session, &self.lang()));
    }

    pub fn sync(&self, how: How) {
        let sync = Sync {
            env: &self.env,
            state: &self.state,
            store: &self.store,
            session: &self.session,
            rates: &self.rates,
        };
        sync.run(&mut Web::new(&self.session, &self.lang()), how);
        self.look_for_volumes();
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

    /// Sync a paired disk when it is connected.
    fn watch_disks(&self) {
        let mut known: HashSet<PathBuf> = mount_points().into_iter().collect();
        self.look_for_volumes();
        let mut waiting = false;
        loop {
            std::thread::sleep(Duration::from_secs(4));
            let now: HashSet<PathBuf> = mount_points().into_iter().collect();
            if now != known {
                self.look_for_volumes();
                let cfg = self.store.load();
                let paired = cfg.devices.iter().any(|d| {
                    d.kind == "mass"
                        && d.enabled
                        && find_volume(d, &self.devices().volumes)
                            .is_some_and(|v| !known.contains(&v.path))
                });
                if paired && cfg.paused {
                    self.state.note(Msg::new("sync.paused"));
                }
                // A sync that is still busy, with a watch for example, goes first.
                waiting |= paired && !cfg.paused;
                known = now;
            }
            if waiting && !self.state.running(Task::Sync) {
                waiting = false;
                self.sync(How::Player);
            }
        }
    }

    fn download_daily(&self) {
        loop {
            let cfg = self.store.load();
            let last: i64 = cfg.last_rip.parse().unwrap_or(0);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let due = now - last > 24 * 3600;
            if cfg.daily_rip && due && !cfg.playlists.is_empty() && self.session.signed_in() {
                self.download();
            }
            std::thread::sleep(Duration::from_secs(3600));
        }
    }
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
            if cfg!(debug_assertions) {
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
            let (disks, daily) = (app.clone(), app);
            std::thread::spawn(move || disks.watch_disks());
            std::thread::spawn(move || {
                daily.tidy_up();
                daily.download_daily();
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::set_config,
            commands::get_status,
            commands::find_devices,
            commands::fetch_playlists,
            commands::list_folders,
            commands::pick_folder,
            commands::start,
            commands::stop,
            commands::open_login,
            commands::import_chrome,
            commands::logout,
            commands::versions,
            commands::check_updates,
        ])
        .build(tauri::generate_context!())
        .expect("OffSync could not start")
        .run(|handle, event| {
            // Stop what runs, so that no program goes on and no cookie file is left.
            if let (tauri::RunEvent::Exit, Some(app)) = (event, handle.try_state::<Shared>()) {
                let tasks = [Task::Download, Task::Sync];
                tasks.iter().for_each(|t| app.state.cancel(*t));
                for _ in 0..50 {
                    if !tasks.iter().any(|t| app.state.running(*t)) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });
}
