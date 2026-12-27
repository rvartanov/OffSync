//! With the real programs of `scripts/fetch-deps.py`. Run: cargo test -p offsync-core -- --ignored

use offsync_core::mtp;
use offsync_core::proc::run;
use offsync_core::tags::{write, About};
use offsync_core::tools::Env;
use offsync_core::transcode::{make, prepare, Rates};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn env(dir: &Path) -> Env {
    let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
    Env {
        home: dir.into(),
        data: dir.join("data"),
        bins: vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../bin").join(arch)],
    }
}

#[test]
#[ignore = "needs the programs of fetch-deps.py"]
fn a_song_is_converted_to_a_smaller_file() {
    let dir = tempfile::tempdir().unwrap();
    let env = env(dir.path());
    let ffmpeg = env.tool("ffmpeg").unwrap();
    // A name as a title can be: with quotes, a leading dash, a percent sign and an accent.
    let source = dir.path().join("-Bänd - 100% \"it's\".opus");
    let path = source.to_string_lossy();
    let args = ["-f", "lavfi", "-i", "anoisesrc=d=20:c=pink", "-b:a", "160k", &path];
    let r = run(&ffmpeg, &args, Duration::from_secs(60));
    assert!(r.ok, "{}", r.err);
    let wanted = prepare(&env, &Rates::default(), std::slice::from_ref(&source), 96, &mtp::PLAYS);
    assert_eq!(wanted[0].name, "-Bänd - 100% \"it's\".m4a");
    let ready = make(&env, &wanted[0], &|| false).unwrap();
    let size = std::fs::metadata(&ready.path).unwrap().len();
    let ratio = size as f64 / wanted[0].estimate as f64;
    assert!(size < wanted[0].source_size && (0.7..1.3).contains(&ratio), "{ratio}");
}

#[test]
#[ignore = "needs the programs of fetch-deps.py"]
fn a_song_gets_its_details_and_cover_and_keeps_them_when_converted() {
    let dir = tempfile::tempdir().unwrap();
    let env = env(dir.path());
    let ffmpeg = env.tool("ffmpeg").unwrap();
    let limit = Duration::from_secs(60);
    let (song, image) = (dir.path().join("100% ’Song’.m4a"), dir.path().join("image.jpg"));
    let (path, picture) = (song.to_string_lossy(), image.to_string_lossy());
    let sound =
        ["-f", "lavfi", "-i", "anoisesrc=d=20", "-b:a", "200k", "-metadata", "title=T", &path];
    assert!(run(&ffmpeg, &sound, limit).ok);
    let draw =
        ["-f", "lavfi", "-i", "color=red:s=544x544", "-frames:v", "1", "-update", "1", &picture];
    assert!(run(&ffmpeg, &draw, limit).ok);
    let text = |s: &str| s.to_string();
    let about = About {
        album: text("A = \"B\""),
        album_artist: text("Various"),
        year: text("1998"),
        track: text("2"),
        cover: String::new(),
    };
    let says =
        |file: &Path| run(&ffmpeg, &["-hide_banner", "-i", &file.to_string_lossy()], limit).err;
    let work = dir.path().join(".work");
    let at = (song.as_path(), work.as_path());
    let drawn = std::fs::read(&image).unwrap();
    // Told to stop at the last moment, nothing changes.
    let before = std::fs::read(&song).unwrap();
    assert!(!write(&env, at, &about, Some(&drawn), &mut |_| false, &|| false));
    assert!(std::fs::read(&song).unwrap() == before);
    let mut told = 0;
    let mut ready = |now| {
        told = now;
        true
    };
    assert!(write(&env, at, &about, Some(&drawn), &mut ready, &|| false));
    assert_eq!(std::fs::metadata(&song).unwrap().len(), told);
    let has_all = |said: &str| {
        for part in ["A = \"B\"", "Various", "1998", ": 2", "544x544", "attached pic"] {
            assert!(said.contains(part), "{part}: {said}");
        }
        assert!(said.contains(": T\n"));
    };
    has_all(&says(&song));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    let wanted = prepare(&env, &Rates::default(), std::slice::from_ref(&song), 96, &mtp::PLAYS);
    has_all(&says(&make(&env, &wanted[0], &|| false).unwrap().path));
    // As MP3 too, for a player that plays nothing else.
    let wanted = prepare(&env, &Rates::default(), std::slice::from_ref(&song), 320, &["mp3"]);
    assert_eq!(wanted[0].name, "100% ’Song’.mp3");
    let ready = make(&env, &wanted[0], &|| false).unwrap();
    let said = says(&ready.path);
    has_all(&said);
    assert!(said.contains("Audio: mp3") && said.contains(&format!("{} kb/s", wanted[0].bitrate)));
    let start = std::fs::read(&ready.path).unwrap();
    assert_eq!(&start[..4], b"ID3\x03");
    let size = start.len() as f64 / wanted[0].estimate as f64;
    assert!((0.7..1.3).contains(&size), "{size}");
    // A picture that is none: the song stays as it was.
    let before = std::fs::read(&song).unwrap();
    assert!(!write(&env, at, &about, Some(b"nonsense"), &mut |_| true, &|| false));
    assert!(std::fs::read(&song).unwrap() == before);
}

#[test]
#[ignore = "needs the programs of fetch-deps.py"]
fn the_downloader_starts_and_the_watch_tools_answer() {
    let dir = tempfile::tempdir().unwrap();
    let env = env(dir.path());
    let r = run(
        &env.tool("yt-dlp").unwrap(),
        &["--ignore-config", "--version"],
        Duration::from_secs(60),
    );
    assert_eq!(r.out.trim(), offsync_core::tools::bundled_version("yt-dlp"));
    // No watch here: nothing found, or no USB at all. Never a made-up watch.
    assert!(!matches!(mtp::detect(&env), Ok(Some(_))));
}
