//! A rule whose source is a folder of the user. OffSync only reads it: nothing here writes.

use crate::config::{Config, Rule};
use crate::files::{extension, file_name, is_audio_name, same_name_key, sanitize};
use crate::mirror::Wanted;
use sha1::{Digest, Sha1};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Folders in folders, such as artist and album.
const DEEP: usize = 8;

/// All music in a folder and the folders below it. `None` when a part of it cannot be read: then it
/// is not certain that a song is gone. Links are not followed, and other disks that appear below it
/// are not a part of it: when such a disk is off, its songs would look gone.
pub fn songs(dir: &Path) -> Option<Vec<PathBuf>> {
    fn look(dir: &Path, disk: u64, deep: usize, found: &mut Vec<PathBuf>) -> Option<()> {
        for entry in fs::read_dir(dir).ok()? {
            let entry = entry.ok()?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let kind = entry.file_type().ok()?;
            if kind.is_dir() && !name.starts_with('.') {
                if deep == 0 {
                    return None;
                }
                if entry.metadata().ok()?.dev() == disk {
                    look(&entry.path(), disk, deep - 1, found)?;
                }
            } else if kind.is_file() && is_audio_name(&name) {
                found.push(entry.path());
            }
        }
        Some(())
    }
    let mut found = Vec::new();
    look(dir, fs::metadata(dir).ok()?.dev(), DEEP, &mut found)?;
    found.sort();
    Some(found)
}

/// Does one of the two folders lie in the other? Then a sync would read what it writes.
pub fn overlaps(source: &Path, device: &Path) -> bool {
    match (source.canonicalize(), device.canonicalize()) {
        (Ok(a), Ok(b)) => a.starts_with(&b) || b.starts_with(&a),
        _ => true,
    }
}

/// All songs go to one folder on the device. Songs with the same name get the name of their own
/// folder too, and then a mark of their own place. The name of a song never depends on how many
/// others there are before it: then it would get the file of another one.
pub fn name(wanted: &mut [Wanted]) {
    let mut stems: Vec<String> =
        wanted.iter().map(|w| sanitize(&stem(Path::new(&w.name)))).collect();
    let ways: [fn(&Path) -> String; 2] = [
        |source| {
            let folder = source.parent().map(file_name).unwrap_or_default();
            sanitize(&format!("{folder} - {}", stem(source)))
        },
        |source| {
            let mark = format!("{:x}", Sha1::digest(source.as_os_str().as_encoded_bytes()));
            format!("{} ({})", sanitize(&stem(source)), &mark[..8])
        },
    ];
    for way in ways {
        let mut times: HashMap<String, usize> = HashMap::new();
        stems.iter().for_each(|s| *times.entry(same_name_key(s)).or_default() += 1);
        for (stem, w) in stems.iter_mut().zip(wanted.iter()) {
            if times[&same_name_key(stem)] > 1 {
                *stem = way(&w.source);
            }
        }
    }
    for (stem, w) in stems.iter().zip(wanted.iter_mut()) {
        w.name = format!("{stem}.{}", extension(&w.name));
    }
}

fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// Size on the device, without opening each song: a folder can have thousands.
pub fn estimate(files: &[PathBuf], bitrate: u32, plays: &[&str]) -> u64 {
    let size = |f: &PathBuf| fs::metadata(f).map(|m| m.len()).unwrap_or(0);
    let kbps = |f: &PathBuf| match extension(&file_name(f)).as_str() {
        kind if plays.contains(&kind) => None,
        "wav" => Some(1411),
        "flac" => Some(900),
        "m4a" | "aac" => Some(160),
        _ => None,
    };
    let one = |f: &PathBuf| match kbps(f) {
        Some(rate) => size(f) * u64::from(bitrate.min(192)) / rate,
        None => size(f),
    };
    files.iter().map(one).sum()
}

/// What the folder of a rule holds now, as a number that changes with it.
pub fn state(cfg: &Config, rule: &Rule, home: &Path) -> Option<u64> {
    let files = songs(&cfg.rule_dir(rule, home)?)?;
    let mut all = DefaultHasher::new();
    for f in files {
        let about = fs::metadata(&f).ok()?;
        let since = about.modified().ok()?.duration_since(std::time::UNIX_EPOCH);
        (f, about.len(), since.unwrap_or(Duration::ZERO)).hash(&mut all);
    }
    Some(all.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, name).unwrap();
        path
    }

    #[test]
    fn music_in_folders_below_counts_and_links_do_not() {
        let dir = tempfile::tempdir().unwrap();
        let (inside, outside) = (dir.path().join("in"), dir.path().join("out"));
        let a = put(&inside, "Band/Album/1.mp3");
        let b = put(&inside, "b.flac");
        for other in [".hidden/x.mp3", "cover.jpg", "._b.flac"] {
            put(&inside, other);
        }
        put(&outside, "x.mp3");
        std::os::unix::fs::symlink(&outside, inside.join("link")).unwrap();
        assert_eq!(songs(&inside), Some(vec![a, b]));
        assert_eq!(songs(&dir.path().join("gone")), None);
    }

    #[test]
    fn songs_with_the_same_name_get_the_name_of_their_folder() {
        let one = |path: &str| Wanted {
            source: path.into(),
            name: file_name(Path::new(path)),
            source_size: 1,
            bitrate: 0,
            estimate: 1,
        };
        let mut all = [
            one("/m/A/01 Intro.mp3"),
            one("/m/B/01 intro.m4a"),
            one("/m/B/Why?.mp3"),
            one("/x/B/01 Intro.mp3"),
        ];
        name(&mut all);
        let names: Vec<_> = all.iter().map(|w| w.name.clone()).collect();
        assert_eq!([&names[0], &names[2]], ["A - 01 Intro.mp3", "Why-.mp3"]);
        assert!(names[1].starts_with("01 intro (") && names[3].starts_with("01 Intro ("));
        // One more song before them changes no name, and names that are hardly different stay apart.
        let mut more = [
            one("/a/B/01 Intro.mp3"),
            one("/m/A/01 Intro.mp3"),
            one("/m/B/01 intro.m4a"),
            one("/m/B/Why- (2).mp3"),
            one("/m/B/Why-.mp3"),
            one("/m/B/Why?.mp3"),
            one("/x/B/01 Intro.mp3"),
        ];
        name(&mut more);
        assert_eq!(
            [&more[1].name, &more[2].name, &more[6].name],
            [&names[0], &names[1], &names[3]]
        );
        let all: std::collections::HashSet<_> = more.iter().map(|w| &w.name).collect();
        assert_eq!(all.len(), more.len());
    }

    #[test]
    fn a_folder_on_the_device_itself_is_seen() {
        let dir = tempfile::tempdir().unwrap();
        let disk = dir.path().join("disk");
        put(&disk, "Calm/a.mp3");
        put(dir.path(), "music/a.mp3");
        assert!(overlaps(&disk.join("Calm"), &disk));
        assert!(overlaps(dir.path(), &disk));
        assert!(!overlaps(&dir.path().join("music"), &disk));
    }
}
