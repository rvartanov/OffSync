//! Mirror a playlist to a folder on a player that shows up as a disk.

use crate::files::{
    audio_files, file_name, is_plain_name, remove_empty, same_name_key, write_private,
};
use crate::i18n::Msg;
use crate::mirror::{claim, plan, shortage, unclaim, Made, May, Ours, Plan, Wanted};
use crate::state::{Running, State};
use crate::tools::Env;
use crate::transcode::make;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// What a USB player plays as it is.
pub const PLAYS: [&str; 5] = ["m4a", "mp3", "aac", "flac", "wav"];
/// The list of versions that did not number their installs.
const OLDER_LIST: &str = ".offsync.json";
const PART: &str = ".offsync-part";
/// Here files wait for a moment while a folder is put in order.
const ASIDE: &str = ".offsync-order";

/// Which lists on a player are ours. After a clean install, those of the install before are not.
#[derive(Clone, Debug)]
pub struct Owner {
    pub install: String,
    /// Settings of a version with `OLDER_LIST` were taken over.
    pub older: bool,
}

impl Owner {
    pub fn list(&self, dest: &Path) -> PathBuf {
        dest.join(format!(".offsync-{}.json", self.install))
    }
    /// The list to read: the own one, or once that of the version before.
    fn list_to_read(&self, dest: &Path) -> PathBuf {
        let own = self.list(dest);
        if self.older && !own.exists() {
            return dest.join(OLDER_LIST);
        }
        own
    }
}

/// What to mirror, the same for a disk and a watch.
pub struct Job<'a> {
    pub env: &'a Env,
    pub state: &'a State,
    pub owner: &'a Owner,
    pub running: &'a Running<'a>,
    /// Playlist and device, for the reason when the rule is broken.
    pub rule: (&'a str, &'a str),
    /// Name of the playlist, for messages.
    pub name: &'a str,
    pub wanted: &'a [Wanted],
    /// Songs of the playlist without a download: names without extension.
    pub keep: &'a [String],
    pub may: May,
    /// OffSync filled this folder before. When it is gone, the user removed it.
    pub filled: bool,
    /// Set once the folder was read and compared.
    pub looked: Cell<bool>,
    /// Only what just came in, while the download goes on. A whole sync follows, so that one says what is
    /// wrong.
    pub early: bool,
}

impl Job<'_> {
    /// Say what is wrong. The whole sync says it once, not each time that a song comes in.
    pub fn note(&self, msg: Msg) {
        if !self.early {
            self.state.note(msg);
        }
    }

    pub fn summary(&self, target: &str, added: usize, removed: usize, same: usize) {
        if self.early {
            return self.state.brought(self.rule, added, removed);
        }
        // What went there before, during the download, is a part of it.
        let before = self.state.take_brought(self.rule);
        let (added, removed) = (added + before.0, removed + before.1);
        let same = same.saturating_sub(before.0);
        let key = Msg::new("sync.done");
        self.state.note(
            key.with("name", self.name)
                .with("target", target)
                .with("added", added)
                .with("removed", removed)
                .with("same", same),
        );
    }

    pub fn note_others(&self, target: &str, plan: &Plan) {
        if self.early {
            return;
        }
        for (key, count) in [
            ("sync.others", plan.others),
            ("sync.found", plan.found),
            ("sync.in_the_way", plan.blocked),
        ] {
            if count > 0 {
                self.state.note(Msg::new(key).with("target", target).with("count", count));
            }
        }
    }

    /// The folder disappeared: do not make it again, but leave the choice to the user.
    pub fn folder_gone(&self, target: &str) {
        if self.early {
            return;
        }
        let why = Msg::new("rule.folder_gone").with("folder", target);
        self.state.note(Msg::new("rule.broken").with("name", self.name));
        self.state.set_broken(self.rule.0, self.rule.1, Some(why));
    }

    pub fn too_little_room(&self, missing: u64) {
        if self.early {
            return;
        }
        let mb = missing.div_ceil(1_000_000);
        let why = Msg::new("sync.no_room").with("name", self.name).with("mb", mb);
        self.state.set_broken(self.rule.0, self.rule.1, Some(why.clone()));
        self.state.note(why);
    }
}

/// `None`: there is no list, or it cannot be read.
pub fn load_list(path: &Path) -> Option<Ours> {
    let mut ours: Ours = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    ours.retain(|name, _| is_plain_name(name));
    Some(ours)
}

pub fn save_list(path: &Path, ours: &Ours) -> io::Result<()> {
    let text = serde_json::to_string(ours).map_err(io::Error::other)?;
    write_private(path, text.as_bytes())
}

pub fn forget(ours: &mut Ours, name: &str) {
    let key = same_name_key(name);
    ours.retain(|n, _| same_name_key(n) != key);
}

fn free_bytes(path: &Path) -> io::Result<u64> {
    let s = rustix::fs::statvfs(path)?;
    Ok(s.f_bavail * s.f_frsize)
}

/// Only the content goes over. `fs::copy` would take macOS attributes along, which become extra
/// `._` files on a FAT disk that a player tries to play.
fn copy(from: &Path, dir: &Path, name: &str) -> io::Result<u64> {
    let part = dir.join(PART);
    let write = || {
        let mut out = fs::File::create(&part)?;
        let size = io::copy(&mut fs::File::open(from)?, &mut out)?;
        out.sync_all()?;
        drop(out);
        fs::rename(&part, dir.join(name))?;
        Ok(size)
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(&part);
    })
}

/// Does the folder, as far as it exists, really lie on the disk? A link could lead elsewhere.
fn is_on_disk(volume: &Path, dest: &Path) -> bool {
    let there = dest.ancestors().find(|p| p.symlink_metadata().is_ok());
    let real = |p: &Path| p.canonicalize().ok();
    match (there.and_then(real), real(volume)) {
        (Some(at), Some(volume)) => at.starts_with(volume),
        _ => false,
    }
}

fn present(dest: &Path) -> Vec<(String, u64)> {
    audio_files(dest)
        .iter()
        .map(|p| (file_name(p), fs::metadata(p).map(|m| m.len()).unwrap_or(0)))
        .collect()
}

/// Size of what OffSync put in a folder and is still there; `None` when it has no list there.
pub fn filled(owner: &Owner, volume: &Path, folder: &Path) -> Option<(u64, u32)> {
    let mine = there(owner, volume, folder)?;
    Some((mine.iter().map(|f| f.1).sum(), mine.len() as u32))
}

/// Name and size of what OffSync put in a folder and is still there.
pub fn there(owner: &Owner, volume: &Path, folder: &Path) -> Option<Vec<(String, u64)>> {
    let dest = volume.join(folder);
    let ours = load_list(&owner.list_to_read(&dest))?;
    let sizes: HashMap<String, u64> =
        ours.iter().map(|(name, made)| (same_name_key(name), made.size)).collect();
    let mut mine = present(&dest);
    mine.retain(|(name, size)| sizes.get(&same_name_key(name)) == Some(size));
    Some(mine)
}

/// The newest first: names of episodes begin with their day. Those without one come last.
pub fn newest_first(a: &str, b: &str) -> std::cmp::Ordering {
    has_day(b).cmp(&has_day(a)).then_with(|| b.cmp(a))
}

/// Does the name begin with a day, such as 2030-01-31?
pub fn has_day(name: &str) -> bool {
    let day = name.as_bytes().get(..10);
    day.is_some_and(|d| d[4] == b'-' && d[7] == b'-' && d[..4].iter().all(u8::is_ascii_digit))
}

/// Files that were left aside, when OffSync or the player stopped halfway.
fn bring_back(dest: &Path) {
    let aside = dest.join(ASIDE);
    if !aside.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return;
    }
    for (name, _) in present(&aside) {
        if dest.join(&name).symlink_metadata().is_err() {
            let _ = fs::rename(aside.join(&name), dest.join(&name));
        }
    }
    let _ = fs::remove_dir(&aside);
}

/// Put the episodes in order, the newest first. A player goes by the order in which files came, or by
/// their time, so they get both. They only change their place in the list of the folder: nothing is
/// copied again. Files that are not of OffSync stay as they are.
pub fn arrange(owner: &Owner, volume: &Path, folder: &Path) -> io::Result<()> {
    let dest = volume.join(folder);
    let mut names: Vec<String> = match there(owner, volume, folder) {
        Some(mine) if is_on_disk(volume, &dest) => mine.into_iter().map(|f| f.0).collect(),
        _ => return Ok(()),
    };
    names.sort_by(|a, b| newest_first(a, b));
    let time = |name: &String| dest.join(name).metadata()?.modified();
    let times = names.iter().map(time).collect::<io::Result<Vec<_>>>()?;
    if times.windows(2).all(|t| t[0] < t[1]) {
        return Ok(());
    }
    // Some disks keep a time in steps of two seconds.
    const STEP: Duration = Duration::from_secs(10);
    let mut at = SystemTime::now() - STEP * names.len() as u32;
    let aside = dest.join(ASIDE);
    let mut work = || {
        fs::create_dir(&aside)?;
        for name in &names {
            fs::rename(dest.join(name), aside.join(name))?;
        }
        for name in &names {
            fs::rename(aside.join(name), dest.join(name))?;
            fs::File::options().write(true).open(dest.join(name))?.set_modified(at)?;
            at += STEP;
        }
        Ok(())
    };
    let done = work();
    bring_back(&dest);
    done
}

/// Bring what OffSync put in one folder to another one on the same disk, under the names that `named`
/// gives. Nothing is copied, so it needs no room, and a file is always in one of the two folders. What
/// cannot go, because another file has its name there, stays where it is.
pub fn adopt(
    owner: &Owner,
    volume: &Path,
    (from, to): (&Path, &Path),
    named: &dyn Fn(&str) -> String,
) -> io::Result<()> {
    let (old, new) = (volume.join(from), volume.join(to));
    let mine = there(owner, volume, from).unwrap_or_default();
    if mine.is_empty() || !is_on_disk(volume, &old) || !is_on_disk(volume, &new) {
        return Ok(());
    }
    let mut left = load_list(&owner.list_to_read(&old)).unwrap_or_default();
    let mut ours = load_list(&owner.list_to_read(&new)).unwrap_or_default();
    fs::create_dir_all(&new)?;
    let mut go = vec![];
    for (name, _) in mine {
        let as_new = named(&name);
        let key = same_name_key(&name);
        let made = left.iter().find(|(n, _)| same_name_key(n) == key).map(|(_, m)| m.clone());
        if let (Some(made), true) = (made, new.join(&as_new).symlink_metadata().is_err()) {
            forget(&mut ours, &as_new);
            ours.insert(as_new.clone(), made);
            go.push((name, as_new));
        }
    }
    // First on the list: also when this stops halfway, OffSync knows what is its own.
    save_list(&owner.list(&new), &ours)?;
    for (name, as_new) in &go {
        fs::rename(old.join(name), new.join(as_new))?;
        forget(&mut left, name);
        let _ = fs::remove_file(old.join(format!("._{name}")));
    }
    save_list(&owner.list(&old), &left)
}

/// Remove what OffSync put in this folder, and nothing else; with `only`, just these names. Returns
/// how many files went, or `None` when something could not be removed.
pub fn clear(
    owner: &Owner,
    volume: &Path,
    folder: &Path,
    only: Option<&[String]>,
) -> Option<usize> {
    let dest = volume.join(folder);
    if !is_on_disk(volume, &dest) {
        return None;
    }
    bring_back(&dest);
    let list = owner.list_to_read(&dest);
    let Some(mut ours) = load_list(&list) else {
        // No folder, or nothing of OffSync in it. A list that cannot be read is another matter.
        return (!list.exists()).then_some(0);
    };
    let mut removed = 0;
    for (name, size) in present(&dest) {
        let key = same_name_key(&name);
        let asked = only.is_none_or(|names| names.iter().any(|n| same_name_key(n) == key));
        let mine =
            |(n, m): (&String, &Made)| same_name_key(n) == key && m.size > 0 && m.size == size;
        if !asked || !ours.iter().any(mine) {
            continue;
        }
        if fs::remove_file(dest.join(&name)).is_err() {
            let _ = save_list(&list, &ours);
            return None;
        }
        removed += 1;
        forget(&mut ours, &name);
        let _ = fs::remove_file(dest.join(format!("._{name}")));
    }
    let _ = fs::remove_file(dest.join(PART));
    if only.is_some() {
        save_list(&owner.list(&dest), &ours).ok()?;
        return Some(removed);
    }
    fs::remove_file(&list).ok()?;
    remove_empty(&dest);
    Some(removed)
}

/// `folder` is below the disk `volume`. Returns false when something could not be done.
pub fn mirror(job: &Job, volume: &Path, folder: &Path) -> bool {
    let target = folder.to_string_lossy();
    if job.wanted.is_empty() {
        job.note(Msg::new("sync.nothing").with("name", job.name));
        return false;
    }
    let dest = volume.join(folder);
    if !is_on_disk(volume, &dest) {
        job.note(Msg::new("sync.unreachable").with("name", job.name));
        return false;
    }
    if job.filled && !dest.is_dir() {
        job.folder_gone(&target);
        return false;
    }
    bring_back(&dest);
    let present = present(&dest);
    let list = job.owner.list(&dest);
    let mut ours = load_list(&job.owner.list_to_read(&dest)).unwrap_or_default();
    let plan = plan(job.wanted, &present, &ours, job.keep, job.may);
    job.looked.set(true);
    job.note_others(&target, &plan);
    let Ok(free) = free_bytes(volume) else {
        job.note(Msg::new("sync.unreachable").with("name", job.name));
        return false;
    };
    let missing = shortage(&plan, free);
    if missing > 0 {
        job.too_little_room(missing);
        return false;
    }
    if job.running.cancelled() {
        return false;
    }
    claim(&mut ours, &plan.copy);
    // Without a list on the player OffSync would not know its own files next time.
    if fs::create_dir_all(&dest).and_then(|()| save_list(&list, &ours)).is_err() {
        job.note(Msg::new("sync.unreachable").with("name", job.name));
        return false;
    }
    if job.owner.older {
        let _ = fs::remove_file(dest.join(OLDER_LIST));
    }
    let _ = fs::remove_file(dest.join(PART));
    let mut removed = 0;
    for name in &plan.remove {
        if job.running.cancelled() {
            break;
        }
        if fs::remove_file(dest.join(name)).is_ok() {
            removed += 1;
            forget(&mut ours, name);
            // The attributes file that macOS may have put next to it.
            let _ = fs::remove_file(dest.join(format!("._{name}")));
        }
    }
    let _ = save_list(&list, &ours);
    let (mut added, mut failed, mut in_a_row) = (0, 0, 0);
    for (i, w) in plan.copy.iter().enumerate() {
        if job.running.cancelled() {
            break;
        }
        let after = plan.copy[i + 1..].iter().map(|w| w.name.clone());
        job.running.songs(vec![w.name.clone()], after);
        job.running.progress(
            Msg::new("sync.copying")
                .with("at", i + 1)
                .with("of", plan.copy.len())
                .with("file", &w.name)
                .with("id", job.rule.0)
                .with("device", job.rule.1),
        );
        let done = make(job.env, w, &|| job.running.cancelled())
            .ok_or_else(|| io::Error::other("not converted"))
            .and_then(|ready| copy(&ready.path, &dest, &w.name));
        match done {
            Ok(size) => {
                added += 1;
                in_a_row = 0;
                forget(&mut ours, &w.name);
                ours.insert(
                    w.name.clone(),
                    Made { source: w.source_size, bitrate: w.bitrate, size },
                );
                for old in plan.replaces.get(&w.name).into_iter().flatten() {
                    if fs::remove_file(dest.join(old)).is_ok() {
                        forget(&mut ours, old);
                        let _ = fs::remove_file(dest.join(format!("._{old}")));
                    }
                }
                if added % 25 == 0 {
                    let _ = save_list(&list, &ours);
                }
            }
            Err(_) if job.running.cancelled() => break,
            Err(e) => {
                failed += 1;
                in_a_row += 1;
                job.state.write(&format!("copy failed: {}: {e}", w.name));
                if in_a_row == 3 {
                    break;
                }
            }
        }
    }
    unclaim(&mut ours, &HashSet::new());
    let saved = save_list(&list, &ours).is_ok();
    job.summary(&target, added, removed, plan.same);
    if failed > 0 && !job.early {
        job.state.note(Msg::new("sync.failed").with("name", job.name).with("count", failed));
    }
    if job.running.cancelled() {
        job.state.note(Msg::new("sync.stopped"));
    }
    failed == 0 && saved && !job.running.cancelled()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Task;
    use crate::transcode::{prepare, Rates};
    use std::path::PathBuf;

    struct World {
        dir: tempfile::TempDir,
        env: Env,
        state: State,
        owner: Owner,
    }

    impl World {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            for d in ["rip", "disk/Calm"] {
                fs::create_dir_all(dir.path().join(d)).unwrap();
            }
            World {
                env: Env { home: dir.path().into(), data: dir.path().join("data"), bins: vec![] },
                state: State::new(dir.path().join("x.log")),
                owner: Owner { install: "one".into(), older: false },
                dir,
            }
        }
        fn put(&self, path: &str, text: &str) -> PathBuf {
            let p = self.dir.path().join(path);
            fs::write(&p, text).unwrap();
            p
        }
        fn has(&self, name: &str) -> bool {
            self.dir.path().join("disk/Calm").join(name).exists()
        }
        fn sync(&self, files: &[PathBuf], certain: bool, folder: &str) -> bool {
            let running = self.state.start(Task::Sync).unwrap();
            let wanted = prepare(&self.env, &Rates::default(), files, 320, &PLAYS);
            let job = Job {
                env: &self.env,
                state: &self.state,
                owner: &self.owner,
                running: &running,
                rule: ("PL-a", "d1"),
                name: "Calm",
                wanted: &wanted,
                keep: &[],
                may: May { remove: certain, convert: true },
                looked: Default::default(),
                filled: false,
                early: false,
            };
            mirror(&job, &self.dir.path().join("disk"), Path::new(folder))
        }
    }

    #[test]
    fn own_music_on_the_player_survives_every_sync() {
        let w = World::new();
        let (a, b) = (w.put("rip/a.m4a", "aa"), w.put("rip/b.m4a", "bb"));
        w.put("disk/Calm/mine.mp3", "own");
        assert!(w.sync(&[a.clone(), b.clone()], true, "Calm"));
        assert!(w.has("a.m4a") && w.has("b.m4a") && w.has("mine.mp3"));
        // b leaves the playlist and the download folder: only the list on the player knows it.
        fs::remove_file(b).unwrap();
        assert!(w.sync(&[a], true, "Calm"));
        assert!(w.has("a.m4a") && !w.has("b.m4a") && w.has("mine.mp3"));
        assert!(w.state.keys().contains(&"sync.others"));
        // Later put there by hand, with a name that OffSync wants to use: still not ours.
        w.put("disk/Calm/c.m4a", "another recording");
        let c = w.put("rip/c.m4a", "cc");
        assert!(w.sync(&[c], true, "Calm"));
        let kept = fs::read_to_string(w.dir.path().join("disk/Calm/c.m4a")).unwrap();
        assert_eq!(kept, "another recording");
        assert!(w.state.keys().contains(&"sync.in_the_way"));
    }

    #[test]
    fn an_uncertain_playlist_removes_nothing() {
        let w = World::new();
        let (a, b) = (w.put("rip/a.m4a", "aa"), w.put("rip/b.m4a", "bb"));
        w.sync(&[a.clone(), b], true, "Calm");
        assert!(w.sync(std::slice::from_ref(&a), false, "Calm"));
        assert!(w.has("b.m4a"));
        assert!(!w.sync(&[], true, "Calm"));
        assert!(w.has("a.m4a") && w.has("b.m4a"));
    }

    #[test]
    fn music_of_before_the_first_sync_stays_even_with_the_name_of_a_download() {
        let w = World::new();
        let (a, _left) = (w.put("rip/a.m4a", "aa"), w.put("rip/left.m4a", "ll"));
        w.put("disk/Calm/left.m4a", "ll");
        w.put("disk/Calm/a.m4a", "other");
        for _ in 0..2 {
            assert!(w.sync(std::slice::from_ref(&a), true, "Calm"));
        }
        assert!(w.has("left.m4a"));
        let kept = fs::read_to_string(w.dir.path().join("disk/Calm/a.m4a")).unwrap();
        assert_eq!(kept, "other");
    }

    #[test]
    fn after_a_clean_install_nothing_on_the_player_is_ours() {
        let mut w = World::new();
        let (a, b) = (w.put("rip/a.m4a", "aa"), w.put("rip/b.m4a", "bb"));
        let left = w.put("rip/left.m4a", "ll");
        assert!(w.sync(&[a.clone(), b.clone(), left], true, "Calm"));
        // A list of a version without numbers says nothing here either.
        let disk = w.dir.path().join("disk");
        fs::copy(disk.join("Calm/.offsync-one.json"), disk.join("Calm/.offsync.json")).unwrap();
        w.owner.install = "two".into();
        fs::write(&b, "another download").unwrap();
        assert!(w.sync(&[a.clone(), b.clone()], true, "Calm"));
        for key in ["sync.found", "sync.others", "sync.in_the_way"] {
            assert!(w.state.keys().contains(&key), "{key}");
        }
        for _ in 0..2 {
            assert!(w.sync(&[a.clone(), b.clone()], true, "Calm"));
        }
        assert_eq!(clear(&w.owner, &disk, Path::new("Calm"), None), Some(0));
        assert!(w.has("a.m4a") && w.has("left.m4a"));
        assert_eq!(fs::read_to_string(disk.join("Calm/b.m4a")).unwrap(), "bb");
    }

    #[test]
    fn after_an_update_the_list_of_the_version_before_is_taken_over() {
        let mut w = World::new();
        let (a, b) = (w.put("rip/a.m4a", "aa"), w.put("rip/b.m4a", "bb"));
        assert!(w.sync(&[a.clone(), b], true, "Calm"));
        let calm = w.dir.path().join("disk/Calm");
        fs::rename(calm.join(".offsync-one.json"), calm.join(".offsync.json")).unwrap();
        w.owner = Owner { install: "two".into(), older: true };
        assert!(w.sync(&[a], true, "Calm"));
        assert!(w.has("a.m4a") && !w.has("b.m4a"));
        assert!(!w.has(".offsync.json") && w.has(".offsync-two.json"));
    }

    #[test]
    fn clearing_a_folder_leaves_what_is_not_ours() {
        let w = World::new();
        let (a, b) = (w.put("rip/a.m4a", "aa"), w.put("rip/b.m4a", "bb"));
        w.put("disk/Calm/mine.mp3", "own");
        assert!(w.sync(&[a.clone(), b], true, "Calm"));
        w.put("disk/Calm/b.m4a", "replaced by hand");
        let disk = w.dir.path().join("disk");
        assert_eq!(filled(&w.owner, &disk, Path::new("Calm")), Some((2, 1)));
        assert_eq!(clear(&w.owner, &disk, Path::new("Calm"), None), Some(1));
        assert!(!w.has("a.m4a") && w.has("b.m4a") && w.has("mine.mp3"));
        // A second time there is no list, so nothing is ours.
        assert_eq!(clear(&w.owner, &disk, Path::new("Calm"), None), Some(0));
        assert!(w.has("b.m4a") && w.has("mine.mp3"));
        assert!(w.sync(&[a], true, "New"));
        assert_eq!(clear(&w.owner, &disk, Path::new("New"), None), Some(1));
        assert!(!disk.join("New").exists());
        w.put("disk/Calm/.offsync-one.json", "{broken");
        assert_eq!(clear(&w.owner, &disk, Path::new("Calm"), None), None);
        std::os::unix::fs::symlink(w.dir.path().join("rip"), disk.join("Link")).unwrap();
        assert_eq!(clear(&w.owner, &disk, Path::new("Link"), None), None);
    }

    #[test]
    fn a_folder_that_links_elsewhere_is_refused() {
        let w = World::new();
        let a = w.put("rip/a.m4a", "aa");
        let outside = w.dir.path().join("outside");
        fs::create_dir(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, w.dir.path().join("disk/Link")).unwrap();
        assert!(!w.sync(std::slice::from_ref(&a), true, "Link"));
        assert!(!w.sync(&[a], true, "Link/New/Deeper"));
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    }

    #[test]
    fn a_list_that_names_a_path_is_not_followed() {
        let w = World::new();
        let list = w.put(
            "disk/Calm/.offsync.json",
            r#"{"../../rip/a.m4a":{"source":1,"bitrate":0,"size":1}}"#,
        );
        assert!(load_list(&list).unwrap().is_empty());
    }

    #[test]
    fn what_was_left_aside_halfway_comes_back() {
        let w = World::new();
        w.put("disk/Calm/a.mp3", "new");
        fs::create_dir(w.dir.path().join("disk/Calm").join(ASIDE)).unwrap();
        w.put(&format!("disk/Calm/{ASIDE}/a.mp3"), "old");
        w.put(&format!("disk/Calm/{ASIDE}/b.mp3"), "b");
        bring_back(&w.dir.path().join("disk/Calm"));
        assert!(w.has("a.mp3") && w.has("b.mp3"));
        // Nothing is replaced: what cannot go back stays where it is.
        assert!(w.dir.path().join("disk/Calm").join(ASIDE).join("a.mp3").exists());
    }

    #[test]
    fn what_was_left_aside_goes_too_when_the_folder_is_cleared() {
        let w = World::new();
        let (disk, folder) = (w.dir.path().join("disk"), Path::new("Calm"));
        let made = Made { source: 1, bitrate: 0, size: 3 };
        save_list(&w.owner.list(&disk.join(folder)), &Ours::from([("a.mp3".into(), made)]))
            .unwrap();
        fs::create_dir(disk.join(folder).join(ASIDE)).unwrap();
        w.put(&format!("disk/Calm/{ASIDE}/a.mp3"), "old");
        assert_eq!(clear(&w.owner, &disk, folder, None), Some(1));
        assert!(!disk.join(folder).exists());
    }

    #[test]
    fn the_newest_day_goes_first_and_no_day_last() {
        let mut names = ["Zero", "2030-01-02 B", "é", "2030-01-10 A", "2030"];
        names.sort_by(|a, b| newest_first(a, b));
        assert_eq!(names[..2], ["2030-01-10 A", "2030-01-02 B"]);
    }
}
