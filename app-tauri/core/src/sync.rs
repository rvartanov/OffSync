//! Bring the players up to date with the playlists.

use crate::config::{Config, Device, Rule, Store, FEED};
use crate::device::{eject, find_volume, is_paired_watch, may_write, volumes, Volume};
use crate::files::{audio_files, is_audio_name, relative_folder, same_name_key, sanitize};
use crate::i18n::Msg;
use crate::known::{show, Known};
use crate::library::{in_order, match_existing, Index};
use crate::local;
use crate::mirror::{May, Wanted};
use crate::mtp::{self, Watch};
use crate::session::Session;
use crate::state::{Came, Running, State, Task};
use crate::tools::Env;
use crate::transcode::{prepare, Rates};
use crate::usb::{self, Job, Owner};
use crate::ytm::{tracks, Browse};
use sha1::{Digest, Sha1};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub struct Sync<'a> {
    pub env: &'a Env,
    pub state: &'a State,
    pub store: &'a Store,
    pub session: &'a Session,
    pub rates: &'a Rates,
    pub known: &'a Known,
}

struct Music {
    files: Vec<PathBuf>,
    /// Songs of the playlist without a download: names without extension.
    keep: Vec<String>,
    /// The playlist was read completely just now.
    certain: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How<'a> {
    /// Everything that is paired and connected.
    All,
    /// These devices, by `Device::key`.
    Only(&'a [String]),
    /// The same, but OffSync starts it itself.
    Automatic(&'a [String]),
}

/// A paired device that is connected.
pub struct Target {
    pub device: Device,
    pub at: At,
    /// `device::may_write`, asked right before a disk is changed.
    pub check: fn(&Volume) -> bool,
}

pub enum At {
    Disk(Volume),
    Watch(Watch),
}

/// The paired devices that are connected, of those that `wants` picks. With `state` it says which ones
/// are not.
pub fn connected(
    env: &Env,
    state: Option<&State>,
    cfg: &Config,
    wants: &dyn Fn(&Device) -> bool,
) -> Vec<Target> {
    let say = |msg| {
        if let Some(state) = state {
            state.note(msg);
        }
    };
    let mut found = vec![];
    let mut disks = None;
    let mut watch = None;
    for d in cfg.devices.iter().filter(|d| wants(d)) {
        let at = if d.kind == "mtp" {
            let seen = watch.get_or_insert_with(|| {
                mtp::detect(env).unwrap_or_else(|why| {
                    say(why);
                    None
                })
            });
            seen.clone().filter(|w| is_paired_watch(d, w)).map(At::Watch)
        } else {
            let disks = disks.get_or_insert_with(volumes);
            find_volume(d, disks).map(|v| At::Disk(v.clone()))
        };
        match at {
            Some(at) => found.push(Target { device: d.clone(), at, check: may_write }),
            None => say(Msg::new("sync.not_connected").with("name", d.shown())),
        }
    }
    found
}

/// The folder of a rule as the device has it.
pub fn device_folder(device: &Device, rule: &Rule) -> Option<PathBuf> {
    if device.kind == "mtp" {
        return Some(PathBuf::from(sanitize(&rule.folder)));
    }
    relative_folder(&rule.folder)
}

/// What a sync works on for this rule.
pub fn sync_part(rule: &Rule) -> String {
    // All podcasts of a device go together.
    let id = if rule.is_podcast() { FEED } else { &rule.id };
    format!("{}\n{id}", rule.device)
}

/// Under which name `Known` has what a rule put in its folder on a device.
pub fn known_as(rule: &Rule, folder: &str) -> String {
    if rule.is_podcast() {
        show(folder, &rule.id)
    } else {
        folder.into()
    }
}

/// One podcast on its way to a device.
struct Show<'a> {
    rule: &'a Rule,
    /// Its name in the names of its files.
    label: String,
    wanted: Vec<Wanted>,
    /// Not to be made now, but not to be removed either: names without extension.
    stays: Vec<String>,
    /// It is known which episodes it has.
    certain: bool,
}

fn stem_of(name: &str) -> String {
    let audio = is_audio_name(name);
    name.rsplit_once('.').filter(|_| audio).map_or(name, |n| n.0).to_string()
}

/// The name of an episode, with or without extension, in the folder that all podcasts share: with the
/// name of its podcast after the day. Two podcasts can have an episode with the same name.
fn shared_name(label: &str, name: &str) -> String {
    match name.split_at_checked(11) {
        Some((day, title)) if usb::has_day(name) && day.ends_with(' ') => {
            format!("{day}{label} - {title}")
        }
        _ => format!("{label} - {name}"),
    }
}

/// A short name for a podcast, that no other one in `taken` has.
fn new_label(name: &str, id: &str, taken: &HashSet<String>) -> String {
    // Together with the longest name of an episode it stays under the limit of a disk.
    let end = (0..=name.len().min(40)).rev().find(|n| name.is_char_boundary(*n)).unwrap_or(0);
    let short = sanitize(&name[..end]);
    if !taken.contains(&same_name_key(&short)) {
        return short;
    }
    let mark = format!("{:x}", Sha1::digest(id.as_bytes()));
    format!("{short} ({})", &mark[..8])
}

/// The work for a device: first its podcasts, all at once because they share a folder, and then
/// the rest. A few episodes do not wait for a thousand songs.
fn turns<'a>(rules: impl Iterator<Item = &'a Rule>) -> Vec<Vec<&'a Rule>> {
    let (podcasts, music): (Vec<_>, Vec<_>) = rules.partition(|r| r.is_podcast());
    let first = Some(podcasts).filter(|p| !p.is_empty());
    first.into_iter().chain(music.into_iter().map(|r| vec![r])).collect()
}

impl Target {
    /// The place of a disk, when it may be changed now.
    pub fn disk(&self, volume: &Volume) -> Result<PathBuf, Msg> {
        let absent = || Msg::new("sync.not_connected").with("name", self.device.shown());
        (self.check)(volume).then(|| volume.path.clone()).ok_or_else(absent)
    }

    /// Name and size of what OffSync put in a folder, or nothing when that cannot be read.
    pub fn there(&self, env: &Env, owner: &Owner, folder: &Path) -> Option<Vec<(String, u64)>> {
        match &self.at {
            At::Disk(v) => usb::there(owner, &v.path, folder),
            At::Watch(w) => mtp::there(env, &w.serial, &folder.to_string_lossy()),
        }
    }

    /// Size and number of what OffSync put in a folder, or nothing when it never did.
    fn filled(&self, env: &Env, owner: &Owner, folder: &Path) -> Option<(u64, u32)> {
        match &self.at {
            At::Disk(v) => usb::filled(owner, &v.path, folder),
            At::Watch(w) => mtp::filled(env, &w.serial, &folder.to_string_lossy()),
        }
    }
}

impl Sync<'_> {
    fn targets(&self, cfg: &Config, how: How, quiet: bool) -> Vec<Target> {
        connected(self.env, (!quiet).then_some(self.state), cfg, &|d| {
            let key = d.key();
            let asked = match how {
                How::Only(keys) | How::Automatic(keys) => keys.contains(&key),
                _ => true,
            };
            asked && d.enabled && cfg.playlists.iter().any(|r| r.enabled && r.device == key)
        })
    }

    /// The music in a folder of the user, or why it cannot be used now.
    fn folder(&self, dir: &Path, target: &Target) -> Result<Music, Msg> {
        if let At::Disk(volume) = &target.at {
            if dir.is_dir() && local::overlaps(dir, &volume.path) {
                return Err(Msg::new("folder.on_device"));
            }
        }
        let files = local::songs(dir).ok_or_else(|| Msg::new("folder.gone"))?;
        if files.is_empty() {
            return Err(Msg::new("folder.empty"));
        }
        Ok(Music { files, keep: vec![], certain: true })
    }

    /// The episodes that the last download chose to keep here.
    fn episodes(&self, dir: &Path, rule: &Rule, early: bool) -> Music {
        let index = Index::load(dir);
        let files = index.last_seen(&rule.id, dir);
        if files.is_none() && !early {
            self.state.note(Msg::new("sync.not_yet").with("name", &rule.name));
        }
        // What the user took away on this computer stays on the device.
        let ids = || index.playlists.get(&rule.id).into_iter().flatten();
        let names = ids().filter_map(|id| index.files.get(id));
        let mut keep: Vec<String> =
            names.filter_map(|n| Some(n.rsplit_once('.')?.0.to_string())).collect();
        // And so does one that did not come in here, as with another download folder.
        keep.extend(ids().filter_map(|id| index.names.get(id)).map(|n| sanitize(n)));
        Music { certain: files.is_some(), files: files.unwrap_or_default(), keep }
    }

    fn music(&self, dir: &Path, rule: &Rule, web: &mut dyn Browse) -> Music {
        let index = Index::load(dir);
        let listed = if self.session.signed_in() {
            tracks(web, &rule.id)
        } else {
            Err(Msg::new("yt.signed_out"))
        };
        let listed = match listed {
            Ok(listed) => listed,
            Err(why) => {
                self.state.set_broken(&rule.id, "", Some(why));
                self.state.note(Msg::new("sync.uncertain").with("name", &rule.name));
                let files = index.last_seen(&rule.id, dir).unwrap_or_else(|| audio_files(dir));
                return Music { files, keep: vec![], certain: false };
            }
        };
        self.state.set_broken(&rule.id, "", None);
        let songs = &listed.tracks[..];
        let found = match_existing(songs, dir, &index);
        let missing = songs.iter().filter(|t| !found.contains_key(&t.video_id));
        let mut keep: Vec<String> =
            missing.clone().chain(&listed.unplayable).map(|t| sanitize(&t.display())).collect();
        let names = missing.filter_map(|t| index.files.get(&t.video_id));
        keep.extend(names.filter_map(|n| Some(n.rsplit_once('.')?.0.to_string())));
        // Another download folder than last time, or never downloaded: what the player has
        // is all there is.
        let certain = index.playlists.contains_key(&rule.id);
        if !certain {
            self.state.note(Msg::new("sync.not_yet").with("name", &rule.name));
        }
        Music { files: in_order(songs, &found), keep, certain }
    }

    /// Returns false when a sync runs already.
    pub fn run(&self, web: &mut dyn Browse, how: How) -> bool {
        let automatic = matches!(how, How::Automatic(_));
        let started = if automatic {
            self.state.start_automatic(Task::Sync)
        } else {
            self.state.start(Task::Sync)
        };
        let Some(running) = started else {
            return false;
        };
        let cfg = self.store.load();
        if automatic && cfg.paused {
            return true;
        }
        if let (How::All, Some(why)) = (how, cfg.no_target()) {
            self.state.note(Msg::new(why));
            return true;
        }
        running.progress(Msg::new("sync.looking"));
        let targets = self.targets(&cfg, how, false);
        self.to(&cfg, &targets, web, &running);
        true
    }

    /// As long as a download goes on, bring to these devices what comes in, at once. It only adds; a whole
    /// sync after the download does the rest. `asked`: the user wanted this sync, also while paused.
    pub fn follow(&self, devices: &[String], asked: bool) {
        self.follow_to(asked, devices, &|cfg| self.targets(cfg, How::Only(devices), true));
    }

    fn follow_to(&self, asked: bool, devices: &[String], find: &dyn Fn(&Config) -> Vec<Target>) {
        let started = if asked {
            self.state.start(Task::Sync)
        } else {
            self.state.start_automatic(Task::Sync)
        };
        let Some(running) = started else { return };
        if !asked && self.store.load().paused {
            return;
        }
        self.state.follows(devices.to_vec());
        while !running.cancelled() && !self.state.enough() {
            let came = self.state.take_came();
            if came.is_empty() {
                if !self.state.downloading() {
                    return;
                }
                running.progress(Msg::new("sync.waits"));
                running.songs(vec![], std::iter::empty());
                std::thread::sleep(std::time::Duration::from_millis(300));
                continue;
            }
            // Looked up each time: one can be gone by now, and the room on it changes.
            let cfg = self.store.load();
            let targets = find(&cfg);
            if targets.is_empty() {
                return;
            }
            for target in &targets {
                self.bring(&cfg, target, &came, &running);
            }
        }
    }

    /// Bring what came in to one device.
    fn bring(&self, cfg: &Config, target: &Target, came: &[Came], running: &Running) {
        let key = target.device.key();
        let has = |r: &Rule| came.iter().any(|(id, _)| *id == r.id);
        let mine = cfg.playlists.iter().filter(|r| r.enabled && r.device == key);
        let mut row = turns(mine);
        row.retain(|rules| rules.iter().any(|r| has(r)));
        for (at, rules) in row.iter().enumerate() {
            if running.cancelled() || self.state.enough() {
                return;
            }
            running.turn(rules[0], row[at + 1..].iter().map(|rules| rules[0]));
            let Some(_part) = running.part(&sync_part(rules[0])) else { continue };
            let mut rules = rules.clone();
            rules.retain(|rule| self.wanted(rule));
            match rules[..] {
                [] => {}
                [rule, ..] if rule.is_podcast() => {
                    self.podcasts(cfg, target, &rules, &mut HashSet::new(), running, true);
                }
                [rule, ..] => self.songs(cfg, target, rule, came, running),
            }
        }
    }

    /// Add the songs of this playlist that came in. Nothing is compared or removed.
    fn songs(&self, cfg: &Config, target: &Target, rule: &Rule, came: &[Came], running: &Running) {
        let device = &target.device;
        let key = device.key();
        let Some(dir) = cfg.rule_dir(rule, &self.env.home) else { return };
        let Some(folder) = device_folder(device, rule) else { return };
        let shown = folder.to_string_lossy();
        let shared = cfg.playlists.iter().filter(|r| r.device == key && r.id != rule.id).any(|r| {
            device_folder(device, r)
                .is_some_and(|f| same_name_key(&f.to_string_lossy()) == same_name_key(&shown))
        });
        let owner = self.known.owner();
        let filled = self.known.filled(&key, &shown);
        let had_list = target.filled(self.env, &owner, &folder).is_some();
        // Only in a folder that is of this rule, or that is new. Anything else a whole sync looks at first.
        let own = filled.as_ref().map_or(!had_list, |f| f.playlist == rule.id);
        if shared || !own {
            return;
        }
        let files = came.iter().filter(|(id, file)| *id == rule.id && file.parent() == Some(&dir));
        let files: Vec<PathBuf> = files.map(|(_, file)| file.clone()).collect();
        let plays = device.plays();
        let wanted = prepare(self.env, self.rates, &files, device.bitrate, plays);
        if wanted.is_empty() {
            return;
        }
        let job = Job {
            env: self.env,
            state: self.state,
            owner: &owner,
            running,
            rule: (&rule.id, &key),
            name: &rule.name,
            wanted: &wanted,
            keep: &[],
            may: May { remove: false, convert: false },
            filled: filled.is_some(),
            looked: Default::default(),
            early: true,
        };
        match &target.at {
            At::Disk(volume) => match target.disk(volume) {
                Ok(path) => usb::mirror(&job, &path, &folder),
                Err(_) => return,
            },
            At::Watch(watch) => mtp::mirror(&job, watch, &shown),
        };
        if let (true, Some(now)) = (job.looked.get(), target.filled(self.env, &owner, &folder)) {
            self.known.fill(&key, &shown, &rule.id, now);
        }
    }

    fn to(&self, cfg: &Config, targets: &[Target], web: &mut dyn Browse, running: &Running) {
        self.state.sync_begins(targets.iter().map(|t| t.device.key()).collect());
        for (at, target) in targets.iter().enumerate() {
            let device = &target.device;
            let key = device.key();
            let mut folders = HashSet::new();
            let mut all_ok = true;
            // Songs that come in during the sync can miss it. Then the rest goes in a next one.
            let mut later = false;
            let mine = || cfg.playlists.iter().filter(|r| r.enabled && r.device == key);
            let row = turns(mine());
            for (at_row, rules) in row.iter().enumerate() {
                let others = targets[at + 1..].iter().flat_map(|t| {
                    let key = t.device.key();
                    turns(cfg.playlists.iter().filter(|r| r.enabled && r.device == key))
                });
                let after = row[at_row + 1..].iter().cloned().chain(others);
                running.turn(rules[0], after.map(|rules| rules[0]));
                if running.cancelled() {
                    all_ok = false;
                    break;
                }
                // Changed or removed by the user since this sync began: then not as it was.
                let Some(part) = running.part(&sync_part(rules[0])) else {
                    later = true;
                    continue;
                };
                let mut rules = rules.clone();
                rules.retain(|rule| self.wanted(rule));
                let ok = match rules[..] {
                    [] => continue,
                    [rule, ..] if rule.is_podcast() => {
                        self.podcasts(cfg, target, &rules, &mut folders, running, false)
                    }
                    [rule, ..] => self.rule(cfg, target, rule, &mut folders, web, running),
                };
                // Held back for a removal, which can still fail.
                later |= part.ended();
                all_ok &= ok || part.ended();
            }
            // Something else needs the device for a moment. After that this goes on.
            if running.again() {
                targets[at..].iter().for_each(|t| _ = self.state.sync_again(&t.device.key()));
                return;
            }
            // The same for a rule that the user made or changed meanwhile.
            let now = self.store.load().playlists;
            let new = |r: &Rule| r.enabled && r.device == key && !cfg.playlists.contains(r);
            // Also what came in while the last rule was copied.
            let more = self.state.more_came(mine());
            later |= more || now.iter().any(new);
            // Stopped halfway: then it is not known what is missing.
            let ended = (!later && !running.cancelled()).then_some(all_ok);
            self.state.sync_ends(cfg, device, ended);
            if later {
                if !running.cancelled() && self.state.sync_again(&key) && more {
                    self.state.note(Msg::new("sync.more").with("name", device.shown()));
                }
                continue;
            }
            // After a problem the disk stays connected, so that it can be looked at.
            if let (At::Disk(volume), true, true) = (&target.at, device.auto_eject, all_ok) {
                let ejected = self.state.ejecting(&key, || match target.disk(volume) {
                    Ok(path) if eject(&path) => Ok(()),
                    _ => Err(()),
                });
                self.state.note(if ejected.is_ok() {
                    Msg::new("sync.ejected").with("name", device.shown())
                } else {
                    Msg::new("sync.not_ejected").with("name", device.shown())
                });
            }
        }
    }

    fn wanted(&self, rule: &Rule) -> bool {
        self.store.load().playlists.contains(rule)
    }

    /// The podcasts of a device, in one folder with the newest episode first. `early`: others are still being
    /// downloaded, and a whole sync follows. Returns false when something could not be done.
    fn podcasts(
        &self,
        cfg: &Config,
        target: &Target,
        rules: &[&Rule],
        folders: &mut HashSet<String>,
        running: &Running,
        early: bool,
    ) -> bool {
        let device = &target.device;
        let key = device.key();
        let lead = rules[0];
        let name = rules.iter().map(|r| &r.name[..]).collect::<Vec<_>>().join(", ");
        let Some(folder) = device_folder(device, lead) else {
            self.state.note(Msg::new("sync.bad_folder").with("name", &name));
            return false;
        };
        let shown = folder.to_string_lossy().into_owned();
        folders.insert(same_name_key(&shown));
        running.progress(
            Msg::new("sync.reading").with("name", &name).with("id", &lead.id).with("device", &key),
        );
        let plays = device.plays();
        let owner = self.known.owner();
        let filled = self.known.filled(&key, &shown);
        // As with a playlist: a folder that is new here is looked at first.
        let own = filled.as_ref().is_some_and(|f| f.playlist == FEED);
        let had_list = target.filled(self.env, &owner, &folder).is_some();
        if !own && had_list {
            if early {
                return false;
            }
            self.state.note(Msg::new("sync.first").with("name", &name));
        }
        // Episodes in a folder of an earlier version move in the whole sync.
        if early && rules.iter().any(|r| self.older_folder(cfg, device, r).is_some()) {
            return false;
        }
        let shows: HashMap<&str, String> =
            rules.iter().map(|r| (&r.id[..], self.label(cfg, &key, r, &shown))).collect();
        let label = |rule: &Rule| shows[&rule.id[..]].clone();
        for rule in rules {
            self.bring_older(cfg, target, rule, &label(rule), &folder);
        }
        let before = self.known.shows(&key, &shown);
        let of = |id: &str| -> Vec<String> {
            let mine = before.iter().filter(|f| f.playlist == id);
            mine.flat_map(|f| f.names.clone()).collect()
        };
        // What is there of a podcast that is not in this sync stays: its rule is off, or was removed
        // while the user chose to keep the episodes.
        let absent = before.iter().filter(|f| rules.iter().all(|r| r.id != f.playlist));
        let mut keep: Vec<String> = absent.flat_map(|f| &f.names).map(|n| stem_of(n)).collect();
        let mut each: Vec<Show> = vec![];
        for rule in rules {
            if running.cancelled() {
                self.state.note(Msg::new("sync.stopped"));
                return false;
            }
            let music = match cfg.rule_dir(rule, &self.env.home) {
                Some(dir) => self.episodes(&dir, rule, early),
                None => {
                    self.state.note(Msg::new("rip.bad_folder").with("name", &rule.name));
                    Music { files: vec![], keep: vec![], certain: false }
                }
            };
            let label = label(rule);
            let mut wanted = prepare(self.env, self.rates, &music.files, device.bitrate, plays);
            wanted.iter_mut().for_each(|w| w.name = shared_name(&label, &w.name));
            // What cannot be made playable now stays as it is on the player.
            let can: HashSet<&Path> = wanted.iter().map(|w| w.source.as_path()).collect();
            let left = music.files.iter().filter(|f| !can.contains(f.as_path()));
            let left = left.filter_map(|f| Some(f.file_stem()?.to_string_lossy().into_owned()));
            let mut stays: Vec<String> =
                left.chain(music.keep).map(|n| shared_name(&label, &n)).collect();
            if !music.certain {
                stays.extend(of(&rule.id).iter().map(|n| stem_of(n)));
            }
            keep.extend(stays.iter().cloned());
            each.push(Show { rule, label, wanted, stays, certain: music.certain });
        }
        let all_there = each.iter().all(|s| s.certain);
        let freed = if early { 0 } else { self.make_room(cfg, target, &each, &folder) };
        // Whose they are is known before they come, also when this stops halfway.
        let sizes: HashMap<String, u64> = target
            .there(self.env, &owner, &folder)
            .unwrap_or_default()
            .into_iter()
            .map(|(n, size)| (same_name_key(&n), size))
            .collect();
        for show in &each {
            let mut names = of(&show.rule.id);
            names.extend(show.wanted.iter().map(|w| w.name.clone()));
            let mut seen = HashSet::new();
            names.retain(|n| seen.insert(same_name_key(n)));
            let size = |n: &str| sizes.get(&same_name_key(n)).copied().unwrap_or(0);
            let files: Vec<_> = names.into_iter().map(|n| (n.clone(), size(&n))).collect();
            self.known.fill_show(&key, &shown, &show.rule.id, &files);
        }
        let mut wanted: Vec<Wanted> = each.iter().flat_map(|s| s.wanted.clone()).collect();
        wanted.sort_by(|a, b| usb::newest_first(&a.name, &b.name));
        if !early {
            rules.iter().for_each(|r| _ = self.state.set_broken(&r.id, &key, None));
        }
        let job = Job {
            env: self.env,
            state: self.state,
            owner: &owner,
            running,
            rule: (&lead.id, &key),
            name: &name,
            wanted: &wanted,
            keep: &keep,
            // Without a list before, all that is on it now came from the own folders of these podcasts.
            may: May { remove: !early && (own || !had_list), convert: !early && !device.only_new },
            filled: filled.is_some(),
            looked: Default::default(),
            early,
        };
        let disk = match &target.at {
            At::Disk(volume) => match target.disk(volume) {
                Ok(path) => Some(path),
                Err(why) => {
                    job.note(why);
                    return false;
                }
            },
            At::Watch(_) => None,
        };
        let ok = match (&target.at, &disk) {
            (At::Watch(watch), _) => {
                let watch = Watch { free: watch.free.map(|f| f + freed), ..watch.clone() };
                mtp::mirror(&job, &watch, &shown)
            }
            (_, Some(path)) => usb::mirror(&job, path, &folder),
            _ => false,
        };
        let others = rules[1..].iter().map(|r| &r.id[..]);
        if !early {
            self.state.share_broken(&lead.id, others, &key);
        }
        if let (Some(path), false) = (&disk, running.cancelled()) {
            // A watch makes its own order.
            if let Err(why) = usb::arrange(&owner, path, &folder) {
                self.state.write(&format!("the order of the episodes: {why}"));
            }
        }
        let Some(now) = target.filled(self.env, &owner, &folder) else { return false };
        let playlist = if job.looked.get() {
            FEED.into()
        } else {
            filled.map(|f| f.playlist).unwrap_or_default()
        };
        self.known.fill(&key, &shown, &playlist, now);
        let there = target.there(self.env, &owner, &folder).unwrap_or_default();
        for show in &each {
            let before = of(&show.rule.id);
            let names = show.wanted.iter().map(|w| &w.name).chain(&before);
            let names: HashSet<String> = names.map(|n| same_name_key(n)).collect();
            let mut mine = there.clone();
            mine.retain(|(name, _)| names.contains(&same_name_key(name)));
            self.known.fill_show(&key, &shown, &show.rule.id, &mine);
            self.leave_older(cfg, target, show, &mine, ok);
        }
        ok && all_there
    }

    /// What a podcast is called in the names of its files on this device: as its download folder. It
    /// never changes, because by these names OffSync knows its episodes there.
    fn label(&self, cfg: &Config, device: &str, rule: &Rule, folder: &str) -> String {
        let known = self.known.shows(device, folder);
        let (mine, others): (Vec<_>, Vec<_>) = known.iter().partition(|f| f.playlist == rule.id);
        if let Some(mine) = mine.iter().find(|f| !f.label.is_empty()) {
            return mine.label.clone();
        }
        let dir = cfg.rule_dir(rule, &self.env.home);
        let name = dir.and_then(|d| Some(d.file_name()?.to_string_lossy().into_owned()));
        let taken = others.iter().map(|f| same_name_key(&f.label)).collect();
        let label = new_label(name.as_deref().unwrap_or(&rule.name), &rule.id, &taken);
        self.known.name_show(device, folder, &rule.id, &label);
        label
    }

    /// The folder that an earlier version gave to this podcast alone, unless it has another use now.
    fn older_folder(&self, cfg: &Config, device: &Device, rule: &Rule) -> Option<String> {
        let key = device.key();
        let older = self.known.folder_of(&key, &rule.id)?;
        let mut others = cfg.playlists.iter().filter(|r| r.device == key);
        let used = others.any(|r| {
            device_folder(device, r)
                .is_some_and(|f| same_name_key(&f.to_string_lossy()) == same_name_key(&older))
        });
        (!used).then_some(older)
    }

    /// On a disk the episodes of an earlier version go to the shared folder as they are.
    fn bring_older(&self, cfg: &Config, target: &Target, rule: &Rule, label: &str, to: &Path) {
        let Some(older) = self.older_folder(cfg, &target.device, rule) else { return };
        let At::Disk(volume) = &target.at else { return };
        let Ok(disk) = target.disk(volume) else { return };
        let (key, shown) = (target.device.key(), to.to_string_lossy());
        // The user took the shared folder away: then it is not made again here.
        if self.known.filled(&key, &shown).is_some() && !disk.join(to).is_dir() {
            return;
        }
        let owner = self.known.owner();
        let from = Path::new(&older);
        let known = self.known.filled(&key, &known_as(rule, &shown)).unwrap_or_default().names;
        let mut files: Vec<_> = known.into_iter().map(|n| (n, 0)).collect();
        let coming = usb::there(&owner, &disk, from).unwrap_or_default();
        files.extend(coming.iter().map(|(n, size)| (shared_name(label, n), *size)));
        self.known.fill_show(&key, &shown, &rule.id, &files);
        if let Err(why) = usb::adopt(&owner, &disk, (from, to), &|n| shared_name(label, n)) {
            self.state.write(&format!("moving the episodes of {}: {why}", rule.name));
        }
    }

    /// On a watch nothing can move, so for a while the episodes are there twice. When that does not
    /// fit, those that are ready on this computer, and those that the podcast no longer has, go first. Returns how many
    /// bytes that gave; nothing goes when it would not be enough.
    fn make_room(&self, cfg: &Config, target: &Target, each: &[Show], folder: &Path) -> u64 {
        let At::Watch(watch) = &target.at else { return 0 };
        let Some(free) = watch.free else { return 0 };
        let there = target.there(self.env, &self.known.owner(), folder).unwrap_or_default();
        let there: HashSet<String> = there.iter().map(|f| same_name_key(&f.0)).collect();
        let new = |w: &&Wanted| !there.contains(&same_name_key(&w.name));
        let coming = || each.iter().flat_map(|s| &s.wanted).filter(new).map(|w| w.estimate);
        let spare = coming().max().unwrap_or(0).max(20_000_000);
        let needs = coming().sum::<u64>() + spare;
        if needs <= free {
            return 0;
        }
        let mut go: Vec<(String, Vec<(String, u64)>)> = vec![];
        for show in each {
            let Some(older) = self.older_folder(cfg, &target.device, show.rule) else { continue };
            let ready: HashSet<String> =
                show.wanted.iter().map(|w| same_name_key(&stem_of(&w.name))).collect();
            let mut files = mtp::there(self.env, &watch.serial, &older).unwrap_or_default();
            let stays: HashSet<String> = show.stays.iter().map(|n| same_name_key(n)).collect();
            files.retain(|(n, _)| {
                let name = same_name_key(&stem_of(&shared_name(&show.label, n)));
                // Or the podcast no longer has it.
                ready.contains(&name) || show.certain && !stays.contains(&name)
            });
            go.push((older, files));
        }
        let size = |files: &[(String, u64)]| files.iter().map(|f| f.1).sum::<u64>();
        if needs > free + go.iter().map(|g| size(&g.1)).sum::<u64>() {
            return 0;
        }
        let mut freed = 0;
        for (older, files) in go.iter().filter(|g| !g.1.is_empty()) {
            let names: Vec<String> = files.iter().map(|f| f.0.clone()).collect();
            match mtp::clear(self.env, watch, older, Some(&names)) {
                Ok(_) => freed += size(files),
                Err(why) => self.state.note(why),
            }
        }
        freed
    }

    /// What is in the shared folder leaves the older one, and so does what the podcast no longer has.
    /// Only what OffSync put there, and the folder itself only when nothing else is in it.
    fn leave_older(
        &self,
        cfg: &Config,
        target: &Target,
        show: &Show,
        shared: &[(String, u64)],
        ok: bool,
    ) {
        let Some(older) = self.older_folder(cfg, &target.device, show.rule) else { return };
        let (key, owner) = (target.device.key(), self.known.owner());
        let from = Path::new(&older);
        let same = |n: &str| same_name_key(&stem_of(n));
        let shared: HashSet<String> = shared.iter().map(|f| same(&f.0)).collect();
        let needed: HashSet<String> = show
            .stays
            .iter()
            .map(|n| same_name_key(n))
            .chain(show.wanted.iter().map(|w| same(&w.name)))
            .collect();
        let done = |n: &str| {
            let name = same(&shared_name(&show.label, n));
            shared.contains(&name) || ok && show.certain && !needed.contains(&name)
        };
        let clear = |only: Option<&[String]>| match &target.at {
            At::Disk(volume) => target
                .disk(volume)
                .is_ok_and(|path| usb::clear(&owner, &path, from, only).is_some()),
            At::Watch(watch) => mtp::clear(self.env, watch, &older, only).is_ok(),
        };
        let there = || target.there(self.env, &owner, from);
        // The folder went, or cannot be read now.
        let Some(files) = there() else { return };
        let mut names: Vec<String> = files.into_iter().map(|f| f.0).collect();
        names.retain(|n| done(n));
        if !names.is_empty() && !clear(Some(&names)) {
            // The next sync tries it again.
            return;
        }
        if there().is_some_and(|t| t.is_empty()) && clear(None) {
            self.known.forget(&key, &older);
        }
    }

    /// One playlist to one device. Returns false when something could not be done.
    #[allow(clippy::too_many_arguments)]
    fn rule(
        &self,
        cfg: &Config,
        target: &Target,
        rule: &Rule,
        folders: &mut HashSet<String>,
        web: &mut dyn Browse,
        running: &Running,
    ) -> bool {
        let device = &target.device;
        let key = device.key();
        let refuse = |why: &'static str| {
            self.state.note(Msg::new(why).with("name", &rule.name));
            false
        };
        let Some(dir) = cfg.rule_dir(rule, &self.env.home) else {
            return refuse("rip.bad_folder");
        };
        let Some(folder) = device_folder(device, rule) else {
            return refuse("sync.bad_folder");
        };
        let shown = folder.to_string_lossy();
        // Two playlists in one folder would remove each other's songs.
        if !folders.insert(same_name_key(&shown)) {
            self.state
                .note(Msg::new("sync.same_folder").with("name", &rule.name).with("folder", &shown));
            return false;
        }
        running.progress(
            Msg::new("sync.reading")
                .with("name", &rule.name)
                .with("id", &rule.id)
                .with("device", &key),
        );
        let mut music = if rule.is_folder() {
            match self.folder(&dir, target) {
                Ok(music) => music,
                Err(why) => {
                    self.state.set_broken(&rule.id, &key, Some(why));
                    return refuse("rule.broken");
                }
            }
        } else {
            self.music(&dir, rule, web)
        };
        let filled = self.known.filled(&key, &shown);
        let owner = self.known.owner();
        // A folder that this rule did not fill before, for example from before an update: look
        // first, remove from the next sync on.
        let own = filled.as_ref().is_some_and(|f| f.playlist == rule.id);
        if !own && music.certain && target.filled(self.env, &owner, &folder).is_some() {
            self.state.note(Msg::new("sync.first").with("name", &rule.name));
        }
        // Older settings can give two playlists one folder. Then the songs of the other are there too.
        let shared = cfg.playlists.iter().filter(|r| r.device == key && r.id != rule.id).any(|r| {
            device_folder(device, r)
                .is_some_and(|f| same_name_key(&f.to_string_lossy()) == same_name_key(&shown))
        });
        let plays = device.plays();
        // Looking at the bitrate of thousands of songs takes minutes, so it can be stopped.
        let mut wanted: Vec<Wanted> = vec![];
        for some in music.files.chunks(20) {
            if running.cancelled() {
                self.state.note(Msg::new("sync.stopped"));
                return false;
            }
            wanted.extend(prepare(self.env, self.rates, some, device.bitrate, plays));
        }
        if rule.is_folder() {
            // A song that cannot go now can be there under another name: then nothing is removed.
            music.certain &= wanted.len() == music.files.len();
            local::name(&mut wanted);
        }
        // What cannot be made playable now stays as it is on the player.
        let can: HashSet<&Path> = wanted.iter().map(|w| w.source.as_path()).collect();
        let left = music.files.iter().filter(|f| !can.contains(f.as_path()));
        let stems = left.filter_map(|f| Some(f.file_stem()?.to_string_lossy().into_owned()));
        let keep: Vec<String> = music.keep.iter().cloned().chain(stems).collect();
        self.state.set_broken(&rule.id, &key, None);
        let job = Job {
            env: self.env,
            state: self.state,
            owner: &owner,
            running,
            rule: (&rule.id, &key),
            name: &rule.name,
            wanted: &wanted,
            keep: &keep,
            may: May { remove: music.certain && own && !shared, convert: !device.only_new },
            filled: filled.is_some(),
            looked: Default::default(),
            early: false,
        };
        let ok = match &target.at {
            At::Disk(volume) => match target.disk(volume) {
                Ok(path) => usb::mirror(&job, &path, &folder),
                Err(why) => {
                    self.state.note(why);
                    return false;
                }
            },
            At::Watch(watch) => mtp::mirror(&job, watch, &shown),
        };
        if let Some(now) = target.filled(self.env, &owner, &folder) {
            // Only a complete look at both sides makes the folder one of this rule.
            let playlist = if music.certain && job.looked.get() {
                rule.id.clone()
            } else {
                filled.map(|f| f.playlist).unwrap_or_default()
            };
            self.known.fill(&key, &shown, &playlist, now);
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::file_name;
    use crate::session::{Cookie, MemoryStore};
    use crate::ytm::tests::{first, item, Pages};
    use std::fs;
    use std::sync::Arc;

    const PLAYER: &str = "mass:U-1";

    struct World {
        dir: tempfile::TempDir,
        env: Env,
        state: State,
        store: Store,
        session: Session,
        rates: Rates,
        known: Known,
    }

    impl World {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir(dir.path().join("disk")).unwrap();
            fs::create_dir(dir.path().join("data")).unwrap();
            let env = Env { home: dir.path().into(), data: dir.path().join("data"), bins: vec![] };
            World {
                state: State::new(dir.path().join("x.log")),
                store: Store { path: dir.path().join("c.json"), older: dir.path().join("d.json") },
                session: Session::new(Box::new(Arc::new(MemoryStore::default())), &env.data),
                rates: Rates::default(),
                known: Known::load(env.data.join("known.json")),
                env,
                dir,
            }
        }
        fn sign_in(&self) {
            let cookie = Cookie {
                domain: "youtube.com".into(),
                path: "/".into(),
                name: "SAPISID".into(),
                value: "made-up".into(),
                secure: true,
            };
            self.session.replace(vec![cookie]).unwrap();
        }
        fn sync(&self) -> Sync<'_> {
            Sync {
                env: &self.env,
                state: &self.state,
                store: &self.store,
                session: &self.session,
                rates: &self.rates,
                known: &self.known,
            }
        }
        /// A download folder with these songs, that OffSync has seen.
        fn downloads(&self, playlist: &str, songs: &[&str]) -> PathBuf {
            let music = self.dir.path().join("Music/OffSync").join(playlist);
            fs::create_dir_all(&music).unwrap();
            for n in songs {
                fs::write(music.join(format!("Band - {n}.m4a")), n).unwrap();
            }
            let mut index = Index::load(&music);
            index.playlists.insert(format!("PL-{playlist}"), vec![]);
            index.save(&music).unwrap();
            music
        }
        fn to(&self, cfg: &Config, answers: Vec<Result<serde_json::Value, Msg>>) {
            self.to_disk(cfg, answers, |_| true);
        }
        fn to_disk(
            &self,
            cfg: &Config,
            answers: Vec<Result<serde_json::Value, Msg>>,
            check: fn(&Volume) -> bool,
        ) {
            let path = self.dir.path().join("disk");
            let disk = Volume { name: "disk".into(), uuid: "U-1".into(), path, free: 0, total: 0 };
            let target = Target { device: cfg.devices[0].clone(), at: At::Disk(disk), check };
            let running = self.state.start(Task::Sync).unwrap();
            self.store.save(cfg).unwrap();
            self.sync().to(cfg, &[target], &mut Pages(answers), &running);
        }
        fn on_disk(&self, folder: &str) -> Vec<String> {
            let folder = self.dir.path().join("disk").join(folder);
            audio_files(&folder).iter().map(|p| file_name(p)).collect()
        }
    }

    fn rule(name: &str, folder: &str) -> Rule {
        Rule {
            name: name.into(),
            id: format!("PL-{name}"),
            device: PLAYER.into(),
            folder: folder.into(),
            rip_dir: name.into(),
            ..Rule::default()
        }
    }
    fn config(playlists: Vec<Rule>) -> Config {
        let player = Device { kind: "mass".into(), uuid: "U-1".into(), ..Device::default() };
        Config { devices: vec![player], playlists, ..Config::default() }
    }
    fn songs(titles: &[&str]) -> Result<serde_json::Value, Msg> {
        Ok(first(titles.iter().map(|t| item(&format!("video-{t}"), t, "Band")).collect()))
    }

    #[test]
    fn a_player_stays_connected_until_the_download_is_done() {
        let w = World::new();
        w.sign_in();
        w.downloads("Calm", &["One"]);
        let mut cfg = config(vec![rule("Calm", "Calm")]);
        cfg.devices[0].auto_eject = true;
        let download = w.state.start(Task::Download).unwrap();
        w.to(&cfg, vec![songs(&["One", "Two"])]);
        assert_eq!(w.on_disk("Calm").len(), 1);
        let tried = |w: &World| w.state.keys().contains(&"sync.not_ejected");
        assert!(!tried(&w) && w.state.keys().contains(&"sync.more"));
        assert!(w.state.take_unfinished(false).is_empty());
        w.downloads("Calm", &["One", "Two"]);
        drop(download);
        // Now the rest, and only then it goes. Here that fails: it is a made-up disk.
        assert_eq!(w.state.take_unfinished(false).into_keys().collect::<Vec<_>>(), [PLAYER]);
        w.to(&cfg, vec![songs(&["One", "Two"])]);
        assert_eq!(w.on_disk("Calm").len(), 2);
        assert!(tried(&w) && w.state.take_unfinished(false).is_empty());
    }

    /// Wait for something that another thread does.
    fn soon(what: &dyn Fn() -> bool) {
        for _ in 0..500 {
            if what() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("it did not come");
    }
    fn disk(w: &World, cfg: &Config) -> Vec<Target> {
        let path = w.dir.path().join("disk");
        let at = Volume { name: "disk".into(), uuid: "U-1".into(), path, free: 0, total: 0 };
        vec![Target { device: cfg.devices[0].clone(), at: At::Disk(at), check: |_| true }]
    }

    #[test]
    fn a_song_goes_to_the_player_as_soon_as_it_came_in() {
        let w = World::new();
        w.sign_in();
        let music = w.downloads("Calm", &["One"]);
        let mut cfg = config(vec![rule("Calm", "Calm"), rule("Run", "Run")]);
        cfg.devices[0].auto_eject = true;
        w.to(&cfg, vec![songs(&["One"]), songs(&[])]);
        let download = w.state.start(Task::Download).unwrap();
        let comes = |playlist: &str, name: &str| {
            let file = w.downloads(playlist, &[name]).join(format!("Band - {name}.m4a"));
            w.state.came(&format!("PL-{playlist}"), &file);
        };
        std::thread::scope(|s| {
            comes("Calm", "Two");
            let keys = [PLAYER.to_string()];
            let (sync, w) = (w.sync(), &w);
            let follow = s.spawn(move || sync.follow_to(false, &keys, &|cfg| disk(w, cfg)));
            soon(&|| w.on_disk("Calm").len() == 2);
            // A playlist that is new on the player, and a song that is not in the folder of its rule.
            comes("Run", "Three");
            w.state.came("PL-Run", &music.join("Band - One.m4a"));
            soon(&|| w.on_disk("Run") == ["Band - Three.m4a"]);
            // It goes on, and the player stays: more can come.
            soon(&|| w.state.view("en").sync.progress.starts_with("Waiting"));
            assert_eq!(w.state.stand(&cfg, &cfg.devices[0], false), crate::state::Stand::Syncing);
            assert!(!follow.is_finished());
            drop(download);
        });
        assert!(!w.state.running(Task::Sync) && !w.state.keys().contains(&"sync.failed"));
        // The whole sync after it takes away what has to go, and counts everything.
        w.to(&cfg, vec![songs(&["Two"]), songs(&["Three"])]);
        assert_eq!((w.on_disk("Calm"), w.on_disk("Run").len()), (vec!["Band - Two.m4a".into()], 1));
    }

    #[test]
    fn what_comes_in_waits_after_a_stop_and_makes_way_for_a_whole_sync() {
        let w = World::new();
        let cfg = config(vec![rule("Calm", "Calm")]);
        w.store.save(&cfg).unwrap();
        let file = w.downloads("Calm", &["One"]).join("Band - One.m4a");
        // Without a download nothing is early.
        w.state.came("PL-Calm", &file);
        assert!(!w.state.has_come());
        // And what is left of one does not go along with the next.
        let one = w.state.start(Task::Download).unwrap();
        w.state.came("PL-Calm", &file);
        assert!(w.state.has_come());
        drop(one);
        assert!(!w.state.has_come() && w.state.take_came().is_empty());
        let follow = |stop: fn(&State)| {
            let download = w.state.start(Task::Download).unwrap();
            w.state.came("PL-Calm", &file);
            assert!(w.state.has_come());
            std::thread::scope(|s| {
                let keys = [PLAYER.to_string()];
                let (sync, w) = (w.sync(), &w);
                let follow = s.spawn(move || sync.follow_to(false, &keys, &|cfg| disk(w, cfg)));
                soon(&|| w.on_disk("Calm").len() == 1 && !w.state.has_come());
                stop(&w.state);
                soon(&|| follow.is_finished());
            });
            download
        };
        // Another device was connected: afterwards this goes on.
        let download = follow(|s| assert!(s.end_following()));
        w.state.came("PL-Calm", &file);
        assert!(w.state.has_come());
        drop(download);
        w.state.take_came();
        // The user stopped it: then it is quiet until this download is over.
        let download = follow(State::stop_sync);
        w.state.came("PL-Calm", &file);
        assert!(!w.state.has_come());
        drop(download);
        assert!(!w.state.has_come());
        let _next = w.state.start(Task::Download).unwrap();
        w.state.came("PL-Calm", &file);
        assert!(w.state.has_come());
    }

    #[test]
    fn a_folder_that_has_to_be_looked_at_first_gets_nothing_early() {
        let w = World::new();
        w.sign_in();
        let file = w.downloads("Calm", &["One"]).join("Band - One.m4a");
        let cfg = config(vec![rule("Calm", "Calm")]);
        w.store.save(&cfg).unwrap();
        // Filled for another playlist.
        w.known.fill(PLAYER, "Calm", "PL-other", (1, 1));
        let _download = w.state.start(Task::Download).unwrap();
        let running = w.state.start(Task::Sync).unwrap();
        w.sync().bring(&cfg, &disk(&w, &cfg)[0], &[("PL-Calm".into(), file)], &running);
        assert!(w.on_disk("Calm").is_empty() && w.state.keys().is_empty());
    }

    #[test]
    fn episodes_go_along_with_the_music_and_old_ones_leave_the_player() {
        let w = World::new();
        w.sign_in();
        w.downloads("Calm", &["One"]);
        let show = Rule { id: "feed:1".into(), keep: 1, ..rule("Show", "Show") };
        let folder = w.dir.path().join("Music/OffSync/Show");
        fs::create_dir_all(&folder).unwrap();
        let has = |n: &str| {
            fs::write(folder.join(format!("{n}.mp3")), n).unwrap();
            let mut index = Index::default();
            index.files.insert(n.into(), format!("{n}.mp3"));
            index.playlists.insert("feed:1".into(), vec![n.into()]);
            index.save(&folder).unwrap();
        };
        has("Old");
        let mut cfg = config(vec![rule("Calm", "Calm"), show]);
        cfg.devices[0].auto_eject = true;
        w.to(&cfg, vec![songs(&["One"])]);
        assert_eq!(
            (w.on_disk("Calm").len(), w.on_disk("Show")),
            (1, vec!["Show - Old.mp3".to_string()])
        );
        // One go for both, and one time to eject after it.
        let ejected =
            |w: &World| w.state.keys().iter().filter(|k| **k == "sync.not_ejected").count();
        assert_eq!(ejected(&w), 1);
        // While a new episode is on its way the player stays.
        let download = w.state.start(Task::Download).unwrap();
        w.to(&cfg, vec![songs(&["One"])]);
        assert_eq!(ejected(&w), 1);
        has("New");
        {
            // The new one goes at once, and the old one leaves in the whole sync.
            let running = w.state.start(Task::Sync).unwrap();
            w.sync().bring(&cfg, &disk(&w, &cfg)[0], &[("feed:1".into(), "".into())], &running);
            assert_eq!(w.on_disk("Show"), ["Show - New.mp3", "Show - Old.mp3"]);
        }
        drop(download);
        w.to(&cfg, vec![songs(&["One"])]);
        assert_eq!((w.on_disk("Show"), ejected(&w)), (vec!["Show - New.mp3".to_string()], 2));
        // One that is wanted and not here stays: another folder, in which only one came in.
        let mut index = Index::load(&folder);
        index.files.remove("New");
        index.names.insert("New".into(), "New".into());
        index.files.insert("More".into(), "More.mp3".into());
        index.playlists.insert("feed:1".into(), vec!["More".into(), "New".into()]);
        index.save(&folder).unwrap();
        fs::remove_file(folder.join("New.mp3")).unwrap();
        fs::write(folder.join("More.mp3"), "More").unwrap();
        w.to(&cfg, vec![songs(&["One"])]);
        assert_eq!(w.on_disk("Show"), ["Show - More.mp3", "Show - New.mp3"]);
        // Without the list of what was chosen nothing goes.
        fs::remove_file(folder.join(".shokz-sync-index.json")).unwrap();
        w.to(&cfg, vec![songs(&["One"])]);
        assert_eq!(w.on_disk("Show"), ["Show - More.mp3", "Show - New.mp3"]);
    }

    #[test]
    fn a_device_says_whether_it_can_go() {
        use crate::state::Stand;
        let w = World::new();
        w.sign_in();
        let music = w.downloads("Calm", &["One"]);
        let mut cfg = config(vec![rule("Calm", "Calm")]);
        let stand = |cfg: &Config| w.state.stand(cfg, &cfg.devices[0], false);
        assert_eq!(stand(&cfg), Stand::Behind);
        assert_eq!(stand(&config(vec![])), Stand::Idle);
        {
            // Which devices it does is not known at once; then only those that are not done yet.
            let _sync = w.state.start(Task::Sync).unwrap();
            assert_eq!(stand(&cfg), Stand::Syncing);
            w.state.sync_begins(vec!["other".into()]);
            assert_eq!(stand(&cfg), Stand::Behind);
        }
        w.to(&cfg, vec![songs(&["One"])]);
        assert_eq!(stand(&cfg), Stand::Done);
        assert_eq!(w.state.stand(&cfg, &cfg.devices[0], true), Stand::Waiting);
        {
            let _download = w.state.start(Task::Download).unwrap();
            assert_eq!(stand(&cfg), Stand::Waiting);
            // Not done when it ends before the download does.
            w.to(&cfg, vec![songs(&["One"])]);
        }
        assert_eq!(stand(&cfg), Stand::Waiting);
        w.state.take_unfinished(false);
        assert_eq!(stand(&cfg), Stand::Behind);
        w.to(&cfg, vec![songs(&["One"])]);
        w.state.something_new();
        assert_eq!(stand(&cfg), Stand::Behind);
        w.to(&cfg, vec![songs(&["One"])]);
        // What comes in while the last rule is copied is not on it yet.
        w.state.sync_begins(vec![PLAYER.into()]);
        let folder = Rule { id: "folder:/x".into(), ..rule("Calm", "Calm") };
        let show = Rule { id: "feed:1".into(), ..rule("Calm", "Calm") };
        let came = |rule: &Rule| w.state.more_came(std::iter::once(rule));
        let list = &cfg.playlists[0];
        assert!(!came(list) && !came(&show));
        // Each kind has its own downloads.
        let podcast = w.state.start(Task::Podcast).unwrap();
        assert!(came(&show) && !came(list) && !came(&folder));
        // It ended and found nothing: then the device has everything.
        drop(podcast);
        assert!(!came(&show));
        w.state.something_new();
        assert!(came(&folder));
        w.to(&cfg, vec![songs(&["One"])]);
        // Another bitrate, another rule, a problem, or taken off the computer in between.
        cfg.devices[0].bitrate += 64;
        assert_eq!(stand(&cfg), Stand::Behind);
        cfg.devices[0].bitrate -= 64;
        assert_eq!(stand(&cfg), Stand::Done);
        cfg.devices[0].mp3 = true;
        assert_eq!(stand(&cfg), Stand::Behind);
        cfg.devices[0].mp3 = false;
        w.state.set_broken("PL-Calm", "", Some(Msg::new("yt.offline")));
        assert_eq!(stand(&cfg), Stand::Problem);
        w.state.set_broken("PL-Calm", "", None);
        w.state.connected(&Default::default());
        assert_eq!(stand(&cfg), Stand::Behind);
        cfg.playlists.push(rule("New", "New"));
        assert_eq!(stand(&cfg), Stand::Behind);
        assert!(music.is_dir());
    }

    #[test]
    fn the_podcasts_of_a_device_go_first_and_together() {
        let rule = |id: &str| Rule { id: id.into(), ..Rule::default() };
        let all = ["PL-1", "folder:/x", "feed:1", "feed:2"].map(rule);
        let ids = |rules: &[Rule]| -> Vec<String> {
            let join =
                |rules: Vec<&Rule>| rules.iter().map(|r| &r.id[..]).collect::<Vec<_>>().join("+");
            turns(rules.iter()).into_iter().map(join).collect()
        };
        assert_eq!(ids(&all), ["feed:1+feed:2", "PL-1", "folder:/x"]);
        assert_eq!(ids(&all[..1]), ["PL-1"]);
        assert!(ids(&[]).is_empty());
    }

    #[test]
    fn a_player_stays_when_a_download_came_and_went_during_the_last_rule() {
        /// A whole download happens while the playlist is read.
        struct Meanwhile<'a>(&'a State, Pages);
        impl Browse for Meanwhile<'_> {
            fn ask(
                &mut self,
                what: &str,
                body: serde_json::Value,
            ) -> Result<serde_json::Value, Msg> {
                let download = self.0.start(Task::Download);
                self.0.something_new();
                drop(download);
                self.1.ask(what, body)
            }
        }
        let w = World::new();
        w.sign_in();
        w.downloads("Calm", &["One"]);
        let mut cfg = config(vec![rule("Calm", "Calm")]);
        cfg.devices[0].auto_eject = true;
        w.store.save(&cfg).unwrap();
        let path = w.dir.path().join("disk");
        let disk = Volume { name: "disk".into(), uuid: "U-1".into(), path, free: 0, total: 0 };
        let device = cfg.devices[0].clone();
        let target = Target { device: device.clone(), at: At::Disk(disk), check: |_| true };
        let running = w.state.start(Task::Sync).unwrap();
        let mut web = Meanwhile(&w.state, Pages(vec![songs(&["One"])]));
        w.sync().to(&cfg, &[target], &mut web, &running);
        drop(running);
        assert!(!w.state.keys().contains(&"sync.not_ejected"));
        assert_eq!(w.state.stand(&cfg, &device, false), crate::state::Stand::Waiting);
        assert!(w.state.take_unfinished(false).contains_key(PLAYER));
        // The next one, in which nothing comes in, lets it go.
        w.to(&cfg, vec![songs(&["One"])]);
        assert!(w.state.keys().contains(&"sync.not_ejected"));
        assert_eq!(w.state.stand(&cfg, &device, false), crate::state::Stand::Stuck);
    }

    #[test]
    fn a_player_does_not_go_when_a_rule_was_held_back() {
        let w = World::new();
        w.sign_in();
        w.downloads("Calm", &["One"]);
        let mut cfg = config(vec![rule("Calm", "Calm")]);
        cfg.devices[0].auto_eject = true;
        let held =
            w.state.hold(Task::Sync, &[sync_part(&cfg.playlists[0])], std::time::Duration::ZERO);
        w.to(&cfg, vec![]);
        drop(held);
        assert!(w.on_disk("Calm").is_empty() && w.state.keys().is_empty());
        assert_eq!(w.state.take_unfinished(true).len(), 1);
    }

    #[test]
    fn taking_the_device_off_a_rule_removes_nothing_and_it_can_come_back() {
        let w = World::new();
        w.sign_in();
        let music = w.downloads("Calm", &["One", "Two"]);
        let mut cfg = config(vec![rule("Calm", "01/Calm")]);
        w.to(&cfg, vec![songs(&["One", "Two"])]);
        w.to(&cfg, vec![songs(&["One", "Two"])]);
        let both = ["Band - One.m4a", "Band - Two.m4a"];
        assert_eq!(w.on_disk("01/Calm"), both);
        let choose = |cfg: &mut Config, device: &str| {
            cfg.playlists[0].device = device.into();
            cfg.playlists[0].folder = String::new();
            cfg.name_folders(|_, _, _| false, |d, p| w.known.folder_of(d, p));
        };
        choose(&mut cfg, "");
        // Also when a song left the playlist meanwhile. No page is asked for.
        w.to(&cfg, vec![]);
        assert_eq!((w.on_disk("01/Calm").len(), audio_files(&music).len()), (2, 2));
        choose(&mut cfg, PLAYER);
        assert_eq!(cfg.playlists[0].folder, "01/Calm");
        w.to(&cfg, vec![songs(&["One", "Two"])]);
        assert_eq!(w.on_disk("01/Calm"), both);
        assert!(!w.dir.path().join("disk/Calm").exists());
    }

    #[test]
    fn a_disk_that_is_not_for_music_is_never_changed() {
        let w = World::new();
        w.sign_in();
        w.downloads("Calm", &["One", "Two"]);
        let cfg = config(vec![rule("Calm", "Calm")]);
        w.to_disk(&cfg, vec![songs(&["One", "Two"])], |_| false);
        assert_eq!(fs::read_dir(w.dir.path().join("disk")).unwrap().count(), 0);
        assert!(w.state.keys().contains(&"sync.not_connected"));
        // Also what OffSync put there itself stays.
        w.to(&cfg, vec![songs(&["One", "Two"])]);
        w.to(&cfg, vec![songs(&["One", "Two"])]);
        w.to_disk(&cfg, vec![songs(&["One"])], |_| false);
        assert_eq!(w.on_disk("Calm"), ["Band - One.m4a", "Band - Two.m4a"]);
        w.to(&cfg, vec![songs(&["One"])]);
        assert_eq!(w.on_disk("Calm"), ["Band - One.m4a"]);
    }

    #[test]
    fn two_playlists_never_share_a_folder_on_the_player() {
        let w = World::new();
        for name in ["one", "two", "three"] {
            // Never seen as a playlist: then all music of the download folder goes over.
            let music = w.downloads(name, &[name]);
            Index::default().save(&music).unwrap();
        }
        w.to(&config(vec![rule("one", "Mix"), rule("two", "mix"), rule("three", "../x")]), vec![]);
        assert_eq!(w.on_disk("Mix"), ["Band - one.m4a"]);
        assert!(!w.dir.path().join("x").exists());
        for key in ["sync.same_folder", "sync.bad_folder", "sync.uncertain"] {
            assert!(w.state.keys().contains(&key), "{key}");
        }
    }

    #[test]
    fn a_song_whose_download_is_missing_stays_on_the_player() {
        let w = World::new();
        w.sign_in();
        let music = w.downloads("Calm", &["One", "Two", "Left"]);
        let cfg = config(vec![rule("Calm", "Calm")]);
        w.to(&cfg, vec![songs(&["One", "Two", "Left"])]);
        assert_eq!(w.on_disk("Calm").len(), 3);
        // Two is no longer downloaded, Left left the playlist, but nothing was recorded here.
        fs::remove_file(music.join("Band - Two.m4a")).unwrap();
        Index::default().save(&music).unwrap();
        w.to(&cfg, vec![songs(&["One", "Two"])]);
        assert_eq!(w.on_disk("Calm").len(), 3);
        assert!(w.state.keys().contains(&"sync.not_yet"));
        w.downloads("Calm", &[]);
        w.to(&cfg, vec![songs(&["One", "Two"])]);
        assert_eq!(w.on_disk("Calm"), ["Band - One.m4a", "Band - Two.m4a"]);
        // A download that has to be converted, while the converter is missing.
        fs::write(music.join("Band - Two.opus"), "Two").unwrap();
        w.to(&cfg, vec![songs(&["One", "Two"])]);
        assert_eq!(w.on_disk("Calm"), ["Band - One.m4a", "Band - Two.m4a"]);
    }

    #[test]
    fn a_playlist_that_is_empty_partial_or_unreachable_removes_nothing_and_breaks_the_rule() {
        let w = World::new();
        w.sign_in();
        w.downloads("Calm", &["One", "Two"]);
        let cfg = config(vec![rule("Calm", "Calm")]);
        w.to(&cfg, vec![songs(&["One", "Two"])]);
        let odd = serde_json::json!({"continuationViewModel": {"next": "t2"}});
        let partial = first(vec![item("video-One", "One", "Band"), odd]);
        let answers = [
            (Err(Msg::new("yt.offline")), "yt.offline"),
            (Err(Msg::new("yt.expired")), "yt.expired"),
            (Ok(first(vec![])), "yt.empty"),
            (Ok(partial), "yt.incomplete"),
            (Ok(serde_json::json!({})), "yt.unexpected"),
        ];
        for (answer, why) in answers {
            w.to(&cfg, vec![answer]);
            assert_eq!(w.on_disk("Calm").len(), 2, "{why}");
            assert_eq!(w.state.view("en").broken[0].why, Msg::new(why).text("en"));
        }
        w.session.sign_out().unwrap();
        w.to(&cfg, vec![]);
        assert_eq!(w.on_disk("Calm").len(), 2);
        assert_eq!(w.state.view("en").broken[0].why, Msg::new("yt.signed_out").text("en"));
        // As soon as the playlist can be read again, the rule works again.
        w.sign_in();
        w.to(&cfg, vec![songs(&["One"])]);
        assert_eq!(w.on_disk("Calm"), ["Band - One.m4a"]);
        assert!(w.state.view("en").broken.is_empty());
    }

    #[test]
    fn the_first_sync_after_an_update_removes_nothing() {
        let w = World::new();
        w.sign_in();
        w.downloads("Calm", &["One", "Two"]);
        let cfg = config(vec![rule("Calm", "Calm")]);
        w.to(&cfg, vec![songs(&["One", "Two"])]);
        // The older version kept its list on the player, but not which folders it filled.
        w.known.forget(PLAYER, "Calm");
        // A sync that could not read the playlist does not count as the first.
        w.to(&cfg, vec![Err(Msg::new("yt.offline"))]);
        w.to(&cfg, vec![songs(&["One"])]);
        assert_eq!(w.on_disk("Calm").len(), 2);
        assert!(w.state.keys().contains(&"sync.first"));
        w.to(&cfg, vec![songs(&["One"])]);
        assert_eq!(w.on_disk("Calm").len(), 1);
    }

    #[test]
    fn a_rule_that_shares_its_folder_with_another_removes_nothing() {
        let w = World::new();
        w.sign_in();
        w.downloads("One", &["One"]);
        w.downloads("Two", &["Two"]);
        let mut cfg = config(vec![rule("One", "Mix"), rule("Two", "Mix")]);
        cfg.playlists[0].enabled = false;
        w.to(&cfg, vec![songs(&["Two"])]);
        cfg.playlists[0].enabled = true;
        for _ in 0..3 {
            w.to(&cfg, vec![songs(&["One"])]);
        }
        assert_eq!(w.on_disk("Mix"), ["Band - One.m4a", "Band - Two.m4a"]);
    }

    #[test]
    fn a_sync_without_anything_to_do_says_why() {
        let w = World::new();
        let says = |cfg: &Config| {
            w.store.save(cfg).unwrap();
            w.sync().run(&mut Pages(vec![]), How::All);
            *w.state.keys().last().unwrap()
        };
        assert_eq!(says(&Config::default()), "sync.no_device");
        let mut cfg = config(vec![]);
        assert_eq!(says(&cfg), "sync.no_rule");
        cfg.devices[0].enabled = false;
        assert_eq!(says(&cfg), "sync.all_off");
        assert_eq!(says(&config(vec![rule("Calm", "Calm")])), "sync.not_connected");
    }

    #[test]
    fn an_automatic_sync_does_nothing_while_paused() {
        let w = World::new();
        w.store.save(&Config { paused: true, ..config(vec![rule("Calm", "Calm")]) }).unwrap();
        w.sync().run(&mut Pages(vec![]), How::Automatic(&[PLAYER.into()]));
        assert!(w.state.keys().is_empty());
        w.sync().run(&mut Pages(vec![]), How::Only(&[PLAYER.into()]));
        assert_eq!(w.state.keys(), ["sync.not_connected"]);
    }

    #[test]
    fn a_folder_that_the_user_removed_breaks_the_rule_until_the_user_decides() {
        let w = World::new();
        w.sign_in();
        w.downloads("Calm", &["One"]);
        let cfg = config(vec![rule("Calm", "Calm")]);
        w.to(&cfg, vec![songs(&["One"])]);
        fs::remove_dir_all(w.dir.path().join("disk/Calm")).unwrap();
        for _ in 0..2 {
            w.to(&cfg, vec![songs(&["One"])]);
            assert!(!w.dir.path().join("disk/Calm").exists());
            assert_eq!(w.state.broken("PL-Calm", PLAYER), Some("rule.folder_gone"));
        }
        w.known.forget(PLAYER, "Calm");
        w.to(&cfg, vec![songs(&["One"])]);
        assert_eq!(w.on_disk("Calm").len(), 1);
        assert_eq!(w.state.broken("PL-Calm", PLAYER), None);
    }

    #[test]
    fn only_the_devices_that_were_asked_for_are_touched() {
        use std::os::unix::fs::PermissionsExt;
        let mut w = World::new();
        let (asked, tool) = (w.dir.path().join("asked"), w.dir.path().join("mtp-detect"));
        fs::write(&tool, format!("#!/bin/sh\ntouch '{}'\n", asked.display())).unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        w.env.bins = vec![w.dir.path().into()];
        let watch = Device { kind: "mtp".into(), serial: "000EXAMPLE".into(), ..Device::default() };
        let mut cfg = config(vec![Rule { device: watch.key(), ..rule("Calm", "Calm") }]);
        cfg.devices.push(watch);
        w.sync().targets(&cfg, How::Only(&[PLAYER.into()]), false);
        assert!(!asked.exists());
        w.sync().targets(&cfg, How::All, false);
        assert!(asked.exists());
    }

    #[test]
    fn a_player_that_is_set_to_mp3_gets_its_songs_again_and_only_ours_go() {
        use std::os::unix::fs::PermissionsExt;
        let mut w = World::new();
        w.env.bins = vec![w.dir.path().join("bin")];
        w.sign_in();
        w.downloads("Calm", &["One"]);
        let program = w.env.bins[0].join("ffmpeg");
        fs::create_dir_all(&w.env.bins[0]).unwrap();
        let script = "#!/bin/sh\nfor last; do :; done\ncase \"$*\" in\n\
            *libmp3lame*) printf as-mp3 > \"$last\" ;;\n\
            *) echo 'bitrate: 129 kb/s' >&2; exit 1 ;;\nesac\n";
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let mut cfg = config(vec![rule("Calm", "Calm")]);
        w.store.save(&cfg).unwrap();
        w.to(&cfg, vec![songs(&["One"])]);
        assert_eq!(w.on_disk("Calm"), ["Band - One.m4a"]);
        fs::write(w.dir.path().join("disk/Calm/mine.m4a"), "mine").unwrap();
        for (mp3, name) in
            [(true, "Band - One.mp3"), (true, "Band - One.mp3"), (false, "Band - One.m4a")]
        {
            cfg.devices[0].mp3 = mp3;
            w.to(&cfg, vec![songs(&["One"])]);
            assert_eq!(w.on_disk("Calm"), [name, "mine.m4a"]);
        }
        // A song that cannot be made now stays as it is on the player, also the next time.
        fs::write(&program, "#!/bin/sh\nexit 1\n").unwrap();
        cfg.devices[0].mp3 = true;
        for _ in 0..2 {
            w.to(&cfg, vec![songs(&["One"])]);
            assert_eq!(w.on_disk("Calm"), ["Band - One.m4a", "mine.m4a"]);
        }
        assert!(w.state.keys().contains(&"sync.failed"));
        // The download never changes.
        assert!(w.dir.path().join("Music/OffSync/Calm/Band - One.m4a").exists());
    }

    #[test]
    fn a_folder_of_the_user_goes_to_a_player_without_a_playlist_and_is_only_read() {
        let w = World::new();
        let own = w.dir.path().join("own");
        let put = |name: &str, text: &str| {
            let path = own.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        put("A/01 Intro.mp3", "a");
        put("B/01 Intro.mp3", "bb");
        put("song.mp3", "c");
        let source = own.to_string_lossy().into_owned();
        let calm = Rule {
            name: "Calm".into(),
            id: format!("folder:{source}"),
            device: PLAYER.into(),
            folder: "Calm".into(),
            source_dir: source,
            ..Rule::default()
        };
        let cfg = config(vec![calm]);
        w.store.save(&cfg).unwrap();
        let mine = w.dir.path().join("disk/Calm/mine.mp3");
        fs::create_dir_all(mine.parent().unwrap()).unwrap();
        fs::write(&mine, "mine").unwrap();
        // Nobody signed in, and YouTube is not asked.
        let all = ["A - 01 Intro.mp3", "B - 01 Intro.mp3", "mine.mp3", "song.mp3"];
        w.to(&cfg, vec![]);
        w.to(&cfg, vec![]);
        assert_eq!(w.on_disk("Calm"), all);

        // Empty, gone, or on the player itself: nothing goes, and the rule says why.
        let away = w.dir.path().join("away");
        fs::rename(&own, &away).unwrap();
        let why = |cfg: &Config| {
            w.to(cfg, vec![]);
            assert_eq!(w.on_disk("Calm"), all);
            w.state.broken(&cfg.playlists[0].id, PLAYER)
        };
        assert_eq!(why(&cfg), Some("folder.gone"));
        fs::create_dir(&own).unwrap();
        assert_eq!(why(&cfg), Some("folder.empty"));
        let mut inside = cfg.clone();
        inside.playlists[0].source_dir = w.dir.path().join("disk").to_string_lossy().into();
        assert_eq!(why(&inside), Some("folder.on_device"));
        fs::remove_dir(&own).unwrap();
        fs::rename(&away, &own).unwrap();

        // A song that the user takes out goes from the player too, but never what is not of OffSync.
        fs::remove_file(own.join("song.mp3")).unwrap();
        w.to(&cfg, vec![]);
        assert_eq!(w.state.broken(&cfg.playlists[0].id, PLAYER), None);
        assert_eq!(w.on_disk("Calm"), &all[..3]);

        // The folder of the user stays as it is, also when the rule goes with its files.
        let rules = crate::rules::Rules {
            env: &w.env,
            state: &w.state,
            store: &w.store,
            rates: &w.rates,
            known: &w.known,
        };
        assert_eq!(rules.space(&cfg, &Default::default())[0].needs, 0);
        let left = rules.remove(&cfg.playlists[0].id, PLAYER, false, true).unwrap();
        assert!(left.playlists.is_empty());
        let mut here: Vec<_> = crate::local::songs(&own).unwrap();
        here.retain(|p| p.is_file());
        assert_eq!(here.len(), 2);
        assert_eq!(fs::read_dir(&own).unwrap().count(), 2);
    }

    /// Two podcasts for the player with these episodes on the computer.
    fn podcasts(w: &World, shows: &[(&str, &[&str])]) -> Config {
        let rules = shows.iter().map(|(name, episodes)| {
            let dir = w.dir.path().join("Music/OffSync").join(name);
            fs::create_dir_all(&dir).unwrap();
            let id = format!("feed:{name}");
            let mut index = Index::load(&dir);
            index.playlists.insert(id.clone(), episodes.iter().map(|e| e.to_string()).collect());
            for e in *episodes {
                fs::write(dir.join(format!("{e}.mp3")), e).unwrap();
                index.files.insert(e.to_string(), format!("{e}.mp3"));
            }
            index.save(&dir).unwrap();
            let feed = "https://example.test/feed".into();
            Rule { id, feed, keep: 3, ..rule(name, "Podcasts") }
        });
        let cfg = config(rules.collect());
        w.store.save(&cfg).unwrap();
        cfg
    }

    /// What is in the folder, in the order of its times, so as a player plays it.
    fn played(w: &World) -> Vec<String> {
        let dir = w.dir.path().join("disk/Podcasts");
        let mut files: Vec<_> = audio_files(&dir);
        files.sort_by_key(|f| f.metadata().unwrap().modified().unwrap());
        files.iter().map(|f| file_name(f).replace(".mp3", "")).collect()
    }

    #[test]
    fn all_podcasts_are_in_one_folder_with_the_newest_first() {
        let w = World::new();
        let (a, b) = ("2030-01-01 A", "2030-01-02 B");
        let cfg = podcasts(&w, &[("One", &[a]), ("Two", &[b])]);
        w.to(&cfg, vec![]);
        assert_eq!(played(&w), ["2030-01-02 Two - B", "2030-01-01 One - A"]);
        fs::write(w.dir.path().join("disk/Podcasts/Mine.mp3"), "of the user").unwrap();
        // A newer one comes first, and the one that it replaces goes.
        let cfg = podcasts(&w, &[("One", &["2030-01-03 C"]), ("Two", &[b])]);
        w.to(&cfg, vec![]);
        w.to(&cfg, vec![]);
        let now: Vec<_> = played(&w).into_iter().filter(|n| n != "Mine").collect();
        assert_eq!(now, ["2030-01-03 One - C", "2030-01-02 Two - B"]);
        assert_eq!(played(&w).len(), 3);
        assert_eq!(w.known.filled(PLAYER, "Podcasts/feed:One").unwrap().songs, 1);
        assert!(!w.dir.path().join("disk/Podcasts/.offsync-order").exists());
        // A rule that went while its episodes had to stay, and one that is not downloaded yet.
        let mut left = cfg.clone();
        left.playlists.remove(0);
        w.store.save(&left).unwrap();
        w.to(&left, vec![]);
        assert_eq!(played(&w).len(), 3);
        fs::remove_dir_all(w.dir.path().join("Music/OffSync/Two")).unwrap();
        w.store.save(&cfg).unwrap();
        w.to(&cfg, vec![]);
        assert_eq!(played(&w).len(), 3);
    }

    #[test]
    fn episodes_leave_the_folder_of_an_earlier_version_once_they_are_in_the_shared_one() {
        let w = World::new();
        let a = "2030-01-01 A";
        let mut cfg = podcasts(&w, &[("One", &[a])]);
        let disk = w.dir.path().join("disk");
        let older = disk.join("One");
        fs::create_dir(&older).unwrap();
        fs::write(older.join(format!("{a}.mp3")), a).unwrap();
        fs::write(older.join("Mine.mp3"), "of the user").unwrap();
        let size = a.len() as u64;
        let made = crate::mirror::Made { source: size, bitrate: 0, size };
        let ours = crate::mirror::Ours::from([(format!("{a}.mp3"), made)]);
        usb::save_list(&w.known.owner().list(&older), &ours).unwrap();
        w.known.fill(PLAYER, "One", "feed:One", (size, 1));
        cfg.playlists[0].folder = "One".into();
        cfg.name_folders(
            |d, f, p| w.known.filled(d, f).is_some_and(|f| f.playlist != p),
            |d, p| w.known.folder_of(d, p),
        );
        assert_eq!(cfg.playlists[0].folder, "Podcasts");
        w.store.save(&cfg).unwrap();
        w.to(&cfg, vec![]);
        assert_eq!(played(&w), ["2030-01-01 One - A"]);
        assert_eq!(
            audio_files(&older).iter().map(|f| file_name(f)).collect::<Vec<_>>(),
            ["Mine.mp3"]
        );
        assert_eq!(w.known.folder_of(PLAYER, "feed:One"), None);
        assert_eq!(w.known.folder_of(PLAYER, FEED), Some("Podcasts".into()));
    }

    /// The podcast has a folder of its own from an earlier version, with these files.
    fn older_folder(w: &World, cfg: &mut Config, at: usize, files: &[&str]) -> PathBuf {
        let name = cfg.playlists[at].name.clone();
        let older = w.dir.path().join("disk").join(&name);
        fs::create_dir(&older).unwrap();
        let mut ours = crate::mirror::Ours::new();
        for f in files {
            let size = f.len() as u64;
            fs::write(older.join(format!("{f}.mp3")), f).unwrap();
            let made = crate::mirror::Made { source: size, bitrate: 0, size };
            ours.insert(format!("{f}.mp3"), made);
        }
        usb::save_list(&w.known.owner().list(&older), &ours).unwrap();
        w.known.fill(PLAYER, &name, &format!("feed:{name}"), (1, files.len() as u32));
        older
    }

    #[test]
    fn episodes_that_are_not_on_the_computer_move_along_and_are_not_lost() {
        let w = World::new();
        let (a, b) = ("2030-01-01 A", "2030-01-02 B");
        let mut cfg = podcasts(&w, &[("One", &[a, b]), ("Two", &[a])]);
        let older = older_folder(&w, &mut cfg, 0, &[a, b]);
        let other = older_folder(&w, &mut cfg, 1, &[a]);
        // Another download folder: only one of the two is there.
        fs::remove_file(w.dir.path().join("Music/OffSync/One").join(format!("{a}.mp3"))).unwrap();
        // And of the other podcast nothing is known now.
        fs::remove_dir_all(w.dir.path().join("Music/OffSync/Two")).unwrap();
        for _ in 0..3 {
            w.to(&cfg, vec![]);
            // Two podcasts with an episode of the same name do not get in each other's way.
            assert_eq!(
                played(&w),
                ["2030-01-02 One - B", "2030-01-01 Two - A", "2030-01-01 One - A"]
            );
        }
        assert!(!older.exists() && !other.exists());
        assert_eq!(w.known.folder_of(PLAYER, "feed:One"), None);
        assert_eq!(w.known.filled(PLAYER, "Podcasts/feed:One").unwrap().songs, 2);
        assert_eq!(w.known.filled(PLAYER, "Podcasts/feed:Two").unwrap().songs, 1);
    }

    #[test]
    fn a_file_of_the_user_does_not_lose_an_episode_with_its_name() {
        let w = World::new();
        let a = "2030-01-01 A";
        let mut cfg = podcasts(&w, &[("One", &[a])]);
        let older = older_folder(&w, &mut cfg, 0, &[a]);
        let shared = w.dir.path().join("disk/Podcasts");
        fs::create_dir(&shared).unwrap();
        fs::write(shared.join("2030-01-01 One - A.mp3"), "something of the user").unwrap();
        w.to(&cfg, vec![]);
        w.to(&cfg, vec![]);
        assert!(older.join(format!("{a}.mp3")).exists());
        let text = fs::read_to_string(shared.join("2030-01-01 One - A.mp3")).unwrap();
        assert_eq!(text, "something of the user");
    }

    #[test]
    fn the_name_of_a_podcast_comes_after_the_day() {
        assert_eq!(shared_name("One", "2030-01-01 A.mp3"), "2030-01-01 One - A.mp3");
        assert_eq!(shared_name("One", "Zero"), "One - Zero");
        assert_eq!(shared_name("One", "2030-01-0é x"), "One - 2030-01-0é x");
        assert_eq!(stem_of("2030-01-01 Mr. X"), "2030-01-01 Mr. X");
        let taken = HashSet::from(["same".to_string()]);
        assert_eq!(new_label("Same", "feed:a", &HashSet::new()), "Same");
        assert!(new_label("Same", "feed:a", &taken).starts_with("Same ("));
        assert_eq!(new_label(&"é".repeat(80), "feed:a", &taken), "é".repeat(20));
    }

    #[test]
    fn another_podcast_with_the_same_name_does_not_rename_the_first() {
        let w = World::new();
        let (a, b) = ("2030-01-01 A", "2030-01-02 B");
        let one = "A podcast with a name of over forty letters, one";
        let two = "A podcast with a name of over forty letters, two";
        w.to(&podcasts(&w, &[(one, &[a, b])]), vec![]);
        let before = played(&w);
        assert_eq!(before.len(), 2);
        // One is only on the player now, and then the other podcast comes.
        let cfg = podcasts(&w, &[(one, &[a, b]), (two, &[b])]);
        fs::remove_file(w.dir.path().join("Music/OffSync").join(one).join(format!("{a}.mp3")))
            .unwrap();
        for _ in 0..3 {
            w.to(&cfg, vec![]);
            let now = played(&w);
            assert!(before.iter().all(|n| now.contains(n)) && now.len() == 3, "{now:?}");
        }
    }

    #[test]
    fn a_full_watch_first_lets_go_of_what_it_gets_again() {
        use crate::mtp::tests::FakeWatch;
        let (w, mut fake) = (World::new(), FakeWatch::new());
        fake.env.home = w.dir.path().into();
        let a = "2030-01-01 A";
        let mut cfg = podcasts(&w, &[("Calm", &[a])]);
        cfg.devices[0] =
            Device { kind: "mtp".into(), serial: "000EXAMPLE".into(), ..Device::default() };
        let key = cfg.devices[0].key();
        cfg.playlists[0].device = key.clone();
        w.store.save(&cfg).unwrap();
        let size = a.len() as u64;
        fake.put(50, 3, &format!("{a}.mp3"), size);
        // One that the podcast no longer has, and one of the user.
        fake.put(51, 3, "2029-01-01 Old.mp3", 1000);
        fake.put(52, 3, "Mine.mp3", 1000);
        let list = mtp::list_file(&fake.env, "000EXAMPLE", "Calm");
        fs::create_dir_all(list.parent().unwrap()).unwrap();
        let made = crate::mirror::Made { source: size, bitrate: 0, size };
        let old = crate::mirror::Made { source: 1000, bitrate: 0, size: 1000 };
        let ours = crate::mirror::Ours::from([
            (format!("{a}.mp3"), made),
            ("2029-01-01 Old.mp3".into(), old),
        ]);
        usb::save_list(&list, &ours).unwrap();
        w.known.fill(&key, "Calm", "feed:Calm", (size, 1));
        let go = |free: u64| {
            let watch = Watch {
                label: "W".into(),
                serial: "000EXAMPLE".into(),
                free: Some(free),
                total: None,
            };
            let target =
                Target { device: cfg.devices[0].clone(), at: At::Watch(watch), check: |_| true };
            let running = w.state.start(Task::Sync).unwrap();
            let sync = Sync { env: &fake.env, ..w.sync() };
            sync.to(&cfg, &[target], &mut Pages(vec![]), &running);
        };
        // Too full even without it: then it stays.
        go(100);
        assert_eq!(fake.names(3).len(), 3);
        // The room that it gives itself is just enough.
        go(19_999_000);
        assert_eq!(fake.names(3), ["Mine.mp3"]);
        assert_eq!(fake.names(9), ["2030-01-01 Calm - A.mp3"]);
        assert_eq!(w.known.folder_of(&key, "feed:Calm"), None);
    }
}
