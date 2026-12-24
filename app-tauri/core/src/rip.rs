//! Download what is missing.

use crate::config::{Config, Rule, Store};
use crate::files::{file_name, same_name_key, sanitize};
use crate::i18n::Msg;
use crate::library::{is_song, match_existing, Index};
use crate::proc::run_until;
use crate::session::Session;
use crate::state::{Running, State, Task};
use crate::tools::Env;
use crate::ytm::{tracks, Browse, Track};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct Rip<'a> {
    pub env: &'a Env,
    pub state: &'a State,
    pub store: &'a Store,
    pub session: &'a Session,
    /// Between two downloads, to be easy on YouTube.
    pub pause: Duration,
}

fn part_name(track: &Track) -> String {
    format!(".download-{}", track.video_id)
}

fn remove_parts(dir: &Path, track: &Track) {
    let prefix = format!("{}.", part_name(track));
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = fs::remove_file(e.path());
        }
    }
}

impl Rip<'_> {
    fn download(
        &self,
        track: &Track,
        dir: &Path,
        cookies: &Path,
        running: &Running,
    ) -> Option<PathBuf> {
        let downloader = self.env.tool("yt-dlp")?;
        let part = part_name(track);
        let output = dir.join(format!("{part}.%(ext)s"));
        // `%` starts a field in this template, so one in the folder name is doubled.
        let output =
            format!("{}/{part}.%(ext)s", output.parent()?.to_string_lossy().replace('%', "%%"));
        let mut args: Vec<String> = [
            // Settings on this computer for the same program do not belong to this app.
            "--ignore-config",
            "--no-playlist",
            "--no-warnings",
            "--no-progress",
            "--socket-timeout",
            "30",
            "-f",
            "bestaudio[ext=m4a]/bestaudio",
            "--extract-audio",
            "--audio-format",
            "m4a",
            "--audio-quality",
            "256K",
            "--embed-metadata",
            "-o",
        ]
        .map(String::from)
        .to_vec();
        args.push(output);
        if let Some(deno) = self.env.tool("deno") {
            args.push("--js-runtimes".into());
            args.push(format!("deno:{}", deno.display()));
        }
        if let Some(ffmpeg) = self.env.tool("ffmpeg") {
            args.push("--ffmpeg-location".into());
            args.push(ffmpeg.to_string_lossy().into_owned());
        }
        args.push("--cookies".into());
        args.push(cookies.to_string_lossy().into_owned());
        args.push("--".into());
        args.push(format!("https://music.youtube.com/watch?v={}", track.video_id));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let r = run_until(&downloader, &args, Duration::from_secs(900), &|| running.cancelled());
        let made = dir.join(format!("{part}.m4a"));
        let last = dir.join(track.download_name());
        let done = r.ok && made.is_file() && !last.exists() && fs::rename(&made, &last).is_ok();
        remove_parts(dir, track);
        if !done && !running.cancelled() {
            let why = r.err.lines().last().unwrap_or("no file");
            self.state.write(&format!("download failed: {}: {why}", track.video_id));
        }
        done.then_some(last)
    }

    fn playlist(&self, cfg: &Config, rule: &Rule, web: &mut dyn Browse, running: &Running) -> bool {
        let name = &rule.name;
        let listed = match tracks(web, &rule.id) {
            Ok(t) => t,
            Err(why) => {
                self.state.note(
                    Msg::new("rip.skipped").with("name", name).with("why", why.text(&cfg.language)),
                );
                return false;
            }
        };
        let songs = listed.tracks;
        let dir = cfg.rule_dir(rule, &self.env.home);
        let Some(dir) = dir.filter(|d| fs::create_dir_all(d).is_ok()) else {
            self.state.note(Msg::new("rip.bad_folder").with("name", name));
            return false;
        };
        let mut index = Index::load(&dir);
        let found = match_existing(&songs, &dir, &index);
        for (id, path) in &found {
            index.files.insert(id.clone(), file_name(path));
        }
        let mut gone = index.update(&rule.id, &songs);
        // YouTube does not play these now, so they could not be downloaded again.
        let stays = |stem: &str| {
            listed.unplayable.iter().any(|t| {
                is_song(stem, t) || same_name_key(stem) == same_name_key(&sanitize(&t.display()))
            })
        };
        gone.retain(|n| !stays(&Path::new(n).file_stem().unwrap_or_default().to_string_lossy()));
        let mut removed = 0;
        if cfg.prune_rip {
            for file in &gone {
                removed += usize::from(fs::remove_file(dir.join(file)).is_ok());
                index.made.remove(file);
            }
        }
        if index.save(&dir).is_err() {
            self.state.note(Msg::new("rip.bad_folder").with("name", name));
            return false;
        }
        let missing: Vec<&Track> =
            songs.iter().filter(|t| !found.contains_key(&t.video_id)).collect();
        let (mut fresh, mut failed, mut present) = (0, 0, found.len());
        let lent = if missing.is_empty() { None } else { self.session.lend().ok() };
        for (i, track) in missing.iter().enumerate() {
            let Some(cookies) = lent.as_ref().map(|l| l.file.as_path()) else {
                failed = missing.len();
                break;
            };
            if running.cancelled() || !self.session.signed_in() {
                break;
            }
            running.progress(
                Msg::new("rip.progress")
                    .with("name", name)
                    .with("at", i + 1)
                    .with("of", missing.len())
                    .with("track", track.display()),
            );
            // Another song of this run can have the same artist and title.
            let same = dir.join(track.download_name());
            if same.is_file() {
                present += 1;
                index.files.insert(track.video_id.clone(), file_name(&same));
                let _ = index.save(&dir);
                continue;
            }
            match self.download(track, &dir, cookies, running) {
                Some(path) => {
                    fresh += 1;
                    index.files.insert(track.video_id.clone(), file_name(&path));
                    index.made.insert(file_name(&path));
                    let _ = index.save(&dir);
                }
                None if running.cancelled() => break,
                None => failed += 1,
            }
            std::thread::sleep(self.pause);
        }
        self.state.note(
            Msg::new("rip.done")
                .with("name", name)
                .with("new", fresh)
                .with("present", present)
                .with("removed", removed)
                .with("failed", failed),
        );
        true
    }

    /// Returns false when nothing was started.
    pub fn run(&self, web: &mut dyn Browse) -> bool {
        if !self.session.signed_in() {
            self.state.note(Msg::new("yt.signed_out"));
            return false;
        }
        let Some(running) = self.state.start(Task::Download) else {
            return false;
        };
        let cfg = self.store.load();
        let mut any = false;
        for rule in cfg.playlists.iter().filter(|r| r.enabled) {
            if running.cancelled() {
                break;
            }
            any |= self.playlist(&cfg, rule, web, &running);
        }
        if running.cancelled() {
            self.state.note(Msg::new("rip.stopped"));
        } else if any {
            // Read again: the window may have changed something meanwhile.
            let mut fresh = self.store.load();
            fresh.last_rip = jiff::Timestamp::now().as_second().to_string();
            let _ = self.store.save(&fresh);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{Cookie, MemoryStore};
    use crate::ytm::tests::{first, item, Pages};
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Arc;

    fn world(dir: &Path, prune: bool) -> (Env, State, Store, Session) {
        let bin = dir.join("bin");
        fs::create_dir_all(&bin).unwrap();
        // A stand-in for yt-dlp: writes the output file, unless the song is "video-fail".
        let script = format!(
            "#!/bin/sh\necho \"$@\" >> '{0}/calls'\nwhile [ $# -gt 0 ]; do case $1 in\n\
             -o) out=$2;; --cookies) cp \"$2\" '{0}/seen-cookies';; esac; url=$1; shift; done\n\
             case $url in *video-fail) printf x > \"$(echo \"$out\" | sed 's/%(ext)s/m4a.part/')\"; exit 1;; esac\n\
             printf music > \"$(echo \"$out\" | sed 's/%(ext)s/m4a/')\"\n",
            dir.display()
        );
        fs::write(bin.join("yt-dlp"), script).unwrap();
        fs::set_permissions(bin.join("yt-dlp"), fs::Permissions::from_mode(0o755)).unwrap();
        let env = Env { home: dir.into(), data: dir.join("data"), bins: vec![bin] };
        let store = Store { path: dir.join("config.json"), older: dir.join("none.json") };
        store
            .save(&Config {
                prune_rip: prune,
                playlists: vec![Rule {
                    name: "Calm".into(),
                    id: "PL-made-up".into(),
                    rip_dir: "Calm".into(),
                    ..Rule::default()
                }],
                ..Config::default()
            })
            .unwrap();
        let session = Session::new(Box::new(Arc::new(MemoryStore::default())), &env.data);
        session
            .replace(vec![Cookie {
                domain: "youtube.com".into(),
                path: "/".into(),
                name: "SAPISID".into(),
                value: "made-up".into(),
                secure: true,
            }])
            .unwrap();
        (env, State::new(dir.join("x.log")), store, session)
    }

    #[test]
    fn downloads_what_is_missing_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let (env, state, store, session) = world(dir.path(), true);
        let music = dir.path().join("Music/OffSync/Calm");
        fs::create_dir_all(&music).unwrap();
        fs::write(music.join("Band - Old.m4a"), "x").unwrap();
        fs::write(music.join("Band - Left.m4a"), "x").unwrap();
        for own in ["Own", "Band - Dead", "Band - Mine", "Somebody - I New"] {
            fs::write(music.join(format!("{own}.m4a")), "x").unwrap();
        }
        fs::write(
            music.join(".shokz-sync-index.json"),
            r#"{"files":{"video-left":"Band - Left.m4a","video-dead":"Band - Dead.m4a","video-mine":"Band - Mine.m4a"},
                "playlists":{"PL-made-up":["video-left","video-dead","video-mine"]},
                "made":["Band - Left.m4a","Band - Dead.m4a"]}"#,
        )
        .unwrap();
        let rip = Rip {
            env: &env,
            state: &state,
            store: &store,
            session: &session,
            pause: Duration::ZERO,
        };
        let page = first(vec![
            item("video-0001", "Old", "Band"),
            item("video-0002", "New/..", "Band"),
            item("video-0003", "New/..", "Band"),
            item("video-fail", "Broken", "Band"),
            item("", "Dead", "Band"),
        ]);
        assert!(rip.run(&mut Pages(vec![Ok(page)])));
        let mut names: Vec<String> = fs::read_dir(&music)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                ".shokz-sync-index.json",
                "Band - Dead.m4a",
                "Band - Mine.m4a",
                "Band - New-.m4a",
                "Band - Old.m4a",
                "Own.m4a",
                "Somebody - I New.m4a"
            ]
        );
        assert_eq!(state.keys(), ["rip.done"]);
        assert!(!store.load().last_rip.is_empty());
        let seen = fs::read_to_string(dir.path().join("seen-cookies")).unwrap();
        assert!(seen.contains("made-up"));
        assert!(!env.data.join("private-tmp/cookies").exists());
    }

    #[test]
    fn a_playlist_that_cannot_be_read_removes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (env, state, store, session) = world(dir.path(), true);
        let music = dir.path().join("Music/OffSync/Calm");
        fs::create_dir_all(&music).unwrap();
        fs::write(music.join("Band - Left.m4a"), "x").unwrap();
        fs::write(
            music.join(".shokz-sync-index.json"),
            r#"{"files":{"video-left":"Band - Left.m4a"},"playlists":{"PL-made-up":["video-left"]},
                "made":["Band - Left.m4a"]}"#,
        )
        .unwrap();
        let rip = Rip {
            env: &env,
            state: &state,
            store: &store,
            session: &session,
            pause: Duration::ZERO,
        };
        for answer in [Err(Msg::new("yt.offline")), Ok(first(vec![])), Ok(serde_json::json!({}))] {
            rip.run(&mut Pages(vec![answer]));
        }
        assert!(music.join("Band - Left.m4a").exists());
        assert!(store.load().last_rip.is_empty());
    }
}
