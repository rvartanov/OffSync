//! What the user does with a rule besides syncing it: see how much room it takes, and remove it.

use crate::config::{expand_home, Config, Device, Rule, Store, ORIGINAL, PODCASTS};
use crate::device::{eject, Volume};
use crate::files::{file_name, remove_empty, same_name_key};
use crate::i18n::Msg;
use crate::known::{Known, Room};
use crate::library::Index;
use crate::rip::parts_beside;
use crate::state::{Running, State, Task};
use crate::sync::{connected, device_folder, known_as, sync_part, At, Target};
use crate::tools::Env;
use crate::transcode::{prepare, Rates};
use crate::{local, mtp, usb};
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Bytes of an average song of four minutes, or of an episode, for what were not downloaded yet.
fn guess(rule: &Rule, bitrate: u32) -> u64 {
    if rule.is_podcast() {
        // Three quarters of an hour of speech.
        return u64::from(bitrate.min(128)) * 1000 / 8 * 2700;
    }
    // A download itself has 256 kbps at most.
    u64::from(bitrate.min(256)) * 1000 / 8 * 240
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Space {
    /// Empty for this computer: what the downloads take, each playlist once.
    pub device: String,
    /// What the rules of this device need together.
    pub needs: u64,
    /// What OffSync put there for these rules already.
    pub filled: u64,
    /// For each rule of this device: playlist and size.
    pub rules: Vec<(String, u64)>,
    /// For each rule of which it is known: playlist, songs that are there, and songs in all.
    pub songs: Vec<(String, usize, usize)>,
}

pub struct Rules<'a> {
    pub env: &'a Env,
    pub state: &'a State,
    pub store: &'a Store,
    pub rates: &'a Rates,
    pub known: &'a Known,
}

impl Rules<'_> {
    /// The downloads that are there, and how many are still to come.
    fn songs(
        &self,
        cfg: &Config,
        rule: &Rule,
        counts: &HashMap<String, u32>,
    ) -> (Vec<PathBuf>, u64) {
        if rule.is_folder() {
            let dir = cfg.rule_dir(rule, &self.env.home);
            return (dir.and_then(|d| local::songs(&d)).unwrap_or_default(), 0);
        }
        let dir = cfg.rule_dir(rule, &self.env.home);
        let index = dir.as_deref().map(Index::load).unwrap_or_default();
        let listed = index.playlists.get(&rule.id).map(Vec::len);
        let all = listed.or_else(|| counts.get(&rule.id).map(|c| *c as usize));
        let all = all.unwrap_or(if rule.is_podcast() { rule.keep as usize } else { 0 });
        let mut files =
            dir.as_deref().and_then(|d| index.last_seen(&rule.id, d)).unwrap_or_default();
        // Fewer than before was chosen in the dialog.
        let all = if rule.is_podcast() { all.min(rule.keep as usize) } else { all };
        files.truncate(all);
        let missing = (all - files.len()) as u64;
        (files, missing)
    }

    /// Room for episodes that are not in the list yet, because more are kept from now on.
    /// A podcast that has no more than this keeps the size it has.
    fn more(&self, rule: &Rule, all: usize) -> u64 {
        let saved = self.store.load().playlists;
        if saved.iter().any(|r| r.id == rule.id && r.keep == rule.keep) {
            return 0;
        }
        if rule.is_podcast() {
            (rule.keep as usize).saturating_sub(all) as u64
        } else {
            0
        }
    }

    /// How many downloads are there, and how many songs there are in all.
    fn count(&self, cfg: &Config, rule: &Rule, counts: &HashMap<String, u32>) -> (usize, usize) {
        let (files, missing) = self.songs(cfg, rule, counts);
        (files.len(), files.len() + missing as usize)
    }

    fn size(
        &self,
        cfg: &Config,
        device: &Device,
        rule: &Rule,
        counts: &HashMap<String, u32>,
    ) -> u64 {
        let plays: &[&str] = if device.kind == "mtp" { &mtp::PLAYS } else { &usb::PLAYS };
        let (files, missing) = self.songs(cfg, rule, counts);
        if rule.is_folder() {
            return local::estimate(&files, device.bitrate, plays);
        }
        let missing = missing + self.more(rule, files.len() + missing as usize);
        let ready = prepare(self.env, self.rates, &files, device.bitrate, plays);
        ready.iter().map(|w| w.estimate).sum::<u64>() + missing * guess(rule, device.bitrate)
    }

    /// How much room the downloads of all rules take on this computer.
    fn space_here(&self, cfg: &Config, counts: &HashMap<String, u32>) -> Space {
        let mut rules: Vec<(String, u64)> = vec![];
        let mut songs: Vec<(String, usize, usize)> = vec![];
        for rule in cfg.playlists.iter().filter(|r| r.enabled && !r.is_folder()) {
            let (files, missing) = self.songs(cfg, rule, counts);
            let there: u64 = files.iter().filter_map(|f| Some(fs::metadata(f).ok()?.len())).sum();
            let all = files.len() + missing as usize;
            let size = there + (missing + self.more(rule, all)) * guess(rule, ORIGINAL);
            if all > 0 && songs.iter().all(|s| s.0 != rule.id) {
                songs.push((rule.id.clone(), files.len(), all));
            }
            // Rules for the same playlist share its downloads.
            match rules.iter_mut().find(|r| r.0 == rule.id) {
                Some(seen) => seen.1 = seen.1.max(size),
                None => rules.push((rule.id.clone(), size)),
            }
        }
        Space {
            device: String::new(),
            needs: rules.iter().map(|r| r.1).sum(),
            filled: 0,
            rules,
            songs,
        }
    }

    /// How much room the rules of these settings take, on this computer and on each device. `counts`:
    /// songs in a playlist that was not downloaded yet.
    pub fn space(&self, cfg: &Config, counts: &HashMap<String, u32>) -> Vec<Space> {
        let on_devices = cfg.devices.iter().map(|device| {
            let key = device.key();
            let of = cfg.playlists.iter().filter(|r| r.enabled && r.device == key);
            let there = |r: &Rule| {
                let folder = device_folder(device, r)?;
                let known = self.known.filled(&key, &known_as(r, &folder.to_string_lossy()));
                // A podcast that an earlier version gave its own folder.
                let older = || self.known.filled(&key, &self.known.folder_of(&key, &r.id)?);
                known.or_else(|| older().filter(|_| r.is_podcast()))
            };
            let filled = of.clone().filter_map(there).map(|f| f.bytes).sum();
            let songs = of.clone().filter_map(|r| {
                let all = self.count(cfg, r, counts).1;
                let has = there(r).unwrap_or_default();
                let known = all > 0 && (has.songs > 0 || has.bytes == 0);
                known.then(|| (r.id.clone(), all.min(has.songs as usize), all))
            });
            let songs = songs.collect();
            let rules: Vec<_> =
                of.map(|r| (r.id.clone(), self.size(cfg, device, r, counts))).collect();
            Space { device: key, needs: rules.iter().map(|r| r.1).sum(), filled, rules, songs }
        });
        std::iter::once(self.space_here(cfg, counts)).chain(on_devices).collect()
    }

    /// Keep what is known of a connected disk true, also when the user changes something on it.
    pub fn saw(&self, cfg: &Config, device: &Device, volume: &Volume) {
        let key = device.key();
        self.known.saw(&key, Room { free: volume.free, total: volume.total });
        // A sync says itself what it put there.
        if self.state.running(Task::Sync) {
            return;
        }
        let owner = self.known.owner();
        for rule in cfg.playlists.iter().filter(|r| r.device == key) {
            let Some(folder) = device_folder(device, rule) else { continue };
            let shown = known_as(rule, &folder.to_string_lossy());
            let filled = if rule.is_podcast() {
                let names = self.known.filled(&key, &shown).unwrap_or_default().names;
                let there = usb::there(&owner, &volume.path, &folder).unwrap_or_default();
                let mine = there.iter().filter(|f| names.contains(&f.0));
                mine.fold((0, 0), |(bytes, songs), f| (bytes + f.1, songs + 1))
            } else {
                usb::filled(&owner, &volume.path, &folder).unwrap_or_default()
            };
            // Taken off meanwhile: then nothing says that the music is gone.
            if !volume.path.is_dir() {
                return;
            }
            self.known.resize(&key, &shown, filled);
        }
    }

    /// Eject a player. While a sync is busy this happens only with `stop`, which ends that sync first. A watch
    /// is not ejected: nothing more goes there, so that it can be unplugged.
    pub fn eject(&self, device: &str, stop: bool) -> Result<(), Msg> {
        // Without `stop` a sync that is busy is no attempt to eject, only a question for the user.
        let sync = if stop { None } else { Some(self.end_sync(None, Duration::ZERO)?) };
        let cfg = self.store.load();
        let watch = cfg.devices.iter().any(|d| d.key() == device && d.kind == "mtp");
        // The song of this moment still goes to a watch, because half a song is of no use there. What was
        // to go to another device goes on later.
        let how = if watch { State::interrupt } else { State::cancel };
        let owed = self.state.owed(device);
        self.state.ejecting(device, || {
            let _sync = match sync {
                Some(sync) => sync,
                None => self.end_sync(Some(how), Duration::from_secs(180))?,
            };
            if watch {
                self.state.let_go(device);
                if owed {
                    self.state.owe(device);
                }
                return Ok(());
            }
            let found = connected(self.env, Some(self.state), &cfg, &|d| d.key() == device);
            let target = found.first().ok_or_else(|| Msg::new("dev.not_there"))?;
            self.eject_target(target, &eject)?;
            if owed {
                self.state.owe(device);
            }
            Ok(())
        })
    }

    /// Nothing is written to a device as long as the caller keeps the answer. `stop`: how to end a
    /// sync that is busy, if it may be ended.
    fn end_sync(
        &self,
        stop: Option<fn(&State, Task)>,
        patience: Duration,
    ) -> Result<Running<'_>, Msg> {
        let begin = Instant::now();
        loop {
            if let Some(running) = self.state.start(Task::Sync) {
                return Ok(running);
            }
            let Some(stop) = stop else { return Err(Msg::new("dev.sync_busy")) };
            if begin.elapsed() > patience {
                return Err(Msg::new("dev.not_stopped"));
            }
            stop(self.state, Task::Sync);
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn eject_target(&self, target: &Target, eject: &dyn Fn(&Path) -> bool) -> Result<(), Msg> {
        let name = target.device.shown();
        let At::Disk(volume) = &target.at else { return Err(Msg::new("dev.not_there")) };
        if !eject(&target.disk(volume)?) {
            return Err(Msg::new("sync.not_ejected").with("name", name));
        }
        self.state.note(Msg::new("sync.ejected").with("name", name));
        Ok(())
    }

    /// Remove a rule. Files go only when the user asked for that, and only those of OffSync. When
    /// that fails, the rule stays.
    pub fn remove(
        &self,
        playlist: &str,
        device: &str,
        on_device: bool,
        downloads: bool,
    ) -> Result<Config, Msg> {
        let busy = || Msg::new("rule.busy");
        const PATIENCE: Duration = Duration::from_secs(120);
        let mut cfg = self.store.load();
        let at = cfg.playlists.iter().position(|r| r.id == playlist && r.device == device);
        let Some(at) = at else {
            return Ok(cfg);
        };
        let rule = cfg.playlists.remove(at);
        // The music of such a rule is of the user.
        let downloads = downloads && !rule.is_folder();
        // Another device can still need the downloads. Say so before anything is removed.
        if downloads && cfg.playlists.iter().any(|r| r.id == rule.id) {
            return Err(Msg::new("rule.shared"));
        }
        // What OffSync does for other rules goes on. Only its work for this one ends first.
        let on_device = on_device && !rule.device.is_empty();
        let (_all, _part);
        if on_device {
            // Nothing else may use the device meanwhile. The sync goes on by itself afterwards.
            _all = self.end_sync(Some(State::interrupt), PATIENCE).map_err(|_| busy())?;
        } else {
            _part = self.state.hold(Task::Sync, &[sync_part(&rule)], PATIENCE).ok_or_else(busy)?;
        }
        let _download = if cfg.playlists.iter().any(|r| r.id == rule.id) {
            None
        } else {
            let parts = parts_beside(&cfg, &rule, &self.env.home, downloads);
            let hold = |task| self.state.hold(task, &parts, PATIENCE).ok_or_else(busy);
            Some((hold(Task::Download)?, hold(Task::Podcast)?))
        };
        // The user can have changed something during the waiting, and again while a watch is cleared.
        let others = || {
            let mut now = self.store.load();
            let at = now.playlists.iter().position(|r| *r == rule).ok_or_else(busy)?;
            now.playlists.remove(at);
            let shared = downloads && now.playlists.iter().any(|r| r.id == rule.id);
            if shared {
                Err(Msg::new("rule.shared"))
            } else {
                Ok(now)
            }
        };
        let now = others()?;
        if on_device {
            self.clear_device(&now, &rule)?;
        }
        if downloads {
            self.clear_downloads(&others()?, &rule)?;
        }
        let gone = |r: &Rule| r.id == playlist && r.device == device && r.folder == rule.folder;
        let cfg = self
            .store
            .change(|c| c.playlists.retain(|r| !gone(r)))
            .map_err(|_| Msg::new("save.failed"))?;
        self.state.set_broken(playlist, device, None);
        if cfg.playlists.iter().all(|r| r.id != playlist) {
            self.state.set_broken(playlist, "", None);
            self.state.keep_missed(playlist, &|_| false);
        }
        self.state.note(Msg::new("rule.removed").with("name", &rule.name));
        Ok(cfg)
    }

    /// Forget that a folder was filled before, so that the next sync makes it again.
    pub fn start_again(&self, playlist: &str, device: &str) {
        let cfg = self.store.load();
        let paired = cfg.devices.iter().find(|d| d.key() == device);
        let rule = cfg.playlists.iter().find(|r| r.id == playlist && r.device == device);
        let folder = paired.zip(rule).and_then(|(d, r)| device_folder(d, r));
        if let Some(folder) = folder {
            self.known.forget(device, &folder.to_string_lossy());
        }
        self.state.set_broken(playlist, device, None);
    }

    fn clear_device(&self, cfg: &Config, rule: &Rule) -> Result<(), Msg> {
        let absent = || Msg::new("rule.connect_first");
        let wants = |d: &Device| d.key() == rule.device;
        let target = connected(self.env, Some(self.state), cfg, &wants).pop().ok_or_else(absent)?;
        let folder = device_folder(&target.device, rule)
            .ok_or_else(|| Msg::new("sync.bad_folder").with("name", &rule.name))?;
        let shown = folder.to_string_lossy();
        if rule.is_podcast() {
            return self.clear_podcast(&target, rule, &folder);
        }
        // Older settings could give two playlists the same folder.
        let shared = cfg.playlists.iter().filter(|r| r.device == rule.device).any(|r| {
            device_folder(&target.device, r)
                .is_some_and(|f| same_name_key(&f.to_string_lossy()) == same_name_key(&shown))
        });
        if shared {
            return Err(Msg::new("rule.shared"));
        }
        let removed = match &target.at {
            At::Disk(volume) => {
                usb::clear(&self.known.owner(), &target.disk(volume)?, &folder, None)
                    .ok_or_else(|| Msg::new("rule.not_cleared"))?
            }
            At::Watch(watch) => mtp::clear(self.env, watch, &shown, None)?,
        };
        self.known.forget(&rule.device, &shown);
        self.say_cleared(target.device.shown(), removed);
        Ok(())
    }

    /// The episodes of one podcast. Those of the others stay in the folder that they share.
    fn clear_podcast(&self, target: &Target, rule: &Rule, folder: &Path) -> Result<(), Msg> {
        let key = &rule.device;
        let shown = folder.to_string_lossy();
        let clear = |folder: &Path, only: Option<&[String]>| match &target.at {
            At::Disk(volume) => {
                usb::clear(&self.known.owner(), &target.disk(volume)?, folder, only)
                    .ok_or_else(|| Msg::new("rule.not_cleared"))
            }
            At::Watch(watch) => mtp::clear(self.env, watch, &folder.to_string_lossy(), only),
        };
        let mut removed = 0;
        let shows = self.known.shows(key, &shown);
        let (mine, others): (Vec<_>, Vec<_>) = shows.iter().partition(|f| f.playlist == rule.id);
        if let Some(mine) = mine.first() {
            removed += clear(folder, Some(&mine.names))?;
            self.known.forget(key, &known_as(rule, &shown));
            // Not when there is still something of OffSync that nobody asked to remove.
            let there = target.there(self.env, &self.known.owner(), folder);
            let last = others.iter().all(|f| f.names.is_empty());
            if last && there.as_ref().is_none_or(|t| t.is_empty()) {
                if there.is_some() {
                    clear(folder, None)?;
                }
                self.known.forget(key, &shown);
            }
        }
        // The folder of its own that an earlier version gave it.
        if let Some(older) = self.known.folder_of(key, &rule.id) {
            removed += clear(Path::new(&older), None)?;
            self.known.forget(key, &older);
        }
        self.say_cleared(target.device.shown(), removed);
        Ok(())
    }

    fn clear_downloads(&self, cfg: &Config, rule: &Rule) -> Result<(), Msg> {
        let dir = cfg
            .rule_dir(rule, &self.env.home)
            .ok_or_else(|| Msg::new("rip.bad_folder").with("name", &rule.name))?;
        let removed = clear_folder(&dir, &rule.id).ok_or_else(|| Msg::new("rule.not_cleared"))?;
        // An empty folder in the sync folder has no use. One that the user chose stays.
        if rule.source_dir.is_empty() {
            remove_empty(&dir);
            let all = expand_home(&cfg.rip_base, &self.env.home).join(PODCASTS);
            if rule.is_podcast() && dir.parent() == Some(&all) {
                remove_empty(&all);
            }
        }
        self.say_cleared(&file_name(&dir), removed);
        Ok(())
    }

    fn say_cleared(&self, place: &str, count: usize) {
        self.state.note(Msg::new("rule.cleared").with("target", place).with("count", count));
    }
}

/// Remove the downloads that OffSync made for a playlist and that no other playlist in this folder has.
fn clear_folder(dir: &Path, playlist: &str) -> Option<usize> {
    if !dir.is_dir() {
        return Some(0);
    }
    let mut index = Index::load(dir);
    let names = index.update(playlist, &[]);
    index.playlists.remove(playlist);
    let mut removed = 0;
    for name in names {
        match fs::remove_file(dir.join(&name)) {
            Ok(()) => removed += 1,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return None,
        }
        index.made.remove(&name);
    }
    index.forget(dir).ok()?;
    Some(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mirror::{Made, Ours};

    struct World {
        dir: tempfile::TempDir,
        env: Env,
        state: State,
        store: Store,
        rates: Rates,
        known: Known,
    }

    impl World {
        fn new(cfg: &Config) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let env = Env { home: dir.path().into(), data: dir.path().into(), bins: vec![] };
            let store = Store { path: dir.path().join("c.json"), older: dir.path().join("d.json") };
            store.save(cfg).unwrap();
            World {
                env,
                state: State::new(dir.path().join("x.log")),
                store,
                rates: Rates::default(),
                known: Known::load(dir.path().join("known.json")),
                dir,
            }
        }
        fn rules(&self) -> Rules<'_> {
            Rules {
                env: &self.env,
                state: &self.state,
                store: &self.store,
                rates: &self.rates,
                known: &self.known,
            }
        }
        fn downloads(&self) -> PathBuf {
            let music = self.dir.path().join("Music/OffSync/Calm");
            fs::create_dir_all(&music).unwrap();
            for n in ["a.m4a", "b.m4a", "mine.m4a"] {
                fs::write(music.join(n), "12345").unwrap();
            }
            fs::write(
                music.join(".shokz-sync-index.json"),
                r#"{"files":{"a":"a.m4a","b":"b.m4a","m":"mine.m4a"},
                    "playlists":{"PL-a":["a","b","m"],"PL-other":["b"]},"made":["a.m4a","b.m4a"]}"#,
            )
            .unwrap();
            music
        }
    }

    fn config() -> Config {
        let device = Device {
            kind: "mass".into(),
            name: "Not there".into(),
            uuid: "U-1".into(),
            bitrate: 128,
            ..Device::default()
        };
        let rule = |id: &str, folder: &str| Rule {
            name: folder.into(),
            id: id.into(),
            device: device.key(),
            folder: folder.into(),
            rip_dir: folder.into(),
            ..Rule::default()
        };
        Config {
            playlists: vec![rule("PL-a", "Calm"), rule("PL-new", "New")],
            devices: vec![device.clone()],
            ..Config::default()
        }
    }

    #[test]
    fn the_size_of_a_choice_is_known_before_a_download() {
        let mut cfg = config();
        let w = World::new(&cfg);
        w.downloads();
        w.known.fill("mass:U-1", "Calm", "PL-a", (7, 1));
        w.known.saw("mass:U-1", Room { free: 1, total: 2 });
        let counts = HashMap::from([("PL-new".to_string(), 10)]);
        let song = 128_000 / 8 * 240;
        let space = &w.rules().space(&cfg, &counts)[1];
        assert_eq!((space.needs, space.filled), (15 + 10 * song, 7));
        cfg.devices[0].bitrate = 256;
        assert_eq!(w.rules().space(&cfg, &counts)[1].needs, 15 + 10 * song * 2);
    }

    #[test]
    fn more_episodes_need_more_room_and_a_short_podcast_does_not() {
        let mut cfg = config();
        cfg.playlists.truncate(1);
        // Two episodes are all there is, though ten may stay.
        let show = Rule { id: "feed:1".into(), keep: 10, ..cfg.playlists[0].clone() };
        cfg.playlists = vec![show];
        let w = World::new(&cfg);
        let index = r#"{"files":{"a":"a.m4a","b":"b.m4a"},"playlists":{"feed:1":["a","b"]}}"#;
        fs::write(w.downloads().join(".shokz-sync-index.json"), index).unwrap();
        let needs = |cfg: &Config| w.rules().space(cfg, &HashMap::new())[1].needs;
        assert_eq!(needs(&cfg), 10);
        cfg.playlists[0].keep = 5;
        assert_eq!(needs(&cfg), 10 + 3 * guess(&cfg.playlists[0], 128));
        cfg.playlists[0].keep = 1;
        assert_eq!(needs(&cfg), 5);
    }

    #[test]
    fn without_a_device_only_the_size_on_this_computer_counts() {
        let mut cfg = config();
        cfg.playlists.iter_mut().for_each(|r| r.device = String::new());
        // The same playlist on a device has the same downloads.
        cfg.playlists.push(Rule { device: "mass:U-1".into(), ..cfg.playlists[0].clone() });
        let w = World::new(&cfg);
        w.downloads();
        let space = w.rules().space(&cfg, &HashMap::from([("PL-new".to_string(), 10)]));
        let new = 10 * 256_000 / 8 * 240;
        assert_eq!((space[0].device.as_str(), space[0].needs), ("", 15 + new));
        assert_eq!(space[0].rules, [("PL-a".into(), 15), ("PL-new".into(), new)]);
        assert_eq!((space[1].needs, space[1].rules.len()), (15, 1));
    }

    #[test]
    fn a_rule_without_a_device_can_go_with_its_downloads() {
        let mut cfg = config();
        cfg.playlists[0].device = String::new();
        let w = World::new(&cfg);
        let music = w.downloads();
        let cfg = w.rules().remove("PL-a", "", true, true).unwrap();
        assert_eq!(cfg.playlists.len(), 1);
        assert!(!music.join("a.m4a").exists() && music.join("mine.m4a").exists());
    }

    #[test]
    fn how_many_songs_are_there_is_known_for_each_place() {
        let cfg = config();
        let w = World::new(&cfg);
        w.downloads();
        let here = |n: usize| w.rules().space(&cfg, &HashMap::new()).remove(n).songs;
        assert_eq!(here(0), [("PL-a".to_string(), 3, 3)]);
        assert_eq!(here(1), [("PL-a".to_string(), 0, 3)]);
        w.known.fill("mass:U-1", "Calm", "PL-a", (7, 2));
        assert_eq!(here(1), [("PL-a".to_string(), 2, 3)]);
        // Written down by an earlier version, that did not count.
        w.known.fill("mass:U-1", "Calm", "PL-a", (7, 0));
        assert_eq!(here(1), []);
    }

    #[test]
    fn without_a_checkbox_files_stay() {
        let w = World::new(&config());
        let music = w.downloads();
        let cfg = w.rules().remove("PL-a", "mass:U-1", false, false).unwrap();
        assert_eq!((cfg.playlists.len(), &w.store.load()), (1, &cfg));
        assert!(music.join("a.m4a").exists());
    }

    #[test]
    fn only_downloads_of_offsync_go_that_no_other_playlist_has() {
        let w = World::new(&config());
        let music = w.downloads();
        w.rules().remove("PL-a", "mass:U-1", false, true).unwrap();
        let left = |n: &str| music.join(n).exists();
        assert!(!left("a.m4a") && left("b.m4a") && left("mine.m4a"));
    }

    #[test]
    fn an_empty_folder_goes_with_the_downloads() {
        for (chosen, own, left) in [(false, false, false), (false, true, true), (true, false, true)]
        {
            let mut cfg = config();
            cfg.playlists.truncate(1);
            let w = World::new(&cfg);
            let music = w.downloads();
            if chosen {
                w.store
                    .change(|c| c.playlists[0].source_dir = music.to_string_lossy().into_owned())
                    .unwrap();
            }
            // Only what OffSync put there, and what the Finder left.
            let mut index = Index::load(&music);
            index.playlists.retain(|id, _| id == "PL-a");
            index.made = index.files.values().cloned().collect();
            index.save(&music).unwrap();
            fs::remove_file(music.join("mine.m4a")).unwrap();
            fs::write(music.join(".DS_Store"), "x").unwrap();
            if own {
                fs::write(music.join("notes.txt"), "x").unwrap();
            }
            w.rules().remove("PL-a", "mass:U-1", false, true).unwrap();
            assert_eq!(music.exists(), left, "{chosen} {own}");
            // The sync folder itself always stays.
            assert!(music.parent().unwrap().exists());
        }
    }

    #[test]
    fn the_folder_of_the_podcasts_goes_with_the_last_one() {
        let mut cfg = config();
        cfg.playlists.truncate(1);
        cfg.playlists[0].id = "feed:1".into();
        cfg.playlists[0].rip_dir = "Podcasts/One".into();
        let two = Rule {
            id: "feed:2".into(),
            rip_dir: "Podcasts/Two".into(),
            ..cfg.playlists[0].clone()
        };
        cfg.playlists.push(two);
        let w = World::new(&cfg);
        let all = w.dir.path().join("Music/OffSync/Podcasts");
        for name in ["One", "Two"] {
            fs::create_dir_all(all.join(name)).unwrap();
        }
        w.rules().remove("feed:1", "mass:U-1", false, true).unwrap();
        assert!(!all.join("One").exists() && all.join("Two").exists());
        w.rules().remove("feed:2", "mass:U-1", false, true).unwrap();
        assert!(!all.exists() && all.parent().unwrap().exists());
    }

    #[test]
    fn a_watch_is_left_alone_until_it_was_unplugged() {
        let mut cfg = config();
        cfg.devices[0].kind = "mtp".into();
        cfg.devices[0].serial = "1".into();
        let w = World::new(&cfg);
        let key = cfg.devices[0].key();
        let busy = w.state.start(Task::Sync).unwrap();
        // While a sync is busy the user is asked first.
        assert_eq!(w.rules().eject(&key, false).unwrap_err().key, "dev.sync_busy");
        std::thread::scope(|s| {
            s.spawn(|| {
                while !busy.cancelled() {}
                // The song of this moment is not cut off.
                assert!(!busy.at_once());
                w.state.sync_again(&key);
                drop(busy);
            });
            w.rules().eject(&key, true).unwrap();
        });
        assert!(w.state.is_let_go(&key) && w.state.take_unfinished(false).is_empty());
        let here = std::collections::BTreeSet::from([key.clone()]);
        w.state.connected(&here);
        w.state.is_back(&key, std::time::Instant::now());
        assert_eq!(w.state.leaving(&key), Some(crate::state::Stand::Ejected));
        w.state.connected(&Default::default());
        assert!(!w.state.is_let_go(&key));
        // Back again it gets the rest, because the user had asked for that sync.
        assert!(w.state.asked().is_empty());
        w.state.connected(&here);
        assert_eq!(w.state.asked(), here);
        w.state.take_unfinished(false);
        // Or until the user wants a sync after all.
        w.rules().eject(&key, false).unwrap();
        w.state.sync_begins(vec![key.clone()]);
        assert!(!w.state.is_let_go(&key) && w.state.leaving(&key).is_none());
    }

    #[test]
    fn a_rule_stays_when_its_files_cannot_be_removed() {
        let mut cfg = config();
        let twin = Rule { device: "mtp:1".into(), ..cfg.playlists[0].clone() };
        cfg.playlists.push(twin);
        let w = World::new(&cfg);
        let music = w.downloads();
        let refused = |on_device, downloads| {
            w.rules().remove("PL-a", "mass:U-1", on_device, downloads).unwrap_err().key
        };
        assert_eq!(refused(true, false), "rule.connect_first");
        assert_eq!(refused(false, true), "rule.shared");
        assert_eq!(w.store.load().playlists.len(), 3);
        assert!(music.join("a.m4a").exists());
    }

    #[test]
    fn a_rule_can_go_while_offsync_works_on_another_one() {
        let mut cfg = config();
        cfg.playlists.iter_mut().for_each(|r| r.device = String::new());
        cfg.playlists[1].rip_dir = "Other".into();
        let w = World::new(&cfg);
        let music = w.downloads();
        let download = w.state.start(Task::Download).unwrap();
        let _sync = w.state.start(Task::Sync).unwrap();
        let part = |r: &Rule| parts_beside(&cfg, r, &w.env.home, false).remove(0);
        let _busy = download.part(&part(&cfg.playlists[1])).unwrap();
        w.rules().remove("PL-a", "", false, true).unwrap();
        assert!(!download.cancelled() && !music.join("a.m4a").exists());
        assert_eq!(w.store.load().playlists.len(), 1);
    }

    #[test]
    fn work_for_a_rule_ends_before_its_files_go() {
        let mut cfg = config();
        cfg.playlists.truncate(1);
        cfg.playlists[0].device = String::new();
        let w = World::new(&cfg);
        let music = w.downloads();
        let download = w.state.start(Task::Download).unwrap();
        let mine = parts_beside(&cfg, &cfg.playlists[0], &w.env.home, false).remove(0);
        let part = download.part(&mine).unwrap();
        std::thread::scope(|s| {
            let gone = s.spawn(|| w.rules().remove("PL-a", "", false, true).map(|_| ()));
            while !download.cancelled() {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(part.ended() && music.join("a.m4a").exists());
            drop(part);
            gone.join().unwrap().unwrap();
        });
        // The download itself goes on, with the next playlist.
        assert!(!download.cancelled() && !music.join("a.m4a").exists());
    }

    #[test]
    fn downloads_stay_when_another_rule_needs_them_meanwhile() {
        let mut cfg = config();
        cfg.playlists.truncate(1);
        cfg.playlists[0].device = String::new();
        // Another playlist in the same folder, written in another way.
        let other = Rule {
            id: "PL-other".into(),
            rip_dir: String::new(),
            source_dir: "~/Music/OffSync/../OffSync/Calm".into(),
            ..cfg.playlists[0].clone()
        };
        cfg.playlists.push(other);
        let w = World::new(&cfg);
        let music = w.downloads();
        let download = w.state.start(Task::Download).unwrap();
        let theirs = parts_beside(&cfg, &cfg.playlists[1], &w.env.home, false).remove(0);
        let part = download.part(&theirs).unwrap();
        std::thread::scope(|s| {
            let gone = s.spawn(|| w.rules().remove("PL-a", "", false, true).map(|_| ()));
            while !download.cancelled() {
                std::thread::sleep(Duration::from_millis(5));
            }
            let twin = Rule { device: "mass:U-1".into(), ..cfg.playlists[0].clone() };
            w.store.change(|c| c.playlists.push(twin)).unwrap();
            drop(part);
            assert_eq!(gone.join().unwrap().unwrap_err().key, "rule.shared");
        });
        assert!(music.join("a.m4a").exists());
    }

    fn player(w: &World, check: fn(&Volume) -> bool) -> Target {
        let volume = Volume {
            name: "PLAYER".into(),
            uuid: "U-1".into(),
            path: w.dir.path().join("disk"),
            free: 5,
            total: 9,
        };
        Target { device: w.store.load().devices[0].clone(), at: At::Disk(volume), check }
    }

    #[test]
    fn what_the_user_takes_off_a_player_shows_at_once() {
        let cfg = config();
        let w = World::new(&cfg);
        let folder = w.dir.path().join("disk/Calm");
        fs::create_dir_all(&folder).unwrap();
        for (name, text) in [("a.m4a", "aa"), ("b.m4a", "bbb"), ("mine.mp3", "own music")] {
            fs::write(folder.join(name), text).unwrap();
        }
        let made = |size| Made { source: 1, bitrate: 1, size };
        let ours = Ours::from([("a.m4a".to_string(), made(2)), ("b.m4a".to_string(), made(3))]);
        usb::save_list(&w.known.owner().list(&folder), &ours).unwrap();
        w.known.fill("mass:U-1", "Calm", "PL-a", (5, 1));
        let target = player(&w, |_| true);
        let At::Disk(volume) = &target.at else { unreachable!() };
        let look = || {
            w.rules().saw(&cfg, &target.device, volume);
            let filled = w.known.filled("mass:U-1", "Calm").unwrap();
            assert_eq!(filled.playlist, "PL-a");
            filled.bytes
        };
        assert_eq!(look(), 5);
        assert_eq!(w.known.room("mass:U-1"), Some(Room { free: 5, total: 9 }));
        fs::remove_file(folder.join("b.m4a")).unwrap();
        assert_eq!(look(), 2);
        // The folder went too: the rule still knows that it filled it once.
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(look(), 0);
        w.known.resize("mass:U-1", "Calm", (5, 1));
        fs::remove_dir_all(w.dir.path().join("disk")).unwrap();
        assert_eq!(look(), 5);
    }

    #[test]
    fn a_player_is_ejected_during_a_sync_only_after_that_sync_stopped() {
        let w = World::new(&config());
        let rules = w.rules();
        let soon = Duration::from_millis(300);
        let key = |r: Result<Running, Msg>| r.err().map(|m| m.key);
        let busy = w.state.start(Task::Sync).unwrap();
        assert_eq!(key(rules.end_sync(None, soon)), Some("dev.sync_busy"));
        assert!(!busy.cancelled());
        // It is asked to stop, but goes on: then the player stays.
        assert_eq!(key(rules.end_sync(Some(State::cancel), soon)), Some("dev.not_stopped"));
        assert!(busy.cancelled());
        std::thread::scope(|s| {
            s.spawn(|| {
                while !busy.cancelled() {}
                drop(busy);
            });
            assert!(rules.end_sync(Some(State::cancel), Duration::from_secs(20)).is_ok());
        });
        assert!(!w.state.running(Task::Sync));
    }

    #[test]
    fn only_a_disk_that_offsync_may_use_is_ejected() {
        let w = World::new(&config());
        let asked = std::cell::Cell::new(0);
        let yes = |_: &Path| {
            asked.set(asked.get() + 1);
            true
        };
        let r = w.rules().eject_target(&player(&w, |_| false), &yes);
        assert_eq!((r.unwrap_err().key, asked.get()), ("sync.not_connected", 0));
        assert!(w.rules().eject_target(&player(&w, |_| true), &yes).is_ok());
        assert_eq!((asked.get(), w.state.keys()), (1, vec!["sync.ejected"]));
        let r = w.rules().eject_target(&player(&w, |_| true), &|_| false);
        assert_eq!(r.unwrap_err().key, "sync.not_ejected");
    }
}
