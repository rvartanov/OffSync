//! Bring the players up to date with the playlists.

use crate::config::{Config, Device, Rule, Store};
use crate::device::{eject, find_volume, is_paired_watch, volumes};
use crate::files::{audio_files, file_name, relative_folder, same_name_key};
use crate::i18n::Msg;
use crate::library::{in_order, match_existing, Index};
use crate::mtp::{self, Watch};
use crate::session::Session;
use crate::state::{State, Task};
use crate::tools::Env;
use crate::transcode::{prepare, Rates};
use crate::usb::{self, Job};
use crate::ytm::{tracks, Browse};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub struct Sync<'a> {
    pub env: &'a Env,
    pub state: &'a State,
    pub store: &'a Store,
    pub session: &'a Session,
    pub rates: &'a Rates,
}

struct Music {
    files: Vec<PathBuf>,
    known: Vec<String>,
    /// The playlist was read completely just now.
    certain: bool,
}

/// What is connected and paired.
#[derive(Default)]
pub struct Targets {
    pub disk: Option<(PathBuf, String)>,
    pub watch: Option<Watch>,
}

impl Sync<'_> {
    fn paired<'c>(&self, cfg: &'c Config, kind: &str) -> Option<&'c Device> {
        cfg.devices.iter().find(|d| d.kind == kind && d.enabled)
    }

    fn targets(&self, cfg: &Config) -> Targets {
        let wants = |pick: fn(&Rule) -> bool| cfg.playlists.iter().any(|r| r.enabled && pick(r));
        let mut found = Targets::default();
        if let Some(d) = self.paired(cfg, "mass").filter(|_| wants(|r| r.to_shokz)) {
            found.disk = find_volume(d, &volumes()).map(|v| (v.path.clone(), v.name.clone()));
            if found.disk.is_none() {
                self.state.note(Msg::new("sync.not_connected").with("name", &d.name));
            }
        }
        if let Some(d) = self.paired(cfg, "mtp").filter(|_| wants(|r| r.to_garmin)) {
            match mtp::detect(self.env) {
                Ok(watch) => {
                    found.watch = watch.filter(|w| is_paired_watch(d, w));
                    if found.watch.is_none() {
                        self.state.note(Msg::new("sync.not_connected").with("name", &d.name));
                    }
                }
                Err(why) => self.state.note(why),
            }
        }
        found
    }

    fn music(&self, dir: &Path, rule: &Rule, web: &mut dyn Browse) -> Music {
        let index = Index::load(dir);
        let known = audio_files(dir).iter().map(|p| file_name(p)).collect();
        if self.session.signed_in() {
            if let Ok(songs) = tracks(web, &rule.id) {
                return Music {
                    files: in_order(&songs, &match_existing(&songs, dir, &index)),
                    known,
                    certain: true,
                };
            }
        }
        self.state.note(Msg::new("sync.uncertain").with("name", &rule.name));
        Music {
            files: index.last_seen(&rule.id, dir).unwrap_or_else(|| audio_files(dir)),
            known,
            certain: false,
        }
    }

    /// Returns false when a sync runs already.
    pub fn run(&self, web: &mut dyn Browse, preview: bool) -> bool {
        let Some(running) = self.state.start(Task::Sync) else {
            return false;
        };
        running.progress(Msg::new("sync.looking"));
        let cfg = self.store.load();
        let targets = self.targets(&cfg);
        self.to(&cfg, targets, web, preview, &running);
        true
    }

    fn to(
        &self,
        cfg: &Config,
        targets: Targets,
        web: &mut dyn Browse,
        preview: bool,
        running: &crate::state::Running,
    ) {
        if targets.disk.is_none() && targets.watch.is_none() {
            if cfg.devices.iter().all(|d| !d.enabled) {
                self.state.note(Msg::new("sync.no_device"));
            }
            return;
        }
        let mut folders = HashSet::new();
        let mut disk_ok = true;
        for rule in cfg.playlists.iter().filter(|r| r.enabled) {
            let disk = targets.disk.as_ref().filter(|_| rule.to_shokz);
            let watch = targets.watch.as_ref().filter(|_| rule.to_garmin);
            if disk.is_none() && watch.is_none() {
                continue;
            }
            if running.cancelled() {
                disk_ok = false;
                break;
            }
            let Some(dir) = cfg.rule_dir(rule, &self.env.home) else {
                self.state.note(Msg::new("rip.bad_folder").with("name", &rule.name));
                disk_ok = false;
                continue;
            };
            running.progress(Msg::new("sync.reading").with("name", &rule.name));
            let music = self.music(&dir, rule, web);
            // Two playlists in one folder would remove each other's songs.
            let mut free = |device: &str, folder: &str| {
                let first = folders.insert((device.to_string(), same_name_key(folder)));
                if !first {
                    self.state.note(
                        Msg::new("sync.same_folder")
                            .with("name", &rule.name)
                            .with("folder", folder),
                    );
                }
                first
            };
            let (for_disk, for_watch);
            let job = |wanted| Job {
                env: self.env,
                state: self.state,
                running,
                name: &rule.name,
                wanted,
                known: &music.known,
                certain: music.certain,
                preview,
            };
            if let Some((path, _)) = disk {
                disk_ok &= match relative_folder(&rule.dest_dir) {
                    None => {
                        self.state.note(Msg::new("sync.bad_folder").with("name", &rule.name));
                        false
                    }
                    Some(folder) if free("disk", &folder.to_string_lossy()) => {
                        let rate = cfg.bitrate(rule, false);
                        for_disk = prepare(self.env, self.rates, &music.files, rate, &usb::PLAYS);
                        usb::mirror(&job(&for_disk), path, &folder)
                    }
                    Some(_) => false,
                };
            }
            if let Some(watch) = watch {
                let folder = rule.watch_folder();
                if free("watch", &folder) {
                    let rate = cfg.bitrate(rule, true);
                    for_watch = prepare(self.env, self.rates, &music.files, rate, &mtp::PLAYS);
                    mtp::mirror(&job(&for_watch), watch, &folder);
                }
            }
        }
        if let Some((path, name)) = targets.disk {
            // After a problem the disk stays connected, so that it can be looked at.
            if cfg.auto_eject && !preview && disk_ok {
                self.state.note(if eject(&path) {
                    Msg::new("sync.ejected").with("name", name)
                } else {
                    Msg::new("sync.not_ejected").with("name", name)
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::MemoryStore;
    use crate::ytm::tests::Pages;
    use std::fs;
    use std::sync::Arc;

    #[test]
    fn two_playlists_never_share_a_folder_on_the_player() {
        let dir = tempfile::tempdir().unwrap();
        let disk = dir.path().join("disk");
        fs::create_dir(&disk).unwrap();
        let env = Env { home: dir.path().into(), data: dir.path().join("data"), bins: vec![] };
        let rule = |name: &str, dest: &str| {
            let music = dir.path().join("Music/OffSync").join(name);
            fs::create_dir_all(&music).unwrap();
            fs::write(music.join(format!("{name}.m4a")), name).unwrap();
            Rule {
                name: name.into(),
                id: format!("PL-{name}"),
                rip_dir: name.into(),
                dest_dir: dest.into(),
                ..Rule::default()
            }
        };
        let cfg = Config {
            auto_eject: false,
            playlists: vec![rule("one", "Mix"), rule("two", "mix"), rule("three", "../x")],
            ..Config::default()
        };
        let state = State::new(dir.path().join("x.log"));
        let store = Store { path: dir.path().join("c.json"), older: dir.path().join("d.json") };
        let session = Session::new(Box::new(Arc::new(MemoryStore::default())), &env.data);
        let sync = Sync {
            env: &env,
            state: &state,
            store: &store,
            session: &session,
            rates: &Rates::default(),
        };
        let targets = Targets { disk: Some((disk.clone(), "PLAYER".into())), watch: None };
        let running = state.start(Task::Sync).unwrap();
        sync.to(&cfg, targets, &mut Pages(vec![]), false, &running);
        assert!(disk.join("Mix/one.m4a").exists());
        assert!(!disk.join("Mix/two.m4a").exists());
        assert!(!dir.path().join("x").exists());
        assert!(state.keys().contains(&"sync.same_folder"));
        assert!(state.keys().contains(&"sync.bad_folder"));
        // Not signed in: copied what is there, and said so.
        assert!(state.keys().contains(&"sync.uncertain"));
    }
}
