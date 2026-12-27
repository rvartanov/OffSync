//! Settings, one JSON file for this user.

use crate::files::{relative_folder, same_name_key, sanitize, write_private};
use crate::known::made_up_number;
use crate::older;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

/// Where downloads go, unless the user chose another place.
const SYNC_FOLDER: &str = "~/Music/OffSync";

/// The form of the settings file. Files without a number are from before the sync rules.
pub const VERSION: u32 = 2;

/// The id of a rule without a playlist begins with this. Its music is a folder of the user.
const FOLDER: &str = "folder:";

/// The id of a rule for a podcast begins with this.
pub const FEED: &str = "feed:";
/// On a device all podcasts are in this one folder.
pub const PODCASTS: &str = "Podcasts";

/// Keep one playlist the same on this computer and, when one was chosen, on a device. Or keep a
/// folder of the user the same on a device, or the newest episodes of a podcast.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Rule {
    pub name: String,
    /// The playlist.
    pub id: String,
    /// `Device::key` of a paired device; empty for a rule that only downloads.
    pub device: String,
    /// Folder on the device. OffSync names it after the playlist, once there is a device.
    pub folder: String,
    /// Folder below the sync folder. `source_dir`, a full path of older settings, wins when set.
    pub rip_dir: String,
    pub source_dir: String,
    pub enabled: bool,
    /// The address of a podcast. It can hold a key, so it is in no message and no other list.
    pub feed: String,
    /// So many episodes of a podcast, the newest.
    pub keep: u32,
}

impl Rule {
    /// The music is a folder of the user, `source_dir`. OffSync never changes anything there.
    pub fn is_folder(&self) -> bool {
        self.id.starts_with(FOLDER)
    }
    pub fn is_podcast(&self) -> bool {
        self.id.starts_with(FEED)
    }
    /// A playlist, for which OffSync needs the sign-in at YouTube.
    pub fn is_playlist(&self) -> bool {
        !self.is_folder() && !self.is_podcast()
    }
}

impl Default for Rule {
    fn default() -> Self {
        Rule {
            name: String::new(),
            id: String::new(),
            device: String::new(),
            folder: String::new(),
            rip_dir: String::new(),
            source_dir: String::new(),
            enabled: true,
            feed: String::new(),
            keep: 0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Device {
    /// `mass` (a USB disk) or `mtp` (a watch).
    pub kind: String,
    /// As the device says it. The user's own name for it is `alias`.
    pub name: String,
    pub alias: String,
    pub uuid: String,
    pub serial: String,
    pub enabled: bool,
    pub bitrate: u32,
    /// For a player that plays nothing else: every file goes there as MP3.
    pub mp3: bool,
    /// After a change of the bitrate: leave what is on the device as it is.
    pub only_new: bool,
    /// Sync when it is connected.
    pub auto_sync: bool,
    pub auto_eject: bool,
}

impl Default for Device {
    fn default() -> Self {
        Device {
            kind: String::new(),
            name: String::new(),
            alias: String::new(),
            uuid: String::new(),
            serial: String::new(),
            enabled: true,
            bitrate: ORIGINAL,
            mp3: false,
            only_new: false,
            auto_sync: false,
            auto_eject: false,
        }
    }
}

impl Device {
    /// The kinds of file that go to this device as they are.
    pub fn plays(&self) -> &'static [&'static str] {
        if self.mp3 {
            &["mp3"]
        } else if self.kind == "mtp" {
            &crate::mtp::PLAYS
        } else {
            &crate::usb::PLAYS
        }
    }

    /// The name for the user.
    pub fn shown(&self) -> &str {
        if self.alias.is_empty() {
            &self.name
        } else {
            &self.alias
        }
    }

    /// How a rule names its device: by its own number, or by name when it has none.
    pub fn key(&self) -> String {
        let number = if self.kind == "mtp" { &self.serial } else { &self.uuid };
        format!("{}:{}", self.kind, if number.is_empty() { &self.name } else { number })
    }
}

/// A playlist at a music service.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct End {
    /// `apple` or `youtube`.
    pub service: String,
    /// Empty for a target that OffSync still has to make.
    pub id: String,
    pub name: String,
}

/// Keep a playlist of one music service the same on another.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Link {
    /// OffSync gives it. What is known of the songs is kept under it.
    pub id: String,
    pub source: End,
    pub target: End,
    pub enabled: bool,
    /// Take songs that left the source out of the target, when OffSync put them there.
    pub remove: bool,
}

impl Default for Link {
    fn default() -> Self {
        Link {
            id: String::new(),
            source: End::default(),
            target: End::default(),
            enabled: true,
            remove: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    /// Goes up with every save, so that an older copy cannot undo a newer choice.
    pub revision: u64,
    pub rip_base: String,
    /// Nothing happens by itself: no downloads and no sync.
    pub paused: bool,
    pub prune_rip: bool,
    /// Downloads at the same time; see `at_once`.
    pub downloads: usize,
    /// Minutes between two looks for something new; see `every`.
    pub look_every: u32,
    pub language: String,
    /// `light`, `dark`, or else what the system has.
    pub theme: String,
    /// Look for changes in the playlists and download what is new.
    pub live: bool,
    /// Look every day whether there is a new version.
    pub check_updates: bool,
    /// The user was told that closing the window does not stop OffSync.
    pub told_background: bool,
    pub devices: Vec<Device>,
    pub playlists: Vec<Rule>,
    /// Between music services.
    pub links: Vec<Link>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            version: VERSION,
            revision: 0,
            rip_base: SYNC_FOLDER.into(),
            paused: false,
            prune_rip: false,
            downloads: 5,
            look_every: 5,
            language: "nl".into(),
            theme: "auto".into(),
            live: true,
            check_updates: true,
            told_background: false,
            devices: vec![],
            playlists: vec![],
            links: vec![],
        }
    }
}

/// Episodes are large, and a podcast can have thousands.
const MOST_EPISODES: u32 = 50;

impl Config {
    /// Too many at once and YouTube says no to all of them.
    pub fn at_once(&self) -> usize {
        self.downloads.clamp(1, 10)
    }

    /// How often OffSync looks for something new. More often is no use and a burden for the services.
    pub fn every(&self) -> Duration {
        Duration::from_secs(60 * u64::from(self.look_every.clamp(5, 24 * 60)))
    }
}

/// From this bitrate on, the file goes to the player as it was downloaded.
pub const ORIGINAL: u32 = 320;

/// The first of `name`, `name (2)`, … that is free.
fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let base = sanitize(name);
    let mut found = base.clone();
    let mut n = 2;
    while taken(&found) {
        found = format!("{base} ({n})");
        n += 1;
    }
    found
}

impl Config {
    pub fn tidy(mut self) -> Self {
        self.version = VERSION;
        if self.language != "en" {
            self.language = "nl".into();
        }
        for d in &mut self.devices {
            d.bitrate = d.bitrate.clamp(64, ORIGINAL);
            let words: Vec<&str> = d.alias.split_whitespace().collect();
            d.alias = words.join(" ").chars().take(60).collect();
        }
        for r in self.playlists.iter_mut().filter(|r| r.is_podcast()) {
            r.keep = r.keep.clamp(1, MOST_EPISODES);
        }
        self
    }

    /// Why a sync has nothing to do, whatever is connected.
    pub fn no_target(&self) -> Option<&'static str> {
        let mut on = self.devices.iter().filter(|d| d.enabled);
        if self.devices.is_empty() {
            Some("sync.no_device")
        } else if on.clone().next().is_none() {
            Some("sync.all_off")
        } else if !on.any(|d| self.playlists.iter().any(|r| r.enabled && r.device == d.key())) {
            Some("sync.no_rule")
        } else {
            None
        }
    }

    /// Give each new rule between services its number.
    pub fn number_links(&mut self) {
        for link in self.links.iter_mut().filter(|l| l.id.is_empty()) {
            link.id = made_up_number();
        }
    }

    /// Give each new rule its folders. `used(device, folder, playlist)`: music of another playlist
    /// was put in that folder before, also when its rule is gone. `own(device, playlist)`: the folder
    /// where this playlist was before, so that a device that is chosen again gets no second copy.
    pub fn name_folders(
        &mut self,
        used: impl Fn(&str, &str, &str) -> bool,
        own: impl Fn(&str, &str) -> Option<String>,
    ) {
        for i in 0..self.playlists.len() {
            let rule = self.playlists[i].clone();
            let others = || self.playlists.iter().enumerate().filter(|(n, _)| *n != i).map(|x| x.1);
            let mut named = rule.clone();
            if rule.is_podcast() && !rule.device.is_empty() {
                let taken = |name: &str| {
                    others().any(|o| {
                        !o.is_podcast()
                            && o.device == rule.device
                            && same_name_key(&o.folder) == same_name_key(name)
                    })
                };
                let before = own(&rule.device, FEED).filter(|name| !taken(name));
                named.folder = before.unwrap_or_else(|| {
                    free_name(PODCASTS, |name| used(&rule.device, name, FEED) || taken(name))
                });
            } else if rule.folder.trim().is_empty() && !rule.device.is_empty() {
                let taken = |name: &str| {
                    same_name_key(name) == same_name_key(PODCASTS)
                        || others().any(|o| {
                            o.device == rule.device
                                && same_name_key(&o.folder) == same_name_key(name)
                        })
                };
                let before = own(&rule.device, &rule.id).filter(|name| !taken(name));
                named.folder = before.unwrap_or_else(|| {
                    free_name(&rule.name, |name| used(&rule.device, name, &rule.id) || taken(name))
                });
            }
            let has_downloads = |r: &Rule| !r.rip_dir.trim().is_empty() || !r.source_dir.is_empty();
            if !has_downloads(&rule) {
                // The same playlist on another device has the same downloads.
                match others().find(|o| o.id == rule.id && has_downloads(o)) {
                    Some(o) => {
                        (named.rip_dir, named.source_dir) =
                            (o.rip_dir.clone(), o.source_dir.clone())
                    }
                    None => {
                        // On this computer each podcast has its own folder, all in one.
                        let whole = |name: &str| match rule.is_podcast() {
                            true => format!("{PODCASTS}/{name}"),
                            false => name.to_string(),
                        };
                        let name = free_name(&rule.name, |name| {
                            let key = same_name_key(&whole(name));
                            key == same_name_key(PODCASTS)
                                || others().any(|o| same_name_key(&o.rip_dir) == key)
                        });
                        named.rip_dir = whole(&name);
                    }
                }
            }
            self.playlists[i] = named;
        }
    }

    /// Bring the downloads of podcasts together in one folder: earlier versions put them between those of
    /// the playlists. A folder moves as it is, so nothing is downloaded again. One that cannot move stays
    /// in use where it is. Returns whether a rule changed.
    pub fn gather_podcasts(&mut self, home: &Path) -> bool {
        let base = expand_home(&self.rip_base, home);
        // For example on a disk that is not connected.
        if !base.is_dir() {
            return false;
        }
        let all = base.join(PODCASTS);
        // The parts of the real path, as a disk compares them.
        let as_one = |p: &Path| -> Vec<String> {
            let real = p.canonicalize().unwrap_or_else(|_| match (p.parent(), p.file_name()) {
                (Some(up), Some(name)) => {
                    up.canonicalize().unwrap_or_else(|_| up.into()).join(name)
                }
                _ => p.into(),
            });
            real.components().map(|c| same_name_key(&c.as_os_str().to_string_lossy())).collect()
        };
        let loose = |r: &Rule| {
            let one = relative_folder(&r.rip_dir).is_some_and(|d| d.components().count() == 1);
            r.is_podcast() && r.source_dir.is_empty() && one
        };
        let mut names: Vec<String> =
            self.playlists.iter().filter(|r| loose(r)).map(|r| r.rip_dir.clone()).collect();
        names.sort();
        names.dedup();
        let mut changed = false;
        for name in names {
            let Some(from) = self.playlists.iter().find(|r| loose(r) && r.rip_dir == name) else {
                continue;
            };
            let id = from.id.clone();
            let Some(from) = self.rule_dir(from, home) else { continue };
            let Some(last) = from.file_name() else { continue };
            let to = all.join(last);
            // Another rule works in this folder or below it, or has the new place already. The folder has
            // to stay then: by a link and in other capitals it can be the same one too.
            let is_in = |r: &Rule, place: &Path| {
                let Some(dir) = self.rule_dir(r, home) else { return false };
                let (dir, place) = (as_one(&dir), as_one(place));
                dir.len() >= place.len() && dir[..place.len()] == place[..]
            };
            let mut others = self.playlists.iter().filter(|r| !(loose(r) && r.rip_dir == name));
            if others.any(|r| is_in(r, &from) || r.id != id && is_in(r, &to))
                || from.exists() && to.exists()
            {
                continue;
            }
            let moved = !from.exists()
                || fs::create_dir_all(&all).is_ok() && fs::rename(&from, &to).is_ok();
            if moved {
                let now = format!("{PODCASTS}/{}", last.to_string_lossy());
                let same = |r: &&mut Rule| loose(r) && r.rip_dir == name;
                self.playlists.iter_mut().filter(same).for_each(|r| r.rip_dir = now.clone());
                changed = true;
            }
        }
        changed
    }

    /// Is `dir`, the folder of this rule, one that OffSync manages alone? Then everything in it is
    /// of OffSync. A folder that the user chose, or that another rule uses, can have other music.
    pub fn owns_folder(&self, rule: &Rule, dir: &Path, home: &Path) -> bool {
        let real = |p: &Path| p.canonicalize().ok();
        let base = expand_home(SYNC_FOLDER, home);
        let (Some(at), Some(inside), Ok(below)) = (real(dir), real(&base), dir.strip_prefix(&base))
        else {
            return false;
        };
        // A folder rule takes along what is in the folders below it.
        let uses = |r: &Rule, d: &Path| d == at || r.is_folder() && at.starts_with(d);
        let others = self.playlists.iter().filter(|r| r.id != rule.id);
        rule.source_dir.is_empty()
            && expand_home(&self.rip_base, home) == base
            // Not by way of a link to another folder.
            && at != inside
            && at == inside.join(below)
            && !others
                .filter_map(|r| Some((r, real(&self.rule_dir(r, home)?)?)))
                .any(|(r, d)| uses(r, &d))
    }

    /// Where the downloads of a playlist live, or nothing for a folder outside the sync folder.
    pub fn rule_dir(&self, rule: &Rule, home: &Path) -> Option<PathBuf> {
        if !rule.source_dir.is_empty() {
            let dir = expand_home(&rule.source_dir, home);
            return dir.is_absolute().then_some(dir);
        }
        let base = expand_home(&self.rip_base, home);
        if !base.is_absolute() {
            return None;
        }
        // A folder that exists under the exact name it was given stays in use.
        let exact = Path::new(&rule.rip_dir);
        let plain = exact.components().all(|c| matches!(c, std::path::Component::Normal(_)));
        if plain && !rule.rip_dir.is_empty() && base.join(exact).is_dir() {
            return Some(base.join(exact));
        }
        relative_folder(&rule.rip_dir).map(|rel| base.join(rel))
    }
}

pub fn expand_home(p: &str, home: &Path) -> PathBuf {
    match p {
        "~" => home.to_path_buf(),
        _ => match p.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => PathBuf::from(p),
        },
    }
}

pub struct Store {
    pub path: PathBuf,
    /// Settings of the script that came before the app; read once, never written.
    pub older: PathBuf,
}

impl Store {
    pub fn load(&self) -> Config {
        for path in [&self.path, &self.older] {
            let Ok(text) = fs::read_to_string(path) else {
                continue;
            };
            match read(&text) {
                Some(cfg) => return cfg.tidy(),
                None if path == &self.path => {
                    // Keep what cannot be read: the next save would overwrite it.
                    let _ = fs::copy(path, path.with_extension("unreadable.json"));
                    return Config::default();
                }
                None => {}
            }
        }
        Config::default()
    }

    /// Are the app's own settings still those of a version without rules? The file of the script does
    /// not count: it stays after a clean install.
    pub fn is_older(&self) -> bool {
        let text = fs::read_to_string(&self.path).ok();
        text.and_then(|t| serde_json::from_str(&t).ok()).is_some_and(|v| older::is_older(&v))
    }

    fn lock() -> MutexGuard<'static, ()> {
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
        ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Change the settings as they are now, whoever saved them last.
    pub fn change(&self, work: impl FnOnce(&mut Config)) -> io::Result<Config> {
        let _guard = Self::lock();
        let mut cfg = self.load();
        work(&mut cfg);
        cfg.revision += 1;
        self.save(&cfg)?;
        Ok(cfg)
    }

    /// Take over a whole set of settings; `None` when they were made from an older copy.
    pub fn replace(
        &self,
        cfg: Config,
        work: impl FnOnce(&mut Config),
    ) -> io::Result<Option<Config>> {
        let _guard = Self::lock();
        if cfg.revision != self.load().revision {
            return Ok(None);
        }
        let mut cfg = cfg.tidy();
        work(&mut cfg);
        cfg.revision += 1;
        self.save(&cfg)?;
        Ok(Some(cfg))
    }

    pub fn save(&self, cfg: &Config) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        self.keep_older()?;
        let text = serde_json::to_string_pretty(cfg).map_err(io::Error::other)?;
        write_private(&self.path, text.as_bytes())
    }

    /// Before settings in an older form are overwritten for the first time, a copy stays next to
    /// them. Without that copy nothing is saved.
    fn keep_older(&self) -> io::Result<()> {
        let copy = self.path.with_extension("before-rules.json");
        let Ok(text) = fs::read_to_string(&self.path) else {
            return Ok(());
        };
        let older = serde_json::from_str(&text).is_ok_and(|v| older::is_older(&v));
        if older && !copy.exists() {
            write_private(&copy, text.as_bytes())?;
        }
        Ok(())
    }
}

fn read(text: &str) -> Option<Config> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    if older::is_older(&value) {
        return serde_json::from_value::<older::Config>(value).ok().map(older::Config::renew);
    }
    serde_json::from_value(value).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(dir: &Path) -> Store {
        Store { path: dir.join("app/config.json"), older: dir.join("old.json") }
    }

    #[test]
    fn older_settings_are_taken_over_and_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(dir.path());
        let old = r#"{"volume_name":"PLAYER","volume_uuid":"U-1","auth_file":"x",
            "playlists":[{"name":"Calm","id":"PLx","rip_dir":"Calm","dest_dir":"01-Calm","bitrate":320}]}"#;
        fs::write(&s.older, old).unwrap();
        let cfg = s.load();
        // Lists on a player are not of this script, so they are not taken over.
        assert!(!s.is_older());
        assert_eq!(cfg.devices[0].key(), "mass:U-1");
        assert_eq!(cfg.playlists[0].device, "mass:U-1");
        assert_eq!(cfg.playlists[0].folder, "01-Calm");
        s.save(&cfg).unwrap();
        assert_eq!(s.load(), cfg);
        assert_eq!(fs::read_to_string(&s.older).unwrap(), old);
    }

    #[test]
    fn a_copy_of_settings_without_rules_is_kept_once() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(dir.path());
        let old = r#"{"paused":true,"playlists":[{"name":"Calm","id":"PLx"}]}"#;
        fs::create_dir_all(s.path.parent().unwrap()).unwrap();
        fs::write(&s.path, old).unwrap();
        let cfg = s.load();
        assert!(cfg.paused && s.is_older());
        s.save(&cfg).unwrap();
        assert!(!s.is_older());
        s.save(&Config::default()).unwrap();
        let copy = s.path.with_extension("before-rules.json");
        assert_eq!(fs::read_to_string(copy).unwrap(), old);
        assert!(s.load().playlists.is_empty());
    }

    #[test]
    fn an_older_copy_does_not_undo_a_newer_choice() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(dir.path());
        let window = s.load();
        s.change(|c| c.paused = true).unwrap();
        assert_eq!(s.replace(window, |_| {}).unwrap(), None);
        assert!(s.load().paused);
        let again = Config { language: "en".into(), ..s.load() };
        assert!(s.replace(again, |_| {}).unwrap().unwrap().paused);
        assert_eq!(s.load().language, "en");
    }

    #[test]
    fn a_new_rule_gets_folders_that_nothing_else_uses() {
        let rule = |id: &str, device: &str| Rule {
            name: "Mix/1".into(),
            id: id.into(),
            device: device.into(),
            ..Rule::default()
        };
        let mut cfg = Config {
            playlists: vec![rule("PL-a", "d1"), rule("PL-b", "d1"), rule("PL-a", "d2")],
            ..Config::default()
        };
        cfg.name_folders(|device, folder, _| device == "d2" && folder == "Mix-1", |_, _| None);
        let folders: Vec<_> =
            cfg.playlists.iter().map(|r| (r.folder.as_str(), r.rip_dir.as_str())).collect();
        assert_eq!(
            folders,
            [("Mix-1", "Mix-1"), ("Mix-1 (2)", "Mix-1 (2)"), ("Mix-1 (2)", "Mix-1")]
        );
        let before = cfg.clone();
        cfg.name_folders(|_, _, _| true, |_, _| Some("Other".into()));
        assert_eq!(cfg, before);
    }

    #[test]
    fn podcasts_are_together_on_this_computer_and_move_there_as_they_are() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let rule = |id: &str, rip: &str| Rule {
            name: "Show".into(),
            id: id.into(),
            rip_dir: rip.into(),
            ..Rule::default()
        };
        let mut cfg = Config {
            playlists: vec![rule("feed:1", ""), rule("feed:2", ""), rule("PL-a", "")],
            ..Config::default()
        };
        cfg.playlists[2].name = "Podcasts".into();
        cfg.name_folders(|_, _, _| false, |_, _| None);
        let dirs = |cfg: &Config| -> Vec<String> {
            cfg.playlists.iter().map(|r| r.rip_dir.clone()).collect()
        };
        assert_eq!(dirs(&cfg), ["Podcasts/Show", "Podcasts/Show (2)", "Podcasts (2)"]);

        // Of an earlier version: on two devices, one that never came in, one whose place is taken, and a
        // folder that a playlist has too.
        cfg.playlists = vec![
            rule("feed:1", "Show"),
            rule("feed:1", "Show"),
            rule("feed:2", "New"),
            rule("feed:3", "Taken"),
            rule("feed:4", "Calm"),
            rule("PL-a", "Calm"),
            rule("PL-b", "Run"),
        ];
        // Nothing changes as long as the disk with the downloads is not there.
        assert!(!cfg.clone().gather_podcasts(home));
        let base = home.join("Music/OffSync");
        for d in ["Show", "Taken", "Podcasts/Taken", "Calm", "Run"] {
            fs::create_dir_all(base.join(d)).unwrap();
        }
        fs::write(base.join("Show/a.mp3"), "a").unwrap();
        assert!(cfg.gather_podcasts(home));
        let now =
            ["Podcasts/Show", "Podcasts/Show", "Podcasts/New", "Taken", "Calm", "Calm", "Run"];
        assert_eq!(dirs(&cfg), now);
        assert!(base.join("Podcasts/Show/a.mp3").is_file() && !base.join("Show").exists());
        assert_eq!(cfg.rule_dir(&cfg.playlists[0], home).unwrap(), base.join("Podcasts/Show"));
        // Once is enough.
        assert!(!cfg.gather_podcasts(home));
        // A folder of the user below it, another playlist below it or in other capitals: it stays.
        let mut own = rule("folder:1", "");
        own.source_dir = base.join("Talk/Extra").to_string_lossy().into();
        for other in [own, rule("PL-c", "Talk/Sub"), rule("PL-c", "talk")] {
            fs::create_dir_all(base.join("Talk/Extra")).unwrap();
            let mut cfg = cfg.clone();
            cfg.playlists = vec![rule("feed:5", "Talk"), other];
            assert!(!cfg.gather_podcasts(home), "{:?}", cfg.playlists[1]);
        }
        // Another podcast has the new place.
        let mut two = cfg.clone();
        two.playlists = vec![rule("feed:6", "Gone"), rule("feed:7", "Podcasts/Gone")];
        assert!(!two.gather_podcasts(home));
        // Stopped after the move and before the settings were kept.
        cfg.playlists[0].rip_dir = "Show".into();
        assert!(cfg.gather_podcasts(home) && dirs(&cfg) == now);
    }

    #[test]
    fn a_rule_gets_a_device_later_and_keeps_its_downloads() {
        let local = Rule { name: "Calm".into(), id: "PL-a".into(), ..Rule::default() };
        let mut cfg = Config { playlists: vec![local], ..Config::default() };
        let own = |device: &str, _: &str| (device == "d1").then(|| "01/Calm".to_string());
        let mut choose = |device: &str| {
            cfg.playlists[0].device = device.into();
            cfg.playlists[0].folder = String::new();
            cfg.name_folders(|_, _, _| false, own);
            let rule = &cfg.playlists[0];
            (rule.folder.clone(), rule.rip_dir.clone())
        };
        assert_eq!(choose(""), (String::new(), "Calm".into()));
        assert_eq!(choose("d2"), ("Calm".into(), "Calm".into()));
        assert_eq!(choose(""), (String::new(), "Calm".into()));
        // Where the playlist was before on this device.
        assert_eq!(choose("d1"), ("01/Calm".into(), "Calm".into()));
        // Unless another rule has that folder now.
        cfg.playlists.push(Rule {
            name: "New".into(),
            id: "PL-b".into(),
            ..cfg.playlists[0].clone()
        });
        cfg.playlists[0].folder = String::new();
        cfg.name_folders(|_, _, _| false, own);
        assert_eq!(cfg.playlists[0].folder, "Calm");
    }

    #[test]
    fn rules_saved_by_the_version_before_stay_as_they_were() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(dir.path());
        fs::create_dir_all(s.path.parent().unwrap()).unwrap();
        let saved = r#"{"version":2,"revision":7,"rip_base":"~/Music/OffSync","live":true,
            "devices":[{"kind":"mass","name":"PLAYER","uuid":"U-1","bitrate":192,"auto_sync":true}],
            "playlists":[
              {"name":"Calm","id":"PL-a","device":"mass:U-1","folder":"01/Calm","rip_dir":"Calm","enabled":true,"limit":5},
              {"name":"Run","id":"PL-b","device":"","folder":"Run","rip_dir":"Run","enabled":true,"limit":0}],
            "links":[{"id":"l1","source":{"service":"apple","id":"A","name":"Calm"},
              "target":{"service":"youtube","id":"","name":"Calm"},"enabled":true,"approved":false,"remove":true}]}"#;
        fs::write(&s.path, saved).unwrap();
        let mut cfg = s.load();
        assert!(cfg.links[0].enabled && cfg.links[0].remove);
        assert_eq!((cfg.revision, cfg.devices.len(), cfg.playlists.len()), (7, 1, 2));
        assert_eq!(cfg.playlists[0].folder, "01/Calm");
        assert!(cfg.playlists[1].device.is_empty() && cfg.playlists[1].enabled);
        let before = cfg.clone();
        cfg.name_folders(|_, _, _| true, |_, _| None);
        assert_eq!(cfg, before);
    }

    #[test]
    fn unreadable_settings_are_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(dir.path());
        s.save(&Config::default()).unwrap();
        fs::write(&s.path, "{broken").unwrap();
        s.save(&s.load()).unwrap();
        let aside = s.path.with_extension("unreadable.json");
        assert_eq!(fs::read_to_string(aside).unwrap(), "{broken");
    }

    #[test]
    fn a_download_folder_stays_below_the_sync_folder() {
        let cfg = Config::default();
        let home = Path::new("/home/x");
        let rule = |rip: &str, src: &str| Rule {
            rip_dir: rip.into(),
            source_dir: src.into(),
            ..Rule::default()
        };
        assert_eq!(cfg.rule_dir(&rule("A", ""), home).unwrap(), home.join("Music/OffSync/A"));
        assert_eq!(cfg.rule_dir(&rule("../..", ""), home), None);
        assert_eq!(cfg.rule_dir(&rule("", ""), home), None);
        assert_eq!(cfg.rule_dir(&rule("A", "~/Own"), home).unwrap(), home.join("Own"));
    }
}
