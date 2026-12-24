//! With the real programs of `scripts/fetch-deps.py`. Run: cargo test -p offsync-core -- --ignored

use offsync_core::mtp;
use offsync_core::proc::run;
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
