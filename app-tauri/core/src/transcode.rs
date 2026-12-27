//! Make a file smaller, or into a kind the player can play. The download itself never changes.

use crate::config::ORIGINAL;
use crate::files::{extension, file_name, private_dir};
use crate::library::Index;
use crate::mirror::Wanted;
use crate::proc::{run, run_until};
use crate::tools::Env;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// Bitrate of a file in kbps, as ffmpeg prints it.
fn parse_rate(text: &str) -> Option<u32> {
    let (_, rest) = text.split_once("bitrate: ")?;
    rest.split_whitespace().next()?.parse().ok()
}

/// What ffmpeg says about a file. It only prints that and then stops: there is no output file.
fn look(env: &Env, file: &Path) -> Option<String> {
    let args = ["-hide_banner", "-nostdin", "-i", &file.to_string_lossy()];
    Some(run(&env.tool("ffmpeg")?, &args, Duration::from_secs(20)).err)
}

/// The bitrate, and does it have a cover?
pub fn rate_and_cover(env: &Env, file: &Path) -> Option<(u32, bool)> {
    let said = look(env, file)?;
    Some((parse_rate(&said)?, said.contains("attached pic")))
}

#[derive(Default)]
pub struct Rates(Mutex<HashMap<(PathBuf, u64), Option<u32>>>);

impl Rates {
    fn of(&self, env: &Env, file: &Path, size: u64) -> Option<u32> {
        let key = (file.to_path_buf(), size);
        if let Some(rate) = self.0.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return *rate;
        }
        let rate = look(env, file).and_then(|said| parse_rate(&said));
        self.0.lock().unwrap_or_else(|e| e.into_inner()).insert(key, rate);
        rate
    }
}

/// The bitrate for an MP3 of a file with this one. MP3 needs more than the other kinds to sound the
/// same, and a file of speech does not have to become three times as large.
fn as_mp3(rate: Option<u32>) -> u32 {
    match rate {
        Some(1..=96) => 128,
        Some(193..) => 256,
        _ => 192,
    }
}

/// How each file goes to the player. `plays`: the kinds of file it plays as they are; the others
/// become M4A, or MP3 when it does not play that.
/// Files that cannot be made playable are left out.
pub fn prepare(
    env: &Env,
    rates: &Rates,
    files: &[PathBuf],
    target: u32,
    plays: &[&str],
) -> Vec<Wanted> {
    let kind = if plays.contains(&"m4a") { "m4a" } else { "mp3" };
    let can_convert = env.tool("ffmpeg").is_some();
    let mut covered = HashMap::new();
    files
        .iter()
        .filter_map(|file| {
            let now = fs::metadata(file).ok()?.len();
            let name = file_name(file);
            let folder = file.parent()?;
            let before = covered
                .entry(folder.to_path_buf())
                .or_insert_with(|| Index::load(folder).covered)
                .get(&name)
                .filter(|c| c.now == now);
            let size = before.map_or(now, |c| c.size);
            let playable = plays.contains(&extension(&name).as_str());
            let mut wanted =
                Wanted { source: file.clone(), name, source_size: size, bitrate: 0, estimate: now };
            if playable && (target >= ORIGINAL || !can_convert) {
                return Some(wanted);
            }
            if !can_convert {
                return None;
            }
            let rate = before.map(|c| c.rate).or_else(|| rates.of(env, file, now));
            // Making a file again that is hardly larger costs quality and gains nothing.
            if playable && rate.is_some_and(|r| r * 100 <= target * 115) {
                return Some(wanted);
            }
            // Above 192 a file in another format gains size, not quality.
            let most = if kind == "mp3" { as_mp3(rate) } else { 192 };
            wanted.bitrate = if playable { target } else { target.min(most) };
            wanted.name =
                Path::new(&wanted.name).with_extension(kind).to_string_lossy().into_owned();
            if let Some(r) = rate.filter(|r| *r > 0) {
                wanted.estimate = size * u64::from(wanted.bitrate) / u64::from(r);
            }
            Some(wanted)
        })
        .collect()
}

/// A converted copy under the name it has on the player, in a folder of its own.
/// It is gone when the value goes away.
pub struct Ready {
    pub path: PathBuf,
    folder: Option<PathBuf>,
}

impl Drop for Ready {
    fn drop(&mut self) {
        if let Some(folder) = &self.folder {
            let _ = fs::remove_dir_all(folder);
        }
    }
}

pub fn make(env: &Env, wanted: &Wanted, cancelled: &dyn Fn() -> bool) -> Option<Ready> {
    if wanted.bitrate == 0 && file_name(&wanted.source) == wanted.name {
        return Some(Ready { path: wanted.source.clone(), folder: None });
    }
    let folder = env.data.join("converting");
    let _ = fs::remove_dir_all(&folder);
    private_dir(&folder).ok()?;
    let ready = Ready { path: folder.join(&wanted.name), folder: Some(folder) };
    if wanted.bitrate == 0 {
        // Another name only: a watch takes the name from the file that it gets.
        std::os::unix::fs::symlink(&wanted.source, &ready.path).ok()?;
        return Some(ready);
    }
    let ffmpeg = env.tool("ffmpeg")?;
    let rate = format!("{}k", wanted.bitrate);
    let (from, to) = (wanted.source.to_string_lossy(), ready.path.to_string_lossy());
    // With the cover that the song has. A kind of picture that does not fit goes, not the song.
    let cover = ["-map", "0:a:0", "-map", "0:disp:attached_pic?", "-c:v", "copy"];
    for pictures in [&cover[..], &["-vn"]] {
        let start = ["-hide_banner", "-nostdin", "-loglevel", "error", "-y", "-i", &from];
        // The older kind of ID3 tags: also simple players read those.
        let kind: &[&str] = if extension(&wanted.name) == "mp3" {
            &["-c:a", "libmp3lame", "-id3v2_version", "3", "-f", "mp3"]
        } else {
            &["-c:a", "aac", "-f", "ipod"]
        };
        let end = ["-map_metadata", "0", "-b:a", &rate, &to];
        let args = [&start[..], pictures, kind, &end].concat();
        let r = run_until(&ffmpeg, &args, Duration::from_secs(900), cancelled);
        let made = fs::metadata(&ready.path).map(|m| m.len()).unwrap_or(0);
        if r.ok && made > 0 {
            return Some(ready);
        }
        if cancelled() {
            break;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::is_executable;
    use std::os::unix::fs::PermissionsExt;

    /// A stand-in for ffmpeg: says a file has 256 kbps, and "converts" by writing "small".
    fn env(dir: &Path) -> Env {
        let bin = dir.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("ffmpeg");
        let script = "#!/bin/sh\nfor last; do :; done\ncase \"$*\" in\n\
            *-b:a*) printf small > \"$last\" ;;\n\
            *low*) echo '  Duration: 1, bitrate: 129 kb/s' >&2; exit 1 ;;\n\
            *) echo '  Duration: 1, bitrate: 256 kb/s' >&2; exit 1 ;;\nesac\n";
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(is_executable(&exe));
        Env { home: dir.into(), data: dir.join("data"), bins: vec![bin] }
    }

    #[test]
    fn only_what_gets_smaller_or_cannot_play_is_converted() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(dir.path());
        let file = |n: &str| {
            let p = dir.path().join(n);
            fs::write(&p, vec![0; 1000]).unwrap();
            p
        };
        let files = [file("high.m4a"), file("low.m4a"), file("other.opus")];
        let rates = Rates::default();
        let at = |target| {
            prepare(&env, &rates, &files, target, &["m4a"])
                .into_iter()
                .map(|w| (w.name, w.bitrate, w.estimate))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            at(128),
            [
                ("high.m4a".into(), 128, 500),
                ("low.m4a".into(), 0, 1000),
                ("other.m4a".into(), 128, 500)
            ]
        );
        assert_eq!(at(ORIGINAL)[0].1, 0);
        assert_eq!(at(ORIGINAL)[2].0, "other.m4a");
    }

    #[test]
    fn a_player_of_only_mp3_gets_mp3() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(dir.path());
        let files = ["high.m4a", "low.opus", "low.mp3"].map(|n| dir.path().join(n));
        files.iter().for_each(|f| fs::write(f, vec![0; 1000]).unwrap());
        let player = crate::config::Device { mp3: true, ..Default::default() };
        let at = |target| {
            prepare(&env, &Rates::default(), &files, target, player.plays())
                .into_iter()
                .map(|w| (w.name, w.bitrate))
                .collect::<Vec<_>>()
        };
        let all =
            |high, low| [("high.mp3".into(), high), ("low.mp3".into(), low), ("low.mp3".into(), 0)];
        assert_eq!(at(ORIGINAL), all(256, 192));
        assert_eq!(at(128), all(128, 128));
        assert_eq!((as_mp3(Some(64)), as_mp3(None)), (128, 192));
    }

    #[test]
    fn a_converted_copy_is_cleaned_up_and_the_download_stays() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(dir.path());
        let source = dir.path().join("a.m4a");
        fs::write(&source, "original").unwrap();
        let wanted =
            &prepare(&env, &Rates::default(), std::slice::from_ref(&source), 128, &["m4a"])[0];
        let ready = make(&env, wanted, &|| false).unwrap();
        let made = ready.path.clone();
        assert_eq!(fs::read_to_string(&made).unwrap(), "small");
        drop(ready);
        assert!(!made.exists());
        assert_eq!(fs::read_to_string(&source).unwrap(), "original");
    }
}
