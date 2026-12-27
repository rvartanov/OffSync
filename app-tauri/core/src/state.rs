//! What is going on now. Messages keep their key, so the window can show them in its language.

use crate::config::{Config, Device, Rule, FEED};
use crate::i18n::Msg;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Task {
    /// Songs of playlists.
    Download,
    /// Episodes of podcasts, beside the songs.
    Podcast,
    Sync,
    /// Between music services.
    Link,
}

#[derive(Default)]
struct Job {
    running: bool,
    /// Started by OffSync itself.
    automatic: bool,
    cancel: bool,
    /// Stopped for a moment, to go on afterwards.
    again: bool,
    /// What it works on now, and whether only that has to end.
    part: Option<String>,
    skip: bool,
    progress: Option<Msg>,
    /// The devices that a sync still has to do. `None` while it looks which ones are there.
    devices: Option<Vec<String>>,
    /// A sync that takes along what comes in, and whether it has to make way for a whole one.
    follows: bool,
    enough: bool,
    row: Row,
}

/// What a job is busy with, and what waits.
#[derive(Default)]
struct Row {
    /// The rule it works on, and the ones after that.
    rule: Option<Turn>,
    after: Vec<Turn>,
    /// Songs of this rule: the ones it is busy with, the first ones that wait, and how many wait.
    now: Vec<String>,
    next: Vec<String>,
    waiting: usize,
}

/// A rule in a row.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Turn {
    pub id: String,
    pub device: String,
}

/// The page does not get more names of a row than this.
pub const SHOWN: usize = 100;

/// How the last sync of a device ended, and what it was about.
struct Synced {
    rules: Vec<Rule>,
    bitrate: u32,
    mp3: bool,
    ok: bool,
}

/// How far a connected device is.
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Stand {
    /// Nothing goes to it.
    Idle,
    Syncing,
    /// It is next, or a download can still bring something for it.
    Waiting,
    /// Not synced since it was connected, or since something changed.
    Behind,
    /// The last sync could not do everything.
    Problem,
    /// Everything is on it, so it can go.
    Done,
    /// The system still writes to it: the cable has to stay.
    Ejecting,
    /// It can be unplugged now.
    Ejected,
    /// Ejecting did not work, so the cable has to stay.
    Stuck,
}

/// So long the page says how the ejecting went. OffSync cannot see that the cable is out.
const EJECTED: Duration = Duration::from_secs(600);
/// Shorter: the device is still there, and can sync again.
const STUCK: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Shared {
    /// Parts of a job that have to wait, for example because their rule is being removed.
    held: Vec<(Task, String)>,
    download: Job,
    podcast: Job,
    sync: Job,
    link: Job,
    /// Rules between music services that the user wants to be brought up to date, in this order.
    links_asked: Vec<String>,
    /// How the last time of such a rule ended, and when.
    links_last: BTreeMap<String, (String, Msg)>,
    /// Per device how its ejecting goes, and since when.
    leaving: BTreeMap<String, (Stand, Instant)>,
    /// Folders that a download works in; their list of songs is for one at a time.
    folders: HashSet<PathBuf>,
    log: Vec<(String, Msg)>,
    /// Why a rule does not work now, by playlist and device. The device is empty when the reason is
    /// the playlist itself.
    broken: BTreeMap<(String, String), Msg>,
    synced: BTreeMap<String, Synced>,
    /// Since the last sync began there is something new.
    new: bool,
    /// Songs that could not be downloaded, by playlist and song.
    missed: BTreeMap<(String, String), Missed>,
    /// What came in during this download and can go to a device at once: playlist and file.
    came: Vec<Came>,
    /// The user stopped that, until this download is over.
    came_off: bool,
    /// How many songs went to a device that way since its last whole sync, and how many left, by playlist and
    /// device.
    brought: BTreeMap<(String, String), (usize, usize)>,
    /// Watches that the user is about to unplug: nothing goes there until they were gone.
    let_go: BTreeSet<String>,
    /// Devices that left before a sync that the user asked for was done, and whether they are really gone.
    /// Back again, they get the rest.
    owes: BTreeMap<String, bool>,
}

/// The playlist of a song that came in, and its file. For a podcast the file is empty: its episodes are
/// looked up together.
pub type Came = (String, PathBuf);

/// A song that did not come in, after several tries.
struct Missed {
    name: String,
    /// YouTube says that it does not have the song.
    gone: bool,
    at: Instant,
    /// The user wants another try now.
    asked: bool,
}

impl Shared {
    fn job(&mut self, task: Task) -> &mut Job {
        match task {
            Task::Download => &mut self.download,
            Task::Podcast => &mut self.podcast,
            Task::Sync => &mut self.sync,
            Task::Link => &mut self.link,
        }
    }
}

pub struct State {
    shared: Mutex<Shared>,
    /// Devices whose sync has to go on later, and whether the user asked for it.
    unfinished: Mutex<BTreeMap<String, bool>>,
    log_file: PathBuf,
}

#[derive(Serialize)]
pub struct JobView {
    pub running: bool,
    pub progress: String,
    /// The playlist or folder it is busy with.
    pub id: String,
    /// Songs: which device they go to, if any, how many are done and how many there are.
    pub device: String,
    pub done: usize,
    pub of: usize,
    /// The row: the rule of this moment with its songs, and the rules after that.
    pub rule: Option<Turn>,
    pub now: Vec<String>,
    pub next: Vec<String>,
    pub waiting: usize,
    pub after: Vec<Turn>,
}

#[derive(Serialize)]
pub struct Broken {
    pub id: String,
    pub device: String,
    pub why: String,
}

/// The songs of a playlist that did not come in.
#[derive(Serialize)]
pub struct MissedSongs {
    pub id: String,
    /// The user asked for another try, which did not end yet.
    pub asked: bool,
    pub songs: Vec<MissedSong>,
}

#[derive(Serialize)]
pub struct MissedSong {
    pub name: String,
    pub why: String,
}

#[derive(Serialize)]
pub struct View {
    pub broken: Vec<Broken>,
    pub missed: Vec<MissedSongs>,
    pub download: JobView,
    pub podcast: JobView,
    pub sync: JobView,
    pub link: JobView,
    /// Rules between music services that wait for their turn, and how the last time of a rule ended.
    pub links_asked: Vec<String>,
    pub links_last: BTreeMap<String, String>,
    pub log: Vec<String>,
}

const LOG_LIMIT: u64 = 1_000_000;

impl State {
    pub fn new(log_file: PathBuf) -> Self {
        State { shared: Mutex::default(), unfinished: Mutex::default(), log_file }
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn note(&self, msg: Msg) {
        let now = jiff::Zoned::now();
        self.write(&format!("{} {}", now.strftime("%Y-%m-%d %H:%M:%S"), msg.text("en")));
        let mut s = self.lock();
        s.log.push((now.strftime("%d-%m-%Y %H:%M").to_string(), msg));
        if s.log.len() > 300 {
            s.log.drain(..100);
        }
    }

    /// A line for the log file only.
    pub fn write(&self, line: &str) {
        if fs::metadata(&self.log_file).map(|m| m.len()).unwrap_or(0) > LOG_LIMIT {
            let _ = fs::rename(&self.log_file, self.log_file.with_extension("old.log"));
        }
        if let Some(parent) = self.log_file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let file = fs::OpenOptions::new().create(true).append(true).open(&self.log_file);
        if let Ok(mut f) = file {
            let _ = writeln!(f, "{}", line.replace(['\n', '\r'], " "));
        }
    }

    pub fn progress(&self, task: Task, msg: Msg) {
        self.lock().job(task).progress = Some(msg);
    }

    /// Start a task, unless it runs already. It ends when the returned value goes away.
    pub fn start(&self, task: Task) -> Option<Running<'_>> {
        let mut s = self.lock();
        let job = s.job(task);
        if job.running {
            return None;
        }
        *job = Job { running: true, ..Job::default() };
        Some(Running { state: self, task })
    }

    /// The same for what OffSync starts itself. Look at `paused` after this and not before: from here
    /// on `pause` stops it.
    pub fn start_automatic(&self, task: Task) -> Option<Running<'_>> {
        // What the user asks for goes first.
        if task == Task::Link && !self.lock().links_asked.is_empty() {
            return None;
        }
        let running = self.start(task)?;
        self.lock().job(task).automatic = true;
        Some(running)
    }

    /// Stop what OffSync started itself. What the user started goes on.
    pub fn pause(&self) {
        let mut s = self.lock();
        for task in [Task::Download, Task::Podcast, Task::Sync, Task::Link] {
            let job = s.job(task);
            job.cancel |= job.automatic;
        }
    }

    pub fn cancel(&self, task: Task) {
        let mut s = self.lock();
        if task == Task::Link {
            s.links_asked.clear();
        }
        let job = s.job(task);
        job.cancel = job.running;
    }

    /// The user wants this rule between music services to be brought up to date. False when it waits
    /// already. What OffSync does by itself makes way: it goes on later.
    pub fn ask_link(&self, id: &str) -> bool {
        let mut s = self.lock();
        if s.links_asked.iter().any(|l| l == id) {
            return false;
        }
        s.links_asked.push(id.into());
        true
    }

    /// Is it the turn of this rule? `None` when the user stopped it.
    pub fn link_turn(&self, id: &str) -> Option<bool> {
        let mut s = self.lock();
        let first = s.links_asked.iter().position(|l| l == id)? == 0;
        s.link.cancel |= s.link.running && s.link.automatic;
        Some(first && !s.link.running)
    }

    /// Begin with a rule that waits. `None` when something is busy, or the user stopped it meanwhile.
    pub fn start_link(&self, id: &str) -> Option<Running<'_>> {
        let mut s = self.lock();
        let at = s.links_asked.iter().position(|l| l == id)?;
        if s.link.running {
            return None;
        }
        s.links_asked.remove(at);
        s.link = Job { running: true, ..Job::default() };
        Some(Running { state: self, task: Task::Link })
    }

    /// This rule had its turn.
    pub fn link_had_turn(&self, id: &str) {
        self.lock().links_asked.retain(|l| l != id);
    }

    /// Does the user wait for a rule between music services?
    pub fn link_waits(&self) -> bool {
        !self.lock().links_asked.is_empty()
    }

    /// How it went with this rule. Nothing when it did not work: then the rule says why.
    pub fn link_ended(&self, id: &str, how: Option<Msg>) {
        let at = jiff::Zoned::now().strftime("%d-%m-%Y %H:%M").to_string();
        let mut s = self.lock();
        match how {
            Some(how) => _ = s.links_last.insert(id.into(), (at, how)),
            None => _ = s.links_last.remove(id),
        }
    }

    /// The user stops the sync. What still comes in then waits for the next one.
    pub fn stop_sync(&self) {
        self.cancel(Task::Sync);
        let mut s = self.lock();
        s.came.clear();
        s.came_off = s.download.running || s.podcast.running;
    }

    /// This song is on the computer now, so it can go to its devices.
    pub fn came(&self, playlist: &str, file: &Path) {
        let mut s = self.lock();
        if !s.came_off && (s.download.running || s.podcast.running) {
            s.came.push((playlist.into(), file.into()));
        }
    }

    /// Some of what came in since the last time. After the download there is nothing to be early with: then a
    /// whole sync brings everything.
    pub fn take_came(&self) -> Vec<Came> {
        // Not too many, so that another device does not wait long for its turn.
        const AT_ONCE: usize = 10;
        let mut s = self.lock();
        let some = s.came.len().min(AT_ONCE);
        s.came.drain(..some).collect()
    }

    /// Is there something for `take_came`?
    pub fn has_come(&self) -> bool {
        !self.lock().came.is_empty()
    }

    /// This sync takes along what comes in, to these devices.
    pub fn follows(&self, devices: Vec<String>) {
        let mut s = self.lock();
        (s.sync.devices, s.sync.follows) = (Some(devices), true);
    }

    /// A whole sync is needed: one that only takes along what comes in makes way for it. False when the
    /// sync of this moment is another one, or there is none.
    pub fn end_following(&self) -> bool {
        let mut s = self.lock();
        s.sync.enough = s.sync.follows;
        s.sync.follows
    }

    pub fn enough(&self) -> bool {
        self.lock().sync.enough
    }

    /// Count what went to a device while the download was still busy.
    pub fn brought(&self, (playlist, device): (&str, &str), added: usize, removed: usize) {
        let mut s = self.lock();
        let all = s.brought.entry((playlist.into(), device.into())).or_default();
        *all = (all.0 + added, all.1 + removed);
    }

    pub fn take_brought(&self, (playlist, device): (&str, &str)) -> (usize, usize) {
        self.lock().brought.remove(&(playlist.into(), device.into())).unwrap_or_default()
    }

    /// The devices whose sync goes on later because the user asked for it.
    pub fn asked(&self) -> BTreeSet<String> {
        let all = self.unfinished.lock().unwrap_or_else(|e| e.into_inner());
        all.iter().filter(|(_, asked)| **asked).map(|(d, _)| d.clone()).collect()
    }

    /// Leave this watch alone until it was unplugged, or until the user wants a sync.
    pub fn let_go(&self, device: &str) {
        self.unfinished.lock().unwrap_or_else(|e| e.into_inner()).remove(device);
        self.lock().let_go.insert(device.into());
    }

    /// The user wants a sync of this device, but something else is busy: it goes on after that.
    pub fn ask_sync(&self, device: &str) {
        self.lock().let_go.remove(device);
        self.sync_later(device, true);
    }

    /// Does the user still wait for a sync of this device?
    pub fn owed(&self, device: &str) -> bool {
        let mut s = self.lock();
        let sync = s.job(Task::Sync);
        let its = sync.devices.as_ref().is_none_or(|all| all.iter().any(|d| d == device));
        let busy = sync.running && !sync.automatic && its;
        drop(s);
        busy || self.asked().contains(device)
    }

    /// This device leaves before that sync is done.
    pub fn owe(&self, device: &str) {
        self.lock().owes.insert(device.into(), false);
    }

    pub fn is_let_go(&self, device: &str) -> bool {
        self.lock().let_go.contains(device)
    }

    /// Stop a job to do something else first. The job itself sees to it that it goes on later.
    pub fn interrupt(&self, task: Task) {
        let mut s = self.lock();
        let job = s.job(task);
        // Not when the user stopped it.
        job.again |= job.running && !job.cancel;
        job.cancel = job.running;
    }

    /// Keep a job from these parts of its work, as long as the caller keeps the answer. When it is
    /// busy with one of them, only that ends first. `None` when it takes too long.
    pub fn hold(&self, task: Task, parts: &[String], patience: Duration) -> Option<Held<'_>> {
        self.lock().held.extend(parts.iter().map(|p| (task, p.clone())));
        let held = Held { state: self, task, parts: parts.to_vec() };
        let begin = Instant::now();
        loop {
            let mut s = self.lock();
            let job = s.job(task);
            if !job.part.as_ref().is_some_and(|p| parts.contains(p)) {
                return Some(held);
            }
            job.skip = true;
            // Letting go of `held` needs the same lock.
            drop(s);
            if begin.elapsed() > patience {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Nothing runs, and no rule is being removed.
    pub fn idle(&self) -> bool {
        let mut s = self.lock();
        let tasks = [Task::Download, Task::Podcast, Task::Sync, Task::Link];
        s.held.is_empty() && !tasks.into_iter().any(|t| s.job(t).running)
    }

    pub fn running(&self, task: Task) -> bool {
        self.lock().job(task).running
    }

    /// Songs or episodes are being downloaded.
    pub fn downloading(&self) -> bool {
        let s = self.lock();
        s.download.running || s.podcast.running
    }

    /// Work in a folder of downloads without another download there. `None` when it has to `stop`.
    pub fn alone(&self, dir: &Path, stop: &dyn Fn() -> bool) -> Option<Alone<'_>> {
        let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        while !self.lock().folders.insert(dir.clone()) {
            if stop() {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Some(Alone { state: self, dir })
    }

    /// This device needs another sync once the download is done. False when that was known already.
    pub fn sync_again(&self, device: &str) -> bool {
        let asked = !self.lock().sync.automatic;
        self.sync_later(device, asked)
    }

    /// The same, with whether the user asked for the sync.
    pub fn sync_later(&self, device: &str, asked: bool) -> bool {
        let mut all = self.unfinished.lock().unwrap_or_else(|e| e.into_inner());
        let before = all.get(device).copied();
        all.insert(device.into(), asked || before == Some(true));
        before.is_none()
    }

    /// The devices to sync again now. None as long as a download is busy. While automatic sync is
    /// paused only what the user asked for.
    pub fn take_unfinished(&self, paused: bool) -> BTreeMap<String, bool> {
        if self.downloading() {
            return BTreeMap::new();
        }
        let all = std::mem::take(&mut *self.unfinished.lock().unwrap_or_else(|e| e.into_inner()));
        all.into_iter().filter(|(_, asked)| *asked || !paused).collect()
    }

    pub fn view(&self, lang: &str) -> View {
        let s = self.lock();
        let job = |j: &Job| {
            let value = |name: &str| {
                let args = j.progress.as_ref().map(|m| &m.args[..]).unwrap_or_default();
                args.iter().find(|(key, _)| *key == name).map(|(_, v)| v.clone())
            };
            let device = value("device").unwrap_or_default();
            let number = |name: &str| value(name).and_then(|v| v.parse::<usize>().ok());
            // A download says how much of the whole playlist is there, not only of this time.
            let (done, of) = match (number("have"), number("at")) {
                (Some(have), _) => (have, number("all")),
                (_, Some(at)) if !device.is_empty() => (at.saturating_sub(1), number("of")),
                _ => (number("n").unwrap_or(0), number("total")),
            };
            JobView {
                running: j.running,
                progress: j.progress.as_ref().map(|m| m.text(lang)).unwrap_or_default(),
                id: value("id").unwrap_or_default(),
                done,
                of: of.unwrap_or(0),
                device,
                rule: j.row.rule.clone(),
                now: j.row.now.clone(),
                next: j.row.next.clone(),
                waiting: j.row.waiting,
                after: j.row.after.clone(),
            }
        };
        let mut missed: Vec<MissedSongs> = vec![];
        for ((id, _), song) in &s.missed {
            if missed.last().is_none_or(|m| m.id != *id) {
                missed.push(MissedSongs { id: id.clone(), asked: false, songs: vec![] });
            }
            if let Some(list) = missed.last_mut() {
                let why = Msg::new(match song.gone {
                    true if id.starts_with(FEED) => "missed.no_file",
                    true => "missed.gone",
                    false => "missed.failed",
                });
                list.asked |= song.asked;
                list.songs.push(MissedSong { name: song.name.clone(), why: why.text(lang) });
            }
        }
        missed.iter_mut().for_each(|m| m.songs.sort_by_key(|s| s.name.to_lowercase()));
        View {
            missed,
            broken: s
                .broken
                .iter()
                .map(|((id, device), why)| Broken {
                    id: id.clone(),
                    device: device.clone(),
                    why: why.text(lang),
                })
                .collect(),
            download: job(&s.download),
            podcast: job(&s.podcast),
            sync: job(&s.sync),
            link: job(&s.link),
            links_asked: s.links_asked.clone(),
            links_last: s
                .links_last
                .iter()
                .map(|(id, (at, m))| (id.clone(), format!("{at}  {}", m.text(lang))))
                .collect(),
            log: s.log.iter().map(|(t, m)| format!("{t}  {}", m.text(lang))).collect(),
        }
    }

    /// The last message that still holds. The log keeps the others: what they say was true then.
    pub fn latest(
        &self,
        cfg: &Config,
        connected: &dyn Fn(&Device) -> bool,
    ) -> Option<(String, Msg)> {
        let holds = |msg: &Msg| match msg.key {
            "sync.no_device" | "sync.all_off" | "sync.no_rule" => cfg.no_target() == Some(msg.key),
            "sync.paused" => cfg.paused,
            "sync.not_connected" => cfg
                .devices
                .iter()
                .any(|d| msg.args.iter().any(|(_, name)| name == d.shown()) && !connected(d)),
            _ => true,
        };
        self.lock().log.iter().rev().find(|(_, m)| holds(m)).cloned()
    }

    /// A sync begins with these devices.
    pub fn sync_begins(&self, devices: Vec<String>) {
        let mut s = self.lock();
        s.synced.retain(|key, _| !devices.contains(key));
        // About to be written to, so what was said about its cable no longer holds.
        s.leaving.retain(|key, (stand, _)| *stand == Stand::Ejecting || !devices.contains(key));
        s.let_go.retain(|key| !devices.contains(key));
        s.owes.retain(|key, _| !devices.contains(key));
        s.new = false;
        s.came_off &= s.sync.automatic;
        s.sync.devices = Some(devices);
    }

    /// Can something have come in for these rules that this sync did not see?
    pub fn more_came<'a>(&self, rules: impl Iterator<Item = &'a Rule>) -> bool {
        let mut s = self.lock();
        s.new || rules.filter_map(filled_by).any(|task| s.job(task).running)
    }

    /// A sync is done with this device. `ok`: whether everything went well; `None` when more follows.
    pub fn sync_ends(&self, cfg: &Config, device: &Device, ok: Option<bool>) {
        let key = device.key();
        let mut s = self.lock();
        if let Some(devices) = &mut s.sync.devices {
            devices.retain(|d| *d != key);
        }
        if let Some(ok) = ok {
            let rules = rules_of(cfg, &key).cloned().collect();
            s.synced.insert(key, Synced { rules, bitrate: device.bitrate, mp3: device.mp3, ok });
        }
    }

    /// There is something new on this computer, so no device has everything any more.
    pub fn something_new(&self) {
        let mut s = self.lock();
        s.synced.clear();
        s.new = true;
    }

    /// Only these devices are still connected.
    pub fn connected(&self, devices: &BTreeSet<String>) {
        let mut s = self.lock();
        s.synced.retain(|key, _| devices.contains(key));
        s.let_go.retain(|key| devices.contains(key));
        let mut back = vec![];
        s.owes.retain(|key, gone| {
            let here = devices.contains(key);
            if here && *gone {
                back.push(key.clone());
            }
            *gone |= !here;
            !(here && *gone)
        });
        drop(s);
        back.iter().for_each(|key| _ = self.sync_later(key, true));
    }

    /// Eject this device with `work`, and let the page say how that goes.
    pub fn ejecting<T, E>(
        &self,
        device: &str,
        work: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        let mark = |stand| self.lock().leaving.insert(device.into(), (stand, Instant::now()));
        mark(Stand::Ejecting);
        let done = work();
        mark(if done.is_ok() { Stand::Ejected } else { Stand::Stuck });
        done
    }

    /// This device was found by a look that began `then`: when it was ejected before, it is back.
    pub fn is_back(&self, device: &str, then: Instant) {
        let mut s = self.lock();
        // A watch stays to be seen until its cable is out.
        if !s.let_go.contains(device) {
            s.leaving
                .retain(|key, (stand, at)| key != device || *stand != Stand::Ejected || *at > then);
        }
    }

    /// Being ejected, or that just ended.
    pub fn leaving(&self, device: &str) -> Option<Stand> {
        let s = self.lock();
        let (stand, at) = s.leaving.get(device)?;
        let holds = match stand {
            Stand::Ejecting => true,
            Stand::Ejected => at.elapsed() < EJECTED || s.let_go.contains(device),
            _ => at.elapsed() < STUCK,
        };
        holds.then_some(*stand)
    }

    /// How far this connected device is. `soon`: a sync is about to begin.
    pub fn stand(&self, cfg: &Config, device: &Device, soon: bool) -> Stand {
        let key = device.key();
        if let Some(stand) = self.leaving(&key) {
            return stand;
        }
        let mut rules = rules_of(cfg, &key).peekable();
        if !device.enabled || rules.peek().is_none() {
            return Stand::Idle;
        }
        let rules: Vec<&Rule> = rules.collect();
        let later = self.unfinished.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&key);
        let mut s = self.lock();
        if s.sync.running && s.sync.devices.as_ref().is_none_or(|d| d.contains(&key)) {
            return Stand::Syncing;
        }
        let comes = rules.iter().filter_map(|r| filled_by(r)).any(|task| s.job(task).running);
        if later || soon || comes {
            return Stand::Waiting;
        }
        let broken = |r: &&Rule| {
            ["", &key].iter().any(|d| s.broken.contains_key(&(r.id.clone(), d.to_string())))
        };
        match s.synced.get(&key) {
            _ if rules.iter().any(broken) => Stand::Problem,
            Some(was)
                if (was.bitrate, was.mp3) == (device.bitrate, device.mp3)
                    && was.rules.iter().eq(rules) =>
            {
                if was.ok {
                    Stand::Done
                } else {
                    Stand::Problem
                }
            }
            _ => Stand::Behind,
        }
    }

    /// Returns true when this is news.
    pub fn set_broken(&self, playlist: &str, device: &str, why: Option<Msg>) -> bool {
        let mut s = self.lock();
        let key = (playlist.to_string(), device.to_string());
        let before = match &why {
            Some(why) => s.broken.insert(key, why.clone()),
            None => s.broken.remove(&key),
        };
        before != why
    }

    /// What holds for one rule on this device holds for these others too.
    pub fn share_broken<'a>(
        &self,
        playlist: &str,
        others: impl Iterator<Item = &'a str>,
        device: &str,
    ) {
        let key = (playlist.to_string(), device.to_string());
        let why = self.lock().broken.get(&key).cloned();
        others.for_each(|other| _ = self.set_broken(other, device, why.clone()));
    }

    /// The key of the message that says why.
    pub fn broken(&self, playlist: &str, device: &str) -> Option<&'static str> {
        let key = (playlist.to_string(), device.to_string());
        self.lock().broken.get(&key).map(|why| why.key)
    }

    /// One line for the icon of the app, and whether the user has to look at something.
    pub fn summary(&self, cfg: &Config, signed_in: bool) -> (Msg, bool) {
        let rules: Vec<_> = cfg.playlists.iter().filter(|r| r.enabled).collect();
        let links: Vec<_> = cfg.links.iter().filter(|l| l.enabled).collect();
        if !signed_in && (rules.iter().any(|r| r.is_playlist()) || !links.is_empty()) {
            return (Msg::new("yt.signed_out"), true);
        }
        let s = self.lock();
        let is_broken =
            |id: &str, device: &str| s.broken.contains_key(&(id.to_string(), device.to_string()));
        let broken = rules.iter().filter(|r| is_broken(&r.id, "") || is_broken(&r.id, &r.device));
        let links = links.iter().filter(|l| is_broken(&l.id, ""));
        match broken.count() + links.count() {
            0 if cfg.paused => (Msg::new("sync.paused"), false),
            0 if s.sync.running => (Msg::new("tray.syncing"), false),
            0 if s.download.running || s.podcast.running => (Msg::new("tray.downloading"), false),
            0 if s.link.running => (Msg::new("tray.linking"), false),
            0 => (Msg::new("app.ready"), false),
            count => (Msg::new("tray.broken").with("count", count), true),
        }
    }

    /// This song did not come in, also not after more tries. Returns true when this is news.
    pub fn missed(&self, playlist: &str, song: &str, name: &str, gone: bool) -> bool {
        let missed = Missed { name: name.into(), gone, at: Instant::now(), asked: false };
        self.lock().missed.insert((playlist.into(), song.into()), missed).is_none()
    }

    /// Of this playlist only these songs can still be missed.
    pub fn keep_missed(&self, playlist: &str, still: &dyn Fn(&str) -> bool) {
        self.lock().missed.retain(|(id, song), _| id != playlist || still(song));
    }

    /// OffSync leaves such a song alone for a while: longer when the other side does not have it.
    pub fn missed_lately(&self, playlist: &str, song: &str) -> bool {
        const HOUR: Duration = Duration::from_secs(3600);
        let key = (playlist.to_string(), song.to_string());
        self.lock()
            .missed
            .get(&key)
            .is_some_and(|m| !m.asked && m.at.elapsed() < if m.gone { 24 * HOUR } else { HOUR })
    }

    /// The user wants another try. False when there is nothing to try, or it was asked already.
    pub fn ask_missed(&self, playlist: &str) -> bool {
        let mut s = self.lock();
        let mut news = false;
        for (_, song) in s.missed.iter_mut().filter(|((id, _), _)| id == playlist) {
            news |= !std::mem::replace(&mut song.asked, true);
        }
        news
    }

    /// Is a try that the user asked for still to come? `end` drops the question.
    pub fn missed_asked(&self, playlist: &str, end: bool) -> bool {
        let mut s = self.lock();
        let mut asked = false;
        for (_, song) in s.missed.iter_mut().filter(|((id, _), _)| id == playlist) {
            asked |= song.asked;
            song.asked &= !end;
        }
        asked
    }

    /// The keys of the messages so far, for tests.
    pub fn keys(&self) -> Vec<&'static str> {
        self.lock().log.iter().map(|(_, m)| m.key).collect()
    }
}

/// The download that brings the music of a rule; none for a folder of the user.
fn filled_by(rule: &Rule) -> Option<Task> {
    (!rule.is_folder()).then_some(if rule.is_podcast() { Task::Podcast } else { Task::Download })
}

/// Lets go of the folder when it goes away.
pub struct Alone<'a> {
    state: &'a State,
    dir: PathBuf,
}

impl Drop for Alone<'_> {
    fn drop(&mut self) {
        self.state.lock().folders.remove(&self.dir);
    }
}

fn rules_of<'a>(cfg: &'a Config, device: &'a str) -> impl Iterator<Item = &'a Rule> {
    cfg.playlists.iter().filter(move |r| r.enabled && r.device == device)
}

pub struct Running<'a> {
    state: &'a State,
    task: Task,
}

impl Running<'_> {
    /// The job has to stop, or the part it is busy with.
    pub fn cancelled(&self) -> bool {
        let mut s = self.state.lock();
        let job = s.job(self.task);
        job.cancel || job.skip
    }
    /// Stopped by the user, so at once. Otherwise a step that is better not cut off can end first.
    pub fn at_once(&self) -> bool {
        let mut s = self.state.lock();
        let job = s.job(self.task);
        job.cancel && !job.again
    }
    /// Stopped for something else, after which it goes on.
    pub fn again(&self) -> bool {
        self.state.lock().job(self.task).again
    }
    /// Begin a part of the work. `None` when it is held, so that it has to be left out now.
    pub fn part(&self, name: &str) -> Option<Part<'_>> {
        let mut s = self.state.lock();
        if s.held.iter().any(|(task, part)| *task == self.task && part == name) {
            return None;
        }
        s.job(self.task).part = Some(name.into());
        Some(Part { state: self.state, task: self.task })
    }
    pub fn progress(&self, msg: Msg) {
        self.state.progress(self.task, msg);
    }
    /// It is the turn of this rule, and these come after it.
    pub fn turn<'r>(&self, rule: &Rule, after: impl Iterator<Item = &'r Rule>) {
        let turn = |r: &Rule| Turn { id: r.id.clone(), device: r.device.clone() };
        let after = after.map(turn).collect();
        let row = Row { rule: Some(turn(rule)), after, ..Row::default() };
        self.state.lock().job(self.task).row = row;
    }
    /// The songs of this rule that it is busy with, and the ones that wait.
    pub fn songs(&self, now: Vec<String>, waiting: impl ExactSizeIterator<Item = String>) {
        let count = waiting.len();
        let next = waiting.take(SHOWN).collect();
        let mut s = self.state.lock();
        let row = &mut s.job(self.task).row;
        (row.now, row.next, row.waiting) = (now, next, count);
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        let mut s = self.state.lock();
        *s.job(self.task) = Job::default();
        // A whole sync follows on a download, so nothing of it stays for the next one.
        if !s.download.running && !s.podcast.running {
            s.came.clear();
            s.came_off = false;
        }
    }
}

/// A job is busy with one part of its work.
pub struct Part<'a> {
    state: &'a State,
    task: Task,
}

impl Part<'_> {
    /// Only this part had to end.
    pub fn ended(&self) -> bool {
        self.state.lock().job(self.task).skip
    }
}

impl Drop for Part<'_> {
    fn drop(&mut self) {
        let mut s = self.state.lock();
        let job = s.job(self.task);
        (job.part, job.skip) = (None, false);
    }
}

/// A job leaves these parts of its work alone.
pub struct Held<'a> {
    state: &'a State,
    task: Task,
    parts: Vec<String>,
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        let mut s = self.state.lock();
        for part in &self.parts {
            if let Some(at) = s.held.iter().position(|h| h.0 == self.task && h.1 == *part) {
                s.held.remove(at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Rule;

    #[test]
    fn a_job_goes_on_after_something_else_unless_the_user_stopped_it() {
        let s = State::new(tempfile::tempdir().unwrap().path().join("x.log"));
        s.interrupt(Task::Sync);
        let sync = s.start(Task::Sync).unwrap();
        assert!(!sync.cancelled() && !sync.again());
        s.interrupt(Task::Sync);
        s.cancel(Task::Sync);
        assert!(sync.cancelled() && sync.again() && !sync.at_once());
        s.interrupt(Task::Sync);
        assert!(sync.again());
        drop(sync);
        let sync = s.start(Task::Sync).unwrap();
        s.cancel(Task::Sync);
        s.interrupt(Task::Sync);
        assert!(sync.at_once() && !sync.again());
        // While automatic sync is paused only what the user asked for goes on.
        s.sync_again("asked");
        drop(sync);
        let sync = s.start_automatic(Task::Sync).unwrap();
        s.sync_again("asked");
        s.sync_again("by itself");
        assert_eq!(s.take_unfinished(true).into_keys().collect::<Vec<_>>(), ["asked"]);
        // Held back: the job leaves only this part out.
        let held = s.hold(Task::Sync, &["a".into()], Duration::ZERO).unwrap();
        assert!(!s.idle());
        assert!(sync.part("a").is_none() && sync.part("b").is_some());
        drop(held);
        let part = sync.part("a");
        assert!(part.is_some() && s.hold(Task::Sync, &["a".into()], Duration::ZERO).is_none());
    }

    #[test]
    fn the_status_line_drops_what_is_no_longer_true() {
        let s = State::new(tempfile::tempdir().unwrap().path().join("x.log"));
        let player = Device { kind: "mass".into(), name: "PLAYER".into(), ..Device::default() };
        let mut cfg = Config::default();
        let latest = |cfg: &Config, on: bool| s.latest(cfg, &|_| on).map(|(_, m)| m.key);
        assert_eq!(latest(&cfg, false), None);
        s.note(Msg::new("sync.no_device"));
        assert_eq!(latest(&cfg, false), Some("sync.no_device"));
        cfg.devices.push(player.clone());
        assert_eq!(latest(&cfg, true), None);
        s.note(Msg::new("login.done"));
        s.note(Msg::new("sync.not_connected").with("name", "PLAYER"));
        assert_eq!(latest(&cfg, false), Some("sync.not_connected"));
        assert_eq!(latest(&cfg, true), Some("login.done"));
        s.note(Msg::new("sync.no_rule"));
        assert_eq!(latest(&cfg, true), Some("sync.no_rule"));
        cfg.playlists.push(Rule { device: player.key(), ..Rule::default() });
        assert_eq!(latest(&cfg, true), Some("login.done"));
        assert_eq!(s.keys().len(), 4);
    }

    #[test]
    fn the_icon_says_what_the_user_has_to_look_at() {
        let dir = tempfile::tempdir().unwrap();
        let state = State::new(dir.path().join("x.log"));
        let mut cfg = Config::default();
        let says = |cfg: &Config, signed_in| {
            let (msg, look) = state.summary(cfg, signed_in);
            (msg.key, look)
        };
        assert_eq!(says(&cfg, false), ("app.ready", false));
        cfg.playlists = vec![Rule { id: "PL-a".into(), device: "d1".into(), ..Rule::default() }];
        assert_eq!(says(&cfg, false), ("yt.signed_out", true));
        // Of a rule that is gone.
        state.set_broken("PL-old", "d1", Some(Msg::new("yt.empty")));
        cfg.paused = true;
        assert_eq!(says(&cfg, true), ("sync.paused", false));
        state.set_broken("PL-a", "d1", Some(Msg::new("sync.no_room")));
        assert_eq!(says(&cfg, true), ("tray.broken", true));
    }

    #[test]
    fn a_task_runs_once_and_ends_even_after_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let state = State::new(dir.path().join("x.log"));
        let first = state.start(Task::Sync).unwrap();
        assert!(state.start(Task::Sync).is_none());
        assert!(state.start(Task::Download).is_some());
        state.cancel(Task::Sync);
        assert!(first.cancelled());
        drop(first);
        let (by_user, automatic) =
            (state.start(Task::Download).unwrap(), state.start_automatic(Task::Sync).unwrap());
        state.pause();
        assert!(automatic.cancelled() && !by_user.cancelled());
        drop((by_user, automatic));
        let crashed = std::thread::scope(|s| {
            s.spawn(|| {
                let _job = state.start(Task::Sync).unwrap();
                panic!("made up");
            })
            .join()
        });
        assert!(crashed.is_err());
        assert!(!state.start(Task::Sync).unwrap().cancelled());
    }

    #[test]
    fn copying_to_a_device_can_be_followed() {
        let s = State::new(tempfile::tempdir().unwrap().path().join("x.log"));
        let running = s.start(Task::Sync).unwrap();
        running.progress(Msg::new("sync.reading").with("name", "Calm"));
        let sync = s.view("en").sync;
        assert_eq!((sync.device.as_str(), sync.done, sync.of), ("", 0, 0));
        let copying = Msg::new("sync.copying").with("at", 3).with("of", 12);
        running.progress(copying.with("file", "x").with("device", "mass:U-1"));
        let sync = s.view("en").sync;
        assert_eq!((sync.device.as_str(), sync.done, sync.of), ("mass:U-1", 2, 12));
        // A download counts the whole playlist.
        let load = s.start(Task::Download).unwrap();
        let msg = Msg::new("rip.progress").with("at", 1).with("of", 2).with("id", "PL-a");
        load.progress(msg.with("have", 8).with("all", 10));
        let load = s.view("en").download;
        assert_eq!((load.id.as_str(), load.done, load.of), ("PL-a", 8, 10));
    }

    #[test]
    fn a_row_says_what_is_busy_and_what_waits() {
        let s = State::new(PathBuf::from("/none/x.log"));
        let rule = |id: &str| Rule { id: id.into(), ..Rule::default() };
        let songs = s.start(Task::Download).unwrap();
        let podcasts = s.start(Task::Podcast).unwrap();
        songs.turn(&rule("PL-a"), [&rule("PL-b")].into_iter());
        songs.songs(vec!["One".into()], (0..SHOWN + 5).map(|n| n.to_string()));
        podcasts.turn(&rule("feed:1"), std::iter::empty());
        let view = s.view("en");
        let row = &view.download;
        assert_eq!(row.rule.as_ref().unwrap().id, "PL-a");
        assert_eq!((row.now.len(), row.next.len(), row.waiting), (1, SHOWN, SHOWN + 5));
        assert_eq!(row.after[0].id, "PL-b");
        assert_eq!(view.podcast.rule.unwrap().id, "feed:1");
        // The next rule begins with an empty row.
        songs.turn(&rule("PL-b"), std::iter::empty());
        assert!(s.view("en").download.now.is_empty());
        drop(songs);
        assert!(s.view("en").download.rule.is_none() && s.downloading());
    }

    #[test]
    fn a_folder_is_for_one_download_at_a_time() {
        let (s, dir) = (State::new(PathBuf::from("/none/x.log")), tempfile::tempdir().unwrap());
        let one = s.alone(dir.path(), &|| false).unwrap();
        assert!(s.alone(dir.path(), &|| true).is_none());
        drop(one);
        assert!(s.alone(dir.path(), &|| true).is_some());
    }

    #[test]
    fn a_device_says_when_its_cable_can_go() {
        let s = State::new(PathBuf::from("/none/x.log"));
        let (cfg, device) = (Config::default(), Device { uuid: "U-1".into(), ..Device::default() });
        let key = device.key();
        let stand = || s.stand(&cfg, &device, false);
        let before = Instant::now();
        assert_eq!(s.ejecting(&key, || Err::<(), Stand>(stand())), Err(Stand::Ejecting));
        assert_eq!(stand(), Stand::Stuck);
        assert!(s.ejecting(&key, || Ok::<_, ()>(())).is_ok());
        // A look that began before it was ejected can still have seen it.
        s.is_back(&key, before);
        assert_eq!(stand(), Stand::Ejected);
        s.is_back("mass:other", Instant::now());
        assert_eq!(stand(), Stand::Ejected);
        s.is_back(&key, Instant::now());
        assert_eq!(stand(), Stand::Idle);
        // Written to again, also when no look noticed that it was back.
        assert!(s.ejecting(&key, || Ok::<_, ()>(())).is_ok());
        s.sync_begins(vec![key.clone()]);
        assert_eq!(stand(), Stand::Idle);
    }
}
