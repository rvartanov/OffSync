//! Mirror a playlist to a folder on a player that shows up as a disk.

use crate::files::{audio_files, file_name, is_plain_name, same_name_key, write_private};
use crate::i18n::Msg;
use crate::mirror::{adopt, claim, plan, shortage, unclaim, Made, Ours, Plan, Wanted};
use crate::state::{Running, State};
use crate::tools::Env;
use crate::transcode::make;
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;

/// What a USB player plays as it is.
pub const PLAYS: [&str; 5] = ["m4a", "mp3", "aac", "flac", "wav"];
const LIST: &str = ".offsync.json";
const PART: &str = ".offsync-part";

/// What to mirror, the same for a disk and a watch.
pub struct Job<'a> {
    pub env: &'a Env,
    pub state: &'a State,
    pub running: &'a Running<'a>,
    /// Name of the playlist, for messages.
    pub name: &'a str,
    pub wanted: &'a [Wanted],
    /// Names in the download folder.
    pub known: &'a [String],
    /// Songs of the playlist without a download: names without extension.
    pub keep: &'a [String],
    /// False when the playlist is not certain; then nothing is removed.
    pub certain: bool,
    pub preview: bool,
}

impl Job<'_> {
    pub fn summary(&self, target: &str, added: usize, removed: usize, same: usize) {
        let key = if self.preview { Msg::new("sync.preview") } else { Msg::new("sync.done") };
        self.state.note(
            key.with("name", self.name)
                .with("target", target)
                .with("added", added)
                .with("removed", removed)
                .with("same", same),
        );
    }

    pub fn note_others(&self, target: &str, plan: &Plan) {
        for (key, count) in [("sync.others", plan.others), ("sync.in_the_way", plan.blocked)] {
            if count > 0 {
                self.state.note(Msg::new(key).with("target", target).with("count", count));
            }
        }
    }

    pub fn too_little_room(&self, missing: u64) {
        let mb = missing.div_ceil(1_000_000);
        self.state.note(Msg::new("sync.no_room").with("name", self.name).with("mb", mb));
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

/// `folder` is below the disk `volume`. Returns false when something could not be done.
pub fn mirror(job: &Job, volume: &Path, folder: &Path) -> bool {
    let target = folder.to_string_lossy();
    if job.wanted.is_empty() {
        job.state.note(Msg::new("sync.nothing").with("name", job.name));
        return false;
    }
    let dest = volume.join(folder);
    if !is_on_disk(volume, &dest) {
        job.state.note(Msg::new("sync.unreachable").with("name", job.name));
        return false;
    }
    let present: Vec<(String, u64)> = audio_files(&dest)
        .iter()
        .map(|p| (file_name(p), fs::metadata(p).map(|m| m.len()).unwrap_or(0)))
        .collect();
    let list = dest.join(LIST);
    let mut ours = load_list(&list).unwrap_or_else(|| adopt(&present, job.known));
    let plan = plan(job.wanted, &present, &ours, job.keep, job.certain);
    job.note_others(&target, &plan);
    let Ok(free) = free_bytes(volume) else {
        job.state.note(Msg::new("sync.unreachable").with("name", job.name));
        return false;
    };
    let missing = shortage(&plan, free);
    if missing > 0 {
        job.too_little_room(missing);
        return false;
    }
    if job.preview {
        job.summary(&target, plan.copy.len(), plan.remove.len(), plan.same);
        return true;
    }
    claim(&mut ours, &plan.copy);
    // Without a list on the player OffSync would not know its own files next time.
    if fs::create_dir_all(&dest).and_then(|()| save_list(&list, &ours)).is_err() {
        job.state.note(Msg::new("sync.unreachable").with("name", job.name));
        return false;
    }
    let _ = fs::remove_file(dest.join(PART));
    let mut removed = 0;
    for name in &plan.remove {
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
        job.running.progress(
            Msg::new("sync.copying")
                .with("at", i + 1)
                .with("of", plan.copy.len())
                .with("file", &w.name),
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
    if failed > 0 {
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
        fn sync(&self, files: &[PathBuf], certain: bool, preview: bool, folder: &str) -> bool {
            let running = self.state.start(Task::Sync).unwrap();
            let known: Vec<String> =
                audio_files(&self.dir.path().join("rip")).iter().map(|p| file_name(p)).collect();
            let wanted = prepare(&self.env, &Rates::default(), files, 256, &PLAYS);
            let job = Job {
                env: &self.env,
                state: &self.state,
                running: &running,
                name: "Calm",
                wanted: &wanted,
                known: &known,
                keep: &[],
                certain,
                preview,
            };
            mirror(&job, &self.dir.path().join("disk"), Path::new(folder))
        }
    }

    #[test]
    fn own_music_on_the_player_survives_every_sync() {
        let w = World::new();
        let (a, b) = (w.put("rip/a.m4a", "aa"), w.put("rip/b.m4a", "bb"));
        w.put("disk/Calm/mine.mp3", "own");
        assert!(w.sync(&[a.clone(), b.clone()], true, false, "Calm"));
        assert!(w.has("a.m4a") && w.has("b.m4a") && w.has("mine.mp3"));
        // b leaves the playlist and the download folder: only the list on the player knows it.
        fs::remove_file(b).unwrap();
        assert!(w.sync(&[a], true, false, "Calm"));
        assert!(w.has("a.m4a") && !w.has("b.m4a") && w.has("mine.mp3"));
        assert!(w.state.keys().contains(&"sync.others"));
        // Later put there by hand, with a name that OffSync wants to use: still not ours.
        w.put("disk/Calm/c.m4a", "another recording");
        let c = w.put("rip/c.m4a", "cc");
        assert!(w.sync(&[c], true, false, "Calm"));
        let kept = fs::read_to_string(w.dir.path().join("disk/Calm/c.m4a")).unwrap();
        assert_eq!(kept, "another recording");
        assert!(w.state.keys().contains(&"sync.in_the_way"));
    }

    #[test]
    fn an_uncertain_playlist_or_a_preview_removes_nothing() {
        let w = World::new();
        let (a, b) = (w.put("rip/a.m4a", "aa"), w.put("rip/b.m4a", "bb"));
        w.sync(&[a.clone(), b], true, false, "Calm");
        assert!(w.sync(std::slice::from_ref(&a), false, false, "Calm"));
        assert!(w.sync(std::slice::from_ref(&a), true, true, "Calm"));
        assert!(w.has("b.m4a"));
        assert!(!w.sync(&[], true, false, "Calm"));
        assert!(w.has("a.m4a") && w.has("b.m4a"));
    }

    #[test]
    fn a_folder_that_links_elsewhere_is_refused() {
        let w = World::new();
        let a = w.put("rip/a.m4a", "aa");
        let outside = w.dir.path().join("outside");
        fs::create_dir(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, w.dir.path().join("disk/Link")).unwrap();
        assert!(!w.sync(std::slice::from_ref(&a), true, false, "Link"));
        assert!(!w.sync(&[a], true, false, "Link/New/Deeper"));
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
}
