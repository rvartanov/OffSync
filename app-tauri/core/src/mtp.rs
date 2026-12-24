//! Mirror a playlist to a watch. A Garmin watch is no disk but an MTP device; the tools of libmtp
//! talk to it. They take a folder by its number, not by its path.

use crate::files::{is_audio_name, private_dir};
use crate::i18n::Msg;
use crate::mirror::{adopt, claim, plan, shortage, unclaim, Made, Ours};
use crate::proc::{run, run_until};
use crate::tools::Env;
use crate::transcode::make;
use crate::usb::{forget, load_list, save_list, Job};
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What the watch plays.
pub const PLAYS: [&str; 4] = ["m4a", "mp3", "aac", "wav"];
const LOOK: Duration = Duration::from_secs(120);
const SEND: Duration = Duration::from_secs(900);

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Watch {
    pub label: String,
    pub serial: String,
    pub free: Option<u64>,
}

#[derive(Debug, PartialEq)]
pub struct Folder {
    pub id: u32,
    /// Lower case names from the top, for finding.
    pub path: Vec<String>,
}

#[derive(Debug, PartialEq, Default)]
pub struct File {
    pub id: u32,
    pub name: String,
    pub size: u64,
    pub parent: u32,
}

fn parse_watch(text: &str) -> Option<Watch> {
    let field = |name: &str| {
        text.lines()
            .find_map(|l| l.trim().strip_prefix(name))
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let serial = field("Serial number:");
    let label = [field("Manufacturer:"), field("Model:")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    (serial.is_some() || !label.is_empty()).then(|| Watch {
        label,
        serial: serial.unwrap_or_default(),
        free: field("FreeSpaceInBytes:").and_then(|v| v.parse().ok()),
    })
}

/// Lines are the number, a tab, two spaces for each level, and the name.
fn parse_folders(text: &str) -> Vec<Folder> {
    let mut path: Vec<String> = Vec::new();
    text.lines()
        .filter_map(|line| {
            if line.starts_with("Storage: ") {
                path.clear();
            }
            let (id, rest) = line.split_once('\t')?;
            let id = id.parse().ok()?;
            let name = rest.trim_start_matches(' ');
            let level = (rest.len() - name.len()) / 2;
            path.truncate(level);
            path.push(name.to_lowercase());
            Some(Folder { id, path: path.clone() })
        })
        .collect()
}

fn parse_files(text: &str) -> Vec<File> {
    let mut files: Vec<File> = Vec::new();
    for line in text.lines() {
        if let Some(id) = line.strip_prefix("File ID: ") {
            files.push(File { id: id.trim().parse().unwrap_or(0), ..File::default() });
            continue;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        if let Some(v) = line.strip_prefix("   Filename: ") {
            file.name = v.into();
        } else if let Some(v) = line.strip_prefix("   File size ") {
            let size = v.split_whitespace().next().unwrap_or_default();
            file.size = size.parse().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("   Parent ID: ") {
            file.parent = v.trim().parse().unwrap_or(0);
        }
    }
    files.retain(|f| f.id != 0);
    files
}

/// The watch that is connected. `Err` when something is there but does not answer.
pub fn detect(env: &Env) -> Result<Option<Watch>, Msg> {
    let tool = env.tool("mtp-detect").ok_or_else(|| Msg::new("watch.no_tools"))?;
    let r = run(&tool, &[], LOOK);
    if let Some(watch) = parse_watch(&r.out) {
        return Ok(Some(watch));
    }
    let nothing = r.out.contains("No raw devices found") || r.err.contains("No raw devices found");
    if r.ok && nothing {
        Ok(None)
    } else {
        Err(Msg::new("watch.busy"))
    }
}

fn list_file(env: &Env, serial: &str, folder: &str) -> PathBuf {
    let id: String =
        serial.bytes().chain([0]).chain(folder.bytes()).map(|b| format!("{b:02x}")).collect();
    // A long name stays below the limit of a file name.
    let start = id.len().saturating_sub(200);
    env.data.join("watch").join(format!("{}.json", &id[start..]))
}

struct Tools {
    folders: PathBuf,
    files: PathBuf,
    send: PathBuf,
    delete: PathBuf,
    create: PathBuf,
}

fn tools(env: &Env) -> Option<Tools> {
    Some(Tools {
        folders: env.tool("mtp-folders")?,
        files: env.tool("mtp-files")?,
        send: env.tool("mtp-sendfile")?,
        delete: env.tool("mtp-delfile")?,
        create: env.tool("mtp-newfolder")?,
    })
}

fn new_id(text: &str, label: &str) -> Option<u32> {
    let (_, rest) = text.split_once(label)?;
    rest.split_whitespace().next()?.parse().ok().filter(|id| *id != 0)
}

impl Tools {
    fn send(&self, file: &Path, folder: u32, cancelled: &dyn Fn() -> bool) -> bool {
        // The tool also ends without an error when it did nothing, so look for the new number.
        let (file, folder) = (file.to_string_lossy(), folder.to_string());
        let r = run_until(&self.send, &[&file, &folder], SEND, cancelled);
        r.ok && new_id(&r.out, "New file ID:").is_some()
    }
    fn delete(&self, id: u32) -> bool {
        let r = run(&self.delete, &["-n", &id.to_string()], LOOK);
        r.ok && r.out.contains("Deleting") && !r.out.contains("Failed")
    }
}

/// `folder` is the name of the folder below the music folder of the watch.
pub fn mirror(job: &Job, watch: &Watch, folder: &str) -> bool {
    let state = job.state;
    let Some(tools) = tools(job.env) else {
        state.note(Msg::new("watch.no_tools"));
        return false;
    };
    if job.wanted.is_empty() {
        state.note(Msg::new("sync.nothing").with("name", job.name));
        return false;
    }
    let (folders, files) = (run(&tools.folders, &[], LOOK), run(&tools.files, &[], LOOK));
    // Without a complete list everything would be sent again. And the tools take the first device
    // they find, so make sure that it is the watch that was paired.
    let sound = |r: &crate::proc::Output| r.ok && r.out.trim_end().ends_with("OK.");
    let same_watch =
        watch.serial.is_empty() || files.out.contains(&format!("[SN:{}]", watch.serial));
    // With two devices the numbers of one could be used on the other.
    let one = files.out.matches("[SN:").count() == 1;
    if !sound(&folders) || !sound(&files) || !same_watch || !one {
        state.note(Msg::new("watch.busy"));
        return false;
    }
    let (folders, files) = (parse_folders(&folders.out), parse_files(&files.out));
    let at = |path: &[&str]| folders.iter().find(|f| f.path == path).map(|f| f.id);
    let Some(music) = at(&["garmin", "music"]).or_else(|| at(&["music"])) else {
        state.note(Msg::new("watch.no_music"));
        return false;
    };
    let base = folders.iter().find(|f| f.id == music).map(|f| &f.path);
    let mut wanted_path = base.cloned().unwrap_or_default();
    wanted_path.push(folder.to_lowercase());
    let mut target = folders.iter().find(|f| f.path == wanted_path).map(|f| f.id);

    let here: Vec<&File> = files.iter().filter(|f| Some(f.parent) == target).collect();
    let present: Vec<(String, u64)> =
        here.iter().filter(|f| is_audio_name(&f.name)).map(|f| (f.name.clone(), f.size)).collect();
    let list = list_file(job.env, &watch.serial, folder);
    let mut ours = load_list(&list).unwrap_or_else(|| adopt(&present, job.known));
    let plan = plan(job.wanted, &present, &ours, job.keep, job.certain);
    let shown = format!("{} / {folder}", watch.label);
    job.note_others(&shown, &plan);
    // Only when the watch tells how much room it has.
    let missing = watch.free.map(|f| shortage(&plan, f)).unwrap_or(0);
    if missing > 0 {
        job.too_little_room(missing);
        return false;
    }
    if job.preview {
        job.summary(&shown, plan.copy.len(), plan.remove.len(), plan.same);
        return true;
    }
    if target.is_none() {
        let r = run(&tools.create, &[folder, &music.to_string(), "0"], LOOK);
        target = new_id(&r.out, "New folder created with ID:");
    }
    let Some(target) = target else {
        state.note(Msg::new("watch.no_folder").with("name", folder));
        return false;
    };
    claim(&mut ours, &plan.copy);
    // Without a list OffSync would not know its own files next time.
    let kept = list.parent().map(private_dir).is_some_and(|r| r.is_ok())
        && save_list(&list, &ours).is_ok();
    if !kept {
        state.note(Msg::new("save.failed"));
        return false;
    }
    let delete = |name: &str| {
        here.iter()
            .filter(|f| crate::files::same_name_key(&f.name) == crate::files::same_name_key(name))
            .all(|f| tools.delete(f.id))
    };
    let (mut added, mut removed, mut failed, mut in_a_row) = (0, 0, 0, 0);
    for name in &plan.remove {
        if delete(name) {
            removed += 1;
            forget(&mut ours, name);
        } else {
            failed += 1;
        }
    }
    let _ = save_list(&list, &ours);
    let mut begun = HashSet::new();
    for (i, w) in plan.copy.iter().enumerate() {
        if job.running.cancelled() || in_a_row == 3 {
            break;
        }
        job.running.progress(
            Msg::new("sync.sending")
                .with("at", i + 1)
                .with("of", plan.copy.len())
                .with("file", &w.name),
        );
        let stop = || job.running.cancelled();
        let sent = make(job.env, w, &stop).and_then(|ready| {
            let size = fs::metadata(&ready.path).ok()?.len();
            // The source keeps its own name, so the watch gets the name as it was planned.
            // From here on the old file can be gone and half of the new one there.
            forget(&mut ours, &w.name);
            ours.insert(w.name.clone(), Made { source: 0, bitrate: 0, size: 0 });
            begun.insert(w.name.clone());
            save_list(&list, &ours).ok()?;
            (delete(&w.name) && tools.send(&ready.path, target, &stop)).then_some(size)
        });
        match sent {
            Some(size) => {
                added += 1;
                in_a_row = 0;
                forget(&mut ours, &w.name);
                ours.insert(
                    w.name.clone(),
                    Made { source: w.source_size, bitrate: w.bitrate, size },
                );
                // Each file takes long here, so the list is kept up to date.
                let _ = save_list(&list, &ours);
            }
            None if stop() => break,
            None => {
                failed += 1;
                in_a_row += 1;
                state.write(&format!("sending failed: {}", w.name));
            }
        }
    }
    let mut playlist_ok = true;
    if !job.running.cancelled() && in_a_row < 3 {
        playlist_ok = send_playlist(job, &tools, &files, (music, folder), (&list, &mut ours));
    }
    unclaim(&mut ours, &begun);
    playlist_ok &= save_list(&list, &ours).is_ok();
    job.summary(&shown, added, removed, plan.same);
    if failed > 0 || !playlist_ok {
        state.note(Msg::new("sync.failed").with("name", job.name).with("count", failed.max(1)));
    }
    if job.running.cancelled() {
        state.note(Msg::new("sync.stopped"));
    }
    failed == 0 && playlist_ok && !job.running.cancelled()
}

/// The playlist file next to the folder: the watch shows it as a playlist.
fn send_playlist(
    job: &Job,
    tools: &Tools,
    files: &[File],
    (music, folder): (u32, &str),
    (list, ours): (&Path, &mut Ours),
) -> bool {
    let name = format!("{folder}.m3u8");
    let mut seen = HashSet::new();
    let mut text = String::from("#EXTM3U\n");
    for w in job.wanted {
        if seen.insert(&w.name) {
            text.push_str(&format!("{folder}/{}\n", w.name));
        }
    }
    let old = files
        .iter()
        .filter(|f| f.parent == music && f.name.eq_ignore_ascii_case(&name))
        .collect::<Vec<_>>();
    let last = job.env.data.join("watch").join(&name);
    if !ours.contains_key(&name) {
        // The list can be new while an earlier sync already sent this file.
        let sent = fs::metadata(&last).map(|m| m.len()).ok();
        if old.iter().any(|f| Some(f.size) != sent) {
            job.state.note(Msg::new("sync.list_stays").with("file", &name));
            return true;
        }
        ours.insert(name.clone(), Made { source: 1, bitrate: 0, size: 1 });
        if save_list(list, ours).is_err() {
            return false;
        }
    }
    let unchanged = fs::read_to_string(&last).is_ok_and(|t| t == text);
    if unchanged && old.len() == 1 && old[0].size == text.len() as u64 {
        return true;
    }
    fs::write(&last, &text).is_ok()
        && old.iter().all(|f| tools.delete(f.id))
        && tools.send(&last, music, &|| false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::{audio_files, file_name};
    use crate::state::{State, Task};
    use crate::transcode::{prepare, Rates};
    use std::os::unix::fs::PermissionsExt;

    const FOLDERS: &str = "Attempting to connect device(s)\nmtp-folders: Successfully connected\n\
        Friendly name: Watch\nStorage: Internal\n1\tGARMIN\n2\t  Music\n3\t    Calm\n\
        4\t  Other\n5\t    Calm\n7\t    Run\n6\tPodcasts\nOK.\n";

    #[test]
    fn a_folder_is_found_by_its_place_and_not_only_by_its_name() {
        let f = parse_folders(FOLDERS);
        assert_eq!(f[2].path, ["garmin", "music", "calm"]);
        assert_eq!(f[4].path, ["garmin", "other", "calm"]);
        assert_eq!(f[6].path, ["podcasts"]);
    }

    #[test]
    fn a_watch_is_recognised() {
        let text = "Device 0 (VID=091e and PID=0000) is a Made up.\nDevice info:\n   \
            Manufacturer: Garmin\n   Model: Example\n   Serial number: 000EXAMPLE\n\
            Storage Devices:\n      FreeSpaceInBytes: 5000\n";
        assert_eq!(
            parse_watch(text).unwrap(),
            Watch { label: "Garmin Example".into(), serial: "000EXAMPLE".into(), free: Some(5000) }
        );
        assert_eq!(parse_watch("No raw devices found.\n"), None);
    }

    /// A watch made of shell scripts. Its content is a folder with one file per object:
    /// `<id>` holds "<parent>\n<name>\n<size>".
    struct FakeWatch {
        dir: tempfile::TempDir,
        env: Env,
        state: State,
    }

    impl FakeWatch {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().display().to_string();
            for d in ["bin", "watch", "rip"] {
                fs::create_dir(dir.path().join(d)).unwrap();
            }
            fs::write(dir.path().join("folders"), FOLDERS).unwrap();
            let files = "echo 'Listing File Information on Device with name: W [SN:000EXAMPLE]'\n\
                for f in \"$W\"/watch/*; do [ -f \"$f\" ] || continue\n\
                { read -r p; read -r n; read -r s; } < \"$f\"\n\
                printf 'File ID: %s\\n   Filename: %s\\n   File size %s (0x0) bytes\\n   Parent ID: %s\\n' \
                \"${f##*/}\" \"$n\" \"$s\" \"$p\"\ndone\necho OK.";
            let send = "id=$(( $(cat \"$W/next\" 2>/dev/null || echo 100) + 1 )); echo $id > \"$W/next\"\n\
                case $2 in ''|*[!0-9]*) echo 'Parent folder could not be found, skipping'; exit 0;; esac\n\
                printf '%s\\n%s\\n%s\\n' \"$2\" \"$(basename \"$1\")\" \"$(wc -c < \"$1\" | tr -d ' ')\" > \"$W/watch/$id\"\n\
                echo \"New file ID: $id\"";
            let newfolder = "[ \"$2\" = 2 ] || exit 1\n\
                sed -i.bak \"s/^4\\t/9\\t    $1\\n4\\t/\" \"$W/folders\"; echo 'New folder created with ID: 9'";
            for (name, body) in [
                ("mtp-folders", "cat \"$W/folders\""),
                ("mtp-files", files),
                ("mtp-sendfile", send),
                ("mtp-delfile", "echo \"Deleting $2\"; rm \"$W/watch/$2\" || echo Failed"),
                ("mtp-newfolder", newfolder),
            ] {
                let p = dir.path().join("bin").join(name);
                fs::write(&p, format!("#!/bin/sh\nW='{root}'\n{body}\n")).unwrap();
                fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
            }
            FakeWatch {
                env: Env {
                    home: dir.path().into(),
                    data: dir.path().join("data"),
                    bins: vec![dir.path().join("bin")],
                },
                state: State::new(dir.path().join("x.log")),
                dir,
            }
        }
        fn put(&self, id: u32, parent: u32, name: &str, size: u64) {
            fs::write(
                self.dir.path().join("watch").join(id.to_string()),
                format!("{parent}\n{name}\n{size}\n"),
            )
            .unwrap();
        }
        fn content(&self) -> Vec<(u32, String)> {
            let r = run(&self.env.tool("mtp-files").unwrap(), &[], LOOK);
            let mut c: Vec<_> =
                parse_files(&r.out).into_iter().map(|f| (f.parent, f.name)).collect();
            c.sort();
            c
        }
        fn sync(&self, names: &[&str], folder: &str, serial: &str) -> bool {
            let rip = self.dir.path().join("rip");
            let files: Vec<PathBuf> = names.iter().map(|n| rip.join(n)).collect();
            for f in &files {
                fs::write(f, "music").unwrap();
            }
            let known: Vec<String> = audio_files(&rip).iter().map(|p| file_name(p)).collect();
            let wanted = prepare(&self.env, &Rates::default(), &files, 256, &PLAYS);
            let running = self.state.start(Task::Sync).unwrap();
            let job = Job {
                env: &self.env,
                state: &self.state,
                running: &running,
                name: folder,
                wanted: &wanted,
                known: &known,
                keep: &[],
                certain: true,
                preview: false,
            };
            let watch = Watch { label: "Garmin Example".into(), serial: serial.into(), free: None };
            mirror(&job, &watch, folder)
        }
    }

    fn list(items: &[(u32, &str)]) -> Vec<(u32, String)> {
        items.iter().map(|(p, n)| (*p, n.to_string())).collect()
    }

    #[test]
    fn music_lands_in_the_right_folder_and_own_music_stays() {
        let w = FakeWatch::new();
        w.put(50, 3, "mine.mp3", 7);
        w.put(51, 5, "elsewhere.m4a", 7);
        assert!(w.sync(&["a.m4a", "b.m4a"], "Calm", "000EXAMPLE"));
        assert_eq!(
            w.content(),
            list(&[
                (2, "Calm.m3u8"),
                (3, "a.m4a"),
                (3, "b.m4a"),
                (3, "mine.mp3"),
                (5, "elsewhere.m4a")
            ])
        );
        assert!(w.sync(&["a.m4a"], "Calm", "000EXAMPLE"));
        assert_eq!(
            w.content(),
            list(&[(2, "Calm.m3u8"), (3, "a.m4a"), (3, "mine.mp3"), (5, "elsewhere.m4a")])
        );
        // Nothing changed: nothing is sent again.
        let before = fs::read_to_string(w.dir.path().join("next")).unwrap();
        assert!(w.sync(&["a.m4a"], "Calm", "000EXAMPLE"));
        assert_eq!(fs::read_to_string(w.dir.path().join("next")).unwrap(), before);
    }

    #[test]
    fn a_missing_folder_is_made_even_when_its_name_exists_elsewhere() {
        let w = FakeWatch::new();
        assert!(w.sync(&["a.m4a"], "Run", "000EXAMPLE"));
        assert_eq!(w.content(), list(&[(2, "Run.m3u8"), (9, "a.m4a")]));
    }

    #[test]
    fn another_watch_is_left_alone() {
        let w = FakeWatch::new();
        assert!(!w.sync(&["a.m4a"], "Calm", "OTHER"));
        assert!(w.content().is_empty());
        assert_eq!(w.state.keys(), ["watch.busy"]);
    }

    #[test]
    fn a_playlist_file_of_the_user_stays() {
        let w = FakeWatch::new();
        w.put(50, 2, "Calm.m3u8", 7);
        assert!(w.sync(&["a.m4a"], "Calm", "000EXAMPLE"));
        assert!(w.dir.path().join("watch/50").exists());
        assert_eq!(w.content(), list(&[(2, "Calm.m3u8"), (3, "a.m4a")]));
        assert!(w.state.keys().contains(&"sync.list_stays"));
    }

    #[test]
    fn without_a_list_the_playlist_file_of_an_earlier_sync_is_still_renewed() {
        let w = FakeWatch::new();
        assert!(w.sync(&["a.m4a"], "Calm", "000EXAMPLE"));
        fs::remove_file(list_file(&w.env, "000EXAMPLE", "Calm")).unwrap();
        assert!(w.sync(&["a.m4a", "b.m4a"], "Calm", "000EXAMPLE"));
        assert!(!w.state.keys().contains(&"sync.list_stays"));
    }

    #[test]
    fn a_send_that_fails_is_tried_again_and_replaces_the_half_file() {
        let w = FakeWatch::new();
        let tool = w.dir.path().join("bin/mtp-sendfile");
        let good = fs::read_to_string(&tool).unwrap();
        // Half a file arrives, and no number is shown.
        let half =
            good.replace("$(wc -c < \"$1\" | tr -d ' ')", "2").replace("echo \"New", "true \"New");
        assert_ne!(good, half);
        fs::write(&tool, half).unwrap();
        assert!(!w.sync(&["a.m4a"], "Calm", "000EXAMPLE"));
        fs::write(&tool, good).unwrap();
        assert!(w.sync(&["a.m4a"], "Calm", "000EXAMPLE"));
        let r = run(&w.env.tool("mtp-files").unwrap(), &[], LOOK);
        let sizes: Vec<u64> =
            parse_files(&r.out).iter().filter(|f| f.name == "a.m4a").map(|f| f.size).collect();
        assert_eq!(sizes, [5]);
    }

    #[test]
    fn with_two_devices_nothing_is_changed() {
        let w = FakeWatch::new();
        let tool = w.dir.path().join("bin/mtp-files");
        let text = fs::read_to_string(&tool).unwrap();
        fs::write(&tool, text.replace("echo OK.", "echo 'name: P [SN:PHONE]'; echo OK.")).unwrap();
        assert!(!w.sync(&["a.m4a"], "Calm", "000EXAMPLE"));
        assert!(w.content().is_empty());
    }
}
