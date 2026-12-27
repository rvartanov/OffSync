//! Mirror a playlist to a watch. A Garmin watch is no disk but an MTP device; the tools of libmtp
//! talk to it. They take a folder by its number, not by its path.

use crate::device::watch_on_usb;
use crate::files::{is_audio_name, private_dir};
use crate::i18n::Msg;
use crate::mirror::{claim, plan, shortage, unclaim, Made, Ours};
use crate::proc::{run, run_until};
use crate::tools::Env;
use crate::transcode::make;
use crate::usb::{forget, load_list, save_list, Job};
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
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
    pub total: Option<u64>,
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
        total: field("MaxCapacity:").and_then(|v| v.parse().ok()),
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
    detect_unless(env, &|| false).unwrap_or(Ok(None))
}

/// The same, or nothing when `busy` says so. Only one look at a time: two of them would each find
/// the watch in use. A sync says that it runs before it looks, so a look never comes between.
pub fn detect_unless(env: &Env, busy: &dyn Fn() -> bool) -> Option<Result<Option<Watch>, Msg>> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    (!busy()).then(|| look(env, &watch_on_usb))
}

fn look(env: &Env, on_usb: &dyn Fn() -> bool) -> Result<Option<Watch>, Msg> {
    let tool = env.tool("mtp-detect").ok_or_else(|| Msg::new("watch.no_tools"))?;
    let r = run(&tool, &[], LOOK);
    if let Some(watch) = parse_watch(&r.out) {
        return Ok(Some(watch));
    }
    let nothing = r.out.contains("No raw devices found") || r.err.contains("No raw devices found");
    if r.ok && nothing {
        // A Garmin has two ways to talk over USB. In the other one it shows no files.
        if on_usb() {
            return Err(Msg::new("watch.not_mtp"));
        }
        Ok(None)
    } else {
        Err(Msg::new("watch.busy"))
    }
}

pub(crate) fn list_file(env: &Env, serial: &str, folder: &str) -> PathBuf {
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

/// What is on the watch, and where the music goes.
struct Content {
    files: Vec<File>,
    music: u32,
    /// The folder of the playlist, when it is there.
    target: Option<u32>,
}

impl Content {
    fn read(tools: &Tools, watch: &Watch, folder: &str) -> Result<Self, Msg> {
        let (folders, files) = (run(&tools.folders, &[], LOOK), run(&tools.files, &[], LOOK));
        // Without a complete list everything would be sent again. And the tools take the first device
        // they find, so make sure that it is the watch that was paired.
        let sound = |r: &crate::proc::Output| r.ok && r.out.trim_end().ends_with("OK.");
        let same_watch =
            watch.serial.is_empty() || files.out.contains(&format!("[SN:{}]", watch.serial));
        // With two devices the numbers of one could be used on the other.
        let one = files.out.matches("[SN:").count() == 1;
        if !sound(&folders) || !sound(&files) || !same_watch || !one {
            return Err(Msg::new("watch.busy"));
        }
        let (folders, files) = (parse_folders(&folders.out), parse_files(&files.out));
        let at = |path: &[&str]| folders.iter().find(|f| f.path == path);
        let music = at(&["garmin", "music"])
            .or_else(|| at(&["music"]))
            .ok_or_else(|| Msg::new("watch.no_music"))?;
        let mut path = music.path.clone();
        path.push(folder.to_lowercase());
        let target = folders.iter().find(|f| f.path == path).map(|f| f.id);
        Ok(Content { files, music: music.id, target })
    }
}

/// Size of what OffSync put in a folder; `None` when it has no list of it.
pub fn filled(env: &Env, serial: &str, folder: &str) -> Option<(u64, u32)> {
    let ours = load_list(&list_file(env, serial, folder))?;
    // Size 0: half of it can be there. The list of songs is in it too.
    let songs = ours.iter().filter(|(name, m)| is_audio_name(name) && m.size > 0).count();
    Some((ours.values().map(|m| m.size).sum(), songs as u32))
}

/// Name and size of the songs that OffSync put in a folder.
pub fn there(env: &Env, serial: &str, folder: &str) -> Option<Vec<(String, u64)>> {
    let ours = load_list(&list_file(env, serial, folder))?;
    let songs = ours.into_iter().filter(|(name, m)| is_audio_name(name) && m.size > 0);
    Some(songs.map(|(name, m)| (name, m.size)).collect())
}

/// Remove what OffSync put in this folder and its playlist file, and nothing else; with `only`, just
/// these songs. Returns how many songs went. The empty folder stays.
pub fn clear(
    env: &Env,
    watch: &Watch,
    folder: &str,
    only: Option<&[String]>,
) -> Result<usize, Msg> {
    let tools = tools(env).ok_or_else(|| Msg::new("watch.no_tools"))?;
    let list = list_file(env, &watch.serial, folder);
    let content = Content::read(&tools, watch, folder)?;
    let Some(mut ours) = load_list(&list) else {
        return if list.exists() { Err(Msg::new("rule.not_cleared")) } else { Ok(0) };
    };
    let name = format!("{folder}.m3u8");
    let last = env.data.join("watch").join(&name);
    let sent = fs::metadata(&last).map(|m| m.len()).ok();
    let mut removed = 0;
    for f in &content.files {
        let same = crate::files::same_name_key(&f.name);
        let own_song = Some(f.parent) == content.target
            && is_audio_name(&f.name)
            && only
                .is_none_or(|names| names.iter().any(|n| crate::files::same_name_key(n) == same))
            && ours.iter().any(|(n, m)| {
                crate::files::same_name_key(n) == same && m.size > 0 && m.size == f.size
            });
        let own_list = only.is_none()
            && f.parent == content.music
            && f.name.eq_ignore_ascii_case(&name)
            && ours.contains_key(&name)
            && Some(f.size) == sent;
        if !own_song && !own_list {
            continue;
        }
        if !tools.delete(f.id) {
            let _ = save_list(&list, &ours);
            return Err(Msg::new("rule.not_cleared"));
        }
        removed += usize::from(own_song);
        forget(&mut ours, &f.name);
    }
    if let Some(names) = only {
        // What the user already took off the watch is not there either.
        names.iter().for_each(|n| forget(&mut ours, n));
        save_list(&list, &ours).map_err(|_| Msg::new("rule.not_cleared"))?;
        return Ok(removed);
    }
    let _ = fs::remove_file(last);
    fs::remove_file(&list).map_err(|_| Msg::new("rule.not_cleared"))?;
    Ok(removed)
}

/// `folder` is the name of the folder below the music folder of the watch.
pub fn mirror(job: &Job, watch: &Watch, folder: &str) -> bool {
    let state = job.state;
    let Some(tools) = tools(job.env) else {
        job.note(Msg::new("watch.no_tools"));
        return false;
    };
    if job.wanted.is_empty() {
        job.note(Msg::new("sync.nothing").with("name", job.name));
        return false;
    }
    let content = match Content::read(&tools, watch, folder) {
        Ok(c) => c,
        Err(why) => {
            job.note(why);
            return false;
        }
    };
    let Content { files, music, mut target } = content;
    let shown = format!("{} / {folder}", watch.label);
    if job.filled && target.is_none() {
        job.folder_gone(&shown);
        return false;
    }

    let here: Vec<&File> = files.iter().filter(|f| Some(f.parent) == target).collect();
    let present: Vec<(String, u64)> =
        here.iter().filter(|f| is_audio_name(&f.name)).map(|f| (f.name.clone(), f.size)).collect();
    let list = list_file(job.env, &watch.serial, folder);
    let mut ours = load_list(&list).unwrap_or_default();
    let plan = plan(job.wanted, &present, &ours, job.keep, job.may);
    job.looked.set(true);
    job.note_others(&shown, &plan);
    // Only when the watch tells how much room it has.
    let missing = watch.free.map(|f| shortage(&plan, f)).unwrap_or(0);
    if missing > 0 {
        job.too_little_room(missing);
        return false;
    }
    if target.is_none() {
        let r = run(&tools.create, &[folder, &music.to_string(), "0"], LOOK);
        target = new_id(&r.out, "New folder created with ID:");
    }
    let Some(target) = target else {
        job.note(Msg::new("watch.no_folder").with("name", folder));
        return false;
    };
    if job.running.cancelled() {
        return false;
    }
    claim(&mut ours, &plan.copy);
    // Without a list OffSync would not know its own files next time.
    let kept = list.parent().map(private_dir).is_some_and(|r| r.is_ok())
        && save_list(&list, &ours).is_ok();
    if !kept {
        job.note(Msg::new("save.failed"));
        return false;
    }
    let delete = |name: &str| {
        here.iter()
            .filter(|f| crate::files::same_name_key(&f.name) == crate::files::same_name_key(name))
            .all(|f| tools.delete(f.id))
    };
    let (mut added, mut removed, mut failed, mut in_a_row) = (0, 0, 0, 0);
    for name in &plan.remove {
        if job.running.cancelled() {
            break;
        }
        if delete(name) {
            removed += 1;
            forget(&mut ours, name);
        } else {
            failed += 1;
        }
    }
    let _ = save_list(&list, &ours);
    let mut begun = HashSet::new();
    let mut came = vec![];
    for (i, w) in plan.copy.iter().enumerate() {
        if job.running.cancelled() || in_a_row == 3 {
            break;
        }
        let after = plan.copy[i + 1..].iter().map(|w| w.name.clone());
        job.running.songs(vec![w.name.clone()], after);
        job.running.progress(
            Msg::new("sync.sending")
                .with("at", i + 1)
                .with("of", plan.copy.len())
                .with("file", &w.name)
                .with("id", job.rule.0)
                .with("device", job.rule.1),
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
            let stop = || job.running.at_once();
            (delete(&w.name) && tools.send(&ready.path, target, &stop)).then_some(size)
        });
        match sent {
            Some(size) => {
                added += 1;
                in_a_row = 0;
                came.push(w.name.clone());
                forget(&mut ours, &w.name);
                ours.insert(
                    w.name.clone(),
                    Made { source: w.source_size, bitrate: w.bitrate, size },
                );
                for old in plan.replaces.get(&w.name).into_iter().flatten() {
                    if delete(old) {
                        forget(&mut ours, old);
                    }
                }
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
    // Also when it ends early on request, so that the watch shows what it has.
    if !job.running.at_once() && in_a_row < 3 {
        playlist_ok = send_playlist(
            job,
            &tools,
            &files,
            (music, folder),
            &present,
            (&list, &mut ours),
            &came,
        );
    }
    unclaim(&mut ours, &begun);
    playlist_ok &= save_list(&list, &ours).is_ok();
    job.summary(&shown, added, removed, plan.same);
    if (failed > 0 || !playlist_ok) && !job.early {
        state.note(Msg::new("sync.failed").with("name", job.name).with("count", failed.max(1)));
    }
    if job.running.cancelled() {
        state.note(Msg::new("sync.stopped"));
    }
    failed == 0 && playlist_ok && !job.running.cancelled()
}

fn same_name(a: &str, b: &str) -> bool {
    crate::files::same_name_key(a) == crate::files::same_name_key(b)
}

/// The playlist file next to the folder: the watch shows it as a playlist.
fn send_playlist(
    job: &Job,
    tools: &Tools,
    files: &[File],
    (music, folder): (u32, &str),
    present: &[(String, u64)],
    (list, ours): (&Path, &mut Ours),
    sent: &[String],
) -> bool {
    let name = format!("{folder}.m3u8");
    let last = job.env.data.join("watch").join(&name);
    let is_there = |file: &str| present.iter().any(|(n, _)| same_name(n, file));
    let mine = |file: &str| ours.iter().any(|(n, m)| m.size > 0 && same_name(n, file));
    let wants = |file: &str| job.wanted.iter().any(|w| same_name(&w.name, file));
    let mut listed: Vec<String> = vec![];
    if job.early || job.running.cancelled() {
        // Not everything is there yet: what the watch has by now, after what it had.
        let there = |file: &str| {
            let came = sent.iter().any(|n| same_name(n, file));
            came || is_there(file) && (mine(file) || wants(file))
        };
        let before = fs::read_to_string(&last).unwrap_or_default();
        let start = format!("{folder}/");
        listed.extend(before.lines().filter_map(|l| l.strip_prefix(&start)).map(String::from));
        listed.extend(job.wanted.iter().map(|w| w.name.clone()));
        listed.extend(present.iter().map(|(n, _)| n).filter(|n| mine(n)).cloned());
        listed.retain(|n| there(n));
    } else {
        listed.extend(job.wanted.iter().map(|w| w.name.clone()));
        // What stays although it is not on this computer now, or could not be made as another kind of
        // file, can still be played.
        let has =
            |file: &str| sent.iter().any(|n| same_name(n, file)) || is_there(file) && mine(file);
        let not_there = job.wanted.iter().filter(|w| !has(&w.name));
        let stems = not_there.map(|w| crate::files::same_stem_key(&w.name));
        let keep: HashSet<String> =
            job.keep.iter().map(|n| crate::files::same_name_key(n)).chain(stems).collect();
        for (file, _) in present {
            if mine(file) && !wants(file) && keep.contains(&crate::files::same_stem_key(file)) {
                listed.push(file.clone());
            }
        }
    }
    let mut seen = HashSet::new();
    listed.retain(|n| seen.insert(crate::files::same_name_key(n)));
    let lines: String = listed.iter().map(|n| format!("{folder}/{n}\n")).collect();
    let text = format!("#EXTM3U\n{lines}");
    let old = files
        .iter()
        .filter(|f| f.parent == music && f.name.eq_ignore_ascii_case(&name))
        .collect::<Vec<_>>();
    if !ours.contains_key(&name) {
        // The list can be new while an earlier sync already sent this file.
        let sent = fs::metadata(&last).map(|m| m.len()).ok();
        if old.iter().any(|f| Some(f.size) != sent) {
            if !job.early {
                job.state.note(Msg::new("sync.list_stays").with("file", &name));
            }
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
pub(crate) mod tests {
    use super::*;
    use crate::mirror::May;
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
            Storage Devices:\n      MaxCapacity: 9000\n      FreeSpaceInBytes: 5000\n";
        assert_eq!(
            parse_watch(text).unwrap(),
            Watch {
                label: "Garmin Example".into(),
                serial: "000EXAMPLE".into(),
                free: Some(5000),
                total: Some(9000)
            }
        );
        assert_eq!(parse_watch("No raw devices found.\n"), None);
    }

    #[test]
    fn a_garmin_that_shows_no_files_says_what_to_do() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let tool = dir.path().join("mtp-detect");
        fs::write(&tool, "#!/bin/sh\necho '   No raw devices found.'\n").unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        let env =
            Env { home: dir.path().into(), data: dir.path().into(), bins: vec![dir.path().into()] };
        assert_eq!(look(&env, &|| false), Ok(None));
        assert_eq!(look(&env, &|| true).unwrap_err().key, "watch.not_mtp");
    }

    /// A watch made of shell scripts. Its content is a folder with one file per object:
    /// `<id>` holds "<parent>\n<name>\n<size>".
    pub(crate) struct FakeWatch {
        dir: tempfile::TempDir,
        pub(crate) env: Env,
        state: State,
        owner: crate::usb::Owner,
    }

    impl FakeWatch {
        pub(crate) fn new() -> Self {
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
                owner: crate::usb::Owner { install: "one".into(), older: false },
                dir,
            }
        }
        /// The names in a folder of the watch.
        pub(crate) fn names(&self, folder: u32) -> Vec<String> {
            self.content().into_iter().filter(|c| c.0 == folder).map(|c| c.1).collect()
        }
        pub(crate) fn put(&self, id: u32, parent: u32, name: &str, size: u64) {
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
            self.sync_again(names, folder, serial, false)
        }
        fn sync_again(&self, names: &[&str], folder: &str, serial: &str, filled: bool) -> bool {
            self.bring(names, folder, serial, filled, false)
        }
        fn bring(
            &self,
            names: &[&str],
            folder: &str,
            serial: &str,
            filled: bool,
            early: bool,
        ) -> bool {
            self.carry(names, folder, serial, filled, (early, !early))
        }
        fn carry(
            &self,
            names: &[&str],
            folder: &str,
            serial: &str,
            filled: bool,
            (early, remove): (bool, bool),
        ) -> bool {
            let rip = self.dir.path().join("rip");
            let files: Vec<PathBuf> = names.iter().map(|n| rip.join(n)).collect();
            for f in &files {
                fs::write(f, "music").unwrap();
            }
            let wanted = prepare(&self.env, &Rates::default(), &files, 320, &PLAYS);
            let running = self.state.start(Task::Sync).unwrap();
            let job = Job {
                env: &self.env,
                state: &self.state,
                owner: &self.owner,
                running: &running,
                rule: ("PL-a", "d1"),
                name: folder,
                wanted: &wanted,
                keep: &[],
                may: May { remove, convert: true },
                looked: Default::default(),
                filled,
                early,
            };
            let watch =
                Watch { label: "Garmin Example".into(), serial: serial.into(), ..Watch::default() };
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
    fn a_song_as_another_kind_of_file_replaces_the_old_one_only_when_it_is_there() {
        let w = FakeWatch::new();
        w.put(50, 3, "mine.m4a", 7);
        assert!(w.sync(&["a.m4a", "b.m4a"], "Calm", "000EXAMPLE"));
        // The watch takes only the playlist.
        let send = w.env.tool("mtp-sendfile").unwrap();
        let works = fs::read_to_string(&send).unwrap();
        let only_list = "#!/bin/sh\ncase $1 in *.m3u8) ;; *) exit 1;; esac\n";
        fs::write(&send, works.replacen("#!/bin/sh\n", only_list, 1)).unwrap();
        assert!(!w.sync(&["a.mp3", "b.mp3"], "Calm", "000EXAMPLE"));
        assert_eq!(w.names(3), ["a.m4a", "b.m4a", "mine.m4a"]);
        let list = || fs::read_to_string(w.env.data.join("watch/Calm.m3u8")).unwrap();
        assert!(list().contains("Calm/a.m4a\n") && !list().contains("mine"));
        fs::write(&send, works).unwrap();
        // Not certain what the playlist holds: both stay, and the playlist has each song once.
        assert!(w.carry(&["a.mp3"], "Calm", "000EXAMPLE", false, (false, false)));
        assert_eq!(w.names(3), ["a.m4a", "a.mp3", "b.m4a", "mine.m4a"]);
        assert_eq!(list().matches("Calm/a.").count(), 1);
        assert!(w.sync(&["a.mp3", "b.mp3"], "Calm", "000EXAMPLE"));
        assert_eq!(w.names(3), ["a.mp3", "b.mp3", "mine.m4a"]);
        assert_eq!(list(), "#EXTM3U\nCalm/a.mp3\nCalm/b.mp3\n");
    }

    #[test]
    fn clearing_leaves_what_is_not_ours() {
        let w = FakeWatch::new();
        let watch = |serial: &str| Watch { serial: serial.into(), ..Watch::default() };
        w.put(50, 3, "mine.mp3", 7);
        w.put(51, 5, "a.m4a", 5);
        assert!(w.sync(&["a.m4a", "b.m4a"], "Calm", "000EXAMPLE"));
        assert!(clear(&w.env, &watch("OTHER"), "Calm", None).is_err());
        assert_eq!(w.content().len(), 5);
        assert_eq!(clear(&w.env, &watch("000EXAMPLE"), "Calm", None), Ok(2));
        assert_eq!(w.content(), list(&[(3, "mine.mp3"), (5, "a.m4a")]));
        assert_eq!(clear(&w.env, &watch("000EXAMPLE"), "Calm", None), Ok(0));
    }

    #[test]
    fn a_folder_that_was_filled_and_is_gone_is_not_made_again() {
        let w = FakeWatch::new();
        assert!(!w.sync_again(&["a.m4a"], "Run", "000EXAMPLE", true));
        assert!(w.content().is_empty());
        assert_eq!(w.state.view("en").broken[0].device, "d1");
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
    fn a_song_that_was_taken_off_the_watch_leaves_the_playlist_file() {
        let w = FakeWatch::new();
        assert!(w.sync(&["a.m4a", "b.m4a"], "Calm", "000EXAMPLE"));
        let gone = fs::read_dir(w.dir.path().join("watch")).unwrap().flatten();
        let gone = gone.map(|e| e.path()).find(|p| {
            fs::read_to_string(p).is_ok_and(|t| t.contains("a.m4a") && !t.contains("EXTM3U"))
        });
        fs::remove_file(gone.unwrap()).unwrap();
        assert!(w.bring(&["c.m4a"], "Calm", "000EXAMPLE", true, true));
        let text = fs::read_to_string(w.env.data.join("watch/Calm.m3u8")).unwrap();
        assert_eq!(text, "#EXTM3U\nCalm/b.m4a\nCalm/c.m4a\n");
    }

    #[test]
    fn a_song_that_goes_early_joins_the_playlist_file() {
        let w = FakeWatch::new();
        let text = || fs::read_to_string(w.env.data.join("watch/Calm.m3u8")).unwrap();
        assert!(w.sync(&["a.m4a", "b.m4a"], "Calm", "000EXAMPLE"));
        assert!(w.bring(&["c.m4a"], "Calm", "000EXAMPLE", true, true));
        assert_eq!(text(), "#EXTM3U\nCalm/a.m4a\nCalm/b.m4a\nCalm/c.m4a\n");
        assert_eq!(
            w.content(),
            list(&[(2, "Calm.m3u8"), (3, "a.m4a"), (3, "b.m4a"), (3, "c.m4a")])
        );
        // One line in the log, of the whole sync.
        let done = || w.state.keys().iter().filter(|k| **k == "sync.done").count();
        assert_eq!(done(), 1);
        assert!(w.sync_again(&["a.m4a", "c.m4a"], "Calm", "000EXAMPLE", true));
        assert_eq!((text().lines().count(), done()), (3, 2));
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
