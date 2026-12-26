//! Download what is missing.

use crate::config::{Config, Rule, Store};
use crate::files::{audio_files, extension, file_name, normalize, same_name_key, sanitize};
use crate::i18n::Msg;
use crate::library::{is_song, match_existing, Covered, Index, LOOKS};
use crate::proc::run_until;
use crate::session::Session;
use crate::state::{Running, State, Task};
use crate::tags::{self, Albums};
use crate::tools::Env;
use crate::transcode::rate_and_cover;
use crate::ytm::{tracks, Browse, Track};
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub struct Rip<'a> {
    pub env: &'a Env,
    pub state: &'a State,
    pub store: &'a Store,
    pub session: &'a Session,
    /// Between two downloads, to be easy on YouTube.
    pub pause: Duration,
    /// Started by OffSync itself: only say what changed, and leave songs that failed today.
    pub quiet: bool,
    /// This playlist only.
    pub only: Option<&'a str>,
}

/// So often a song is tried before OffSync says that it does not work.
const TRIES: usize = 3;
/// The time before another try, in pauses.
const WAIT: usize = 10;
const MANY: usize = 20;

/// So many songs that are here already get their cover in one go, so that nothing waits long for it.
const COVERS: usize = 60;

/// What the downloads that run beside each other share.
struct Work<'a> {
    index: Index,
    fresh: usize,
    present: usize,
    came: HashSet<&'a str>,
    /// Those that YouTube does not have.
    gone: HashSet<&'a str>,
    waiting: VecDeque<&'a Track>,
    busy: Vec<&'a Track>,
    started: usize,
    stopped: bool,
}

#[derive(PartialEq, Debug)]
enum Failed {
    /// YouTube does not have this song, or not here.
    Gone,
    /// Something else, which can be over later.
    Now,
}

impl Failed {
    /// From what the downloader says.
    fn from(why: &str) -> Self {
        const GONE: [&str; 6] = [
            "video unavailable",
            "this video is not available",
            "private video",
            "no longer available",
            "has been removed",
            "has been terminated",
        ];
        let why = why.to_lowercase();
        // The same words, but for someone who asked too much.
        let busy = why.contains("try again later") || why.contains("rate-limit");
        if !busy && GONE.iter().any(|g| why.contains(g)) {
            Failed::Gone
        } else {
            Failed::Now
        }
    }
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

/// What a download of this rule works on.
pub fn download_part(rule: &Rule) -> String {
    [&rule.id[..], &rule.rip_dir, &rule.source_dir].join("\n")
}

/// The parts of a download that have to wait when this rule goes. With `downloads` also those of
/// other playlists in the same folder, however the settings write it: they keep one list there.
pub fn parts_beside(cfg: &Config, rule: &Rule, home: &Path, downloads: bool) -> Vec<String> {
    let place = |r: &Rule| cfg.rule_dir(r, home).map(|d| d.canonicalize().unwrap_or(d));
    let mut parts = vec![download_part(rule)];
    if downloads {
        let same = |r: &&Rule| !r.is_folder() && place(r) == place(rule);
        parts.extend(cfg.playlists.iter().filter(same).map(download_part));
    }
    parts
}

impl Rip<'_> {
    /// Is the rule still there? The user can change or remove it at any moment.
    fn wanted(&self, rule: &Rule) -> bool {
        self.store.load().playlists.iter().any(|r| {
            r.enabled
                && (&r.id, &r.rip_dir, &r.source_dir) == (&rule.id, &rule.rip_dir, &rule.source_dir)
        })
    }

    fn download(
        &self,
        track: &Track,
        dir: &Path,
        cookies: &Path,
        music: &Mutex<(&mut dyn Browse, Albums)>,
        running: &Running,
    ) -> Result<PathBuf, Failed> {
        let downloader = self.env.tool("yt-dlp").ok_or(Failed::Now)?;
        let part = part_name(track);
        // `%` starts a field in this template, so one in the folder name is doubled.
        let output = format!("{}/{part}.%(ext)s", dir.to_string_lossy().replace('%', "%%"));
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
            // The day of the upload is not the year of the song.
            "--parse-metadata",
            ":(?P<meta_date>)",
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
        let mut failed = Failed::Now;
        if r.ok && made.is_file() && self.env.tool("ffmpeg").is_some() {
            // Without the details it is still a good song.
            let found = {
                let mut m = music.lock().unwrap_or_else(|e| e.into_inner());
                let (web, albums) = &mut *m;
                let about = tags::about(&mut **web, albums, track).ok().flatten();
                about.map(|a| (web.picture(&a.cover), a))
            };
            if let Some((picture, about)) = found {
                let work = dir.join(&part);
                let at = (made.as_path(), work.as_path());
                let put = |p: Option<&[u8]>| {
                    tags::write(self.env, at, &about, p, &mut |_| true, &|| running.cancelled())
                };
                if !put(picture.as_deref()) && picture.is_some() {
                    put(None);
                }
            }
        }
        let done = r.ok && made.is_file() && !last.exists() && fs::rename(&made, &last).is_ok();
        remove_parts(dir, track);
        if !done && !running.cancelled() {
            let why = r.err.lines().last().unwrap_or("no file");
            failed = Failed::from(why);
            self.state.write(&format!(
                "download failed: {} ({}): {why}",
                track.display(),
                track.video_id
            ));
        }
        done.then_some(last).ok_or(failed)
    }

    /// Give songs that are here already their cover, a few at a time. No device gets them again.
    fn covers(
        &self,
        rule: &Rule,
        songs: &[Track],
        dir: &Path,
        index: &mut Index,
        (web, albums): (&mut dyn Browse, &mut Albums),
        running: &Running,
    ) {
        let left: Vec<(&Track, String)> = songs
            .iter()
            .filter(|t| index.looked.get(&t.video_id).is_none_or(|n| *n < LOOKS))
            .filter_map(|t| Some((t, index.files.get(&t.video_id)?.clone())))
            // Only what is OffSync's own, and of the kind that it makes itself.
            .filter(|(_, name)| index.made.contains(name) && extension(name) == "m4a")
            .filter(|(_, name)| fs::symlink_metadata(dir.join(name)).is_ok_and(|m| m.is_file()))
            .collect();
        let mut asked = 0;
        // Each time from another place, so that a few that never get an answer do not hold up the rest.
        let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() / 60);
        let from = time as usize % left.len().max(1);
        let mut silent: Vec<&str> = vec![];
        // A device that is being filled goes first, and sees no song change halfway.
        let syncing = || self.state.running(Task::Sync);
        for (track, name) in left[from..].iter().chain(&left[..from]) {
            if asked == COVERS || running.cancelled() || syncing() || !self.wanted(rule) {
                break;
            }
            let file = dir.join(name);
            let size = fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
            let looked = match rate_and_cover(self.env, &file) {
                None => 1,
                Some((_, true)) => LOOKS,
                Some((rate, false)) => {
                    asked += 1;
                    running.progress(
                        Msg::new("rip.cover")
                            .with("name", &rule.name)
                            .with("track", track.display()),
                    );
                    std::thread::sleep(self.pause);
                    let Ok(about) = tags::about(web, albums, track) else {
                        silent.push(&track.video_id);
                        if silent.len() == 3 {
                            break;
                        }
                        continue;
                    };
                    // The others did get an answer, so it was about these.
                    for id in silent.drain(..) {
                        *index.looked.entry(id.into()).or_default() += 1;
                    }
                    let was = index.covered.get(name).filter(|c| c.now == size).copied();
                    let was = was.unwrap_or(Covered { size, rate, now: size });
                    match about.filter(|a| !a.cover.is_empty()) {
                        None => LOOKS,
                        Some(about) => match web.picture(&about.cover) {
                            None => 1,
                            Some(picture) => {
                                // Written down first: a break in between does no harm then.
                                let mut ready = |now| {
                                    if syncing() {
                                        return false;
                                    }
                                    index.covered.insert(name.clone(), Covered { now, ..was });
                                    index.save(dir).is_ok()
                                };
                                let stop = || running.cancelled();
                                let at = (file.as_path(), &*dir.join(part_name(track)));
                                let picture = Some(&picture[..]);
                                if tags::write(self.env, at, &about, picture, &mut ready, &stop) {
                                    LOOKS
                                } else {
                                    index.covered.insert(name.clone(), was);
                                    1
                                }
                            }
                        },
                    }
                }
            };
            // Then it may have been held back.
            if looked < LOOKS && (running.cancelled() || syncing()) {
                break;
            }
            *index.looked.entry(track.video_id.clone()).or_default() += looked;
        }
        if !left.is_empty() {
            index.covered.retain(|name, _| dir.join(name).is_file());
            let _ = index.save(dir);
        }
    }

    /// Returns true when the playlist or its downloads changed.
    fn playlist(&self, cfg: &Config, rule: &Rule, web: &mut dyn Browse, running: &Running) -> bool {
        let name = &rule.name;
        let listed = match tracks(web, &rule.id) {
            Ok(t) => {
                self.state.set_broken(&rule.id, "", None);
                t
            }
            Err(why) => {
                let said = why.text(&cfg.language);
                let news = self.state.set_broken(&rule.id, "", Some(why));
                if news || !self.quiet {
                    self.state.note(Msg::new("rip.skipped").with("name", name).with("why", said));
                }
                return false;
            }
        };
        // Nothing of this was written down yet, so it can be done again as a whole.
        if running.cancelled() {
            return false;
        }
        let songs = listed.tracks;
        let dir = cfg.rule_dir(rule, &self.env.home);
        let Some(dir) = dir.filter(|d| fs::create_dir_all(d).is_ok()) else {
            self.state.note(Msg::new("rip.bad_folder").with("name", name));
            return false;
        };
        let Some(_alone) = self.state.alone(&dir, &|| running.cancelled()) else { return false };
        let mut index = Index::load(&dir);
        let found = match_existing(&songs, &dir, &index);
        // The settings as they are now: a download of many songs takes long.
        let cfg = &self.store.load();
        let owned = cfg.prune_rip && cfg.owns_folder(rule, &dir, &self.env.home);
        for (id, path) in &found {
            index.files.insert(id.clone(), file_name(path));
            // A song that somebody else put there counts as downloaded.
            if owned {
                index.made.insert(file_name(path));
            }
        }
        let before = index.playlists.get(&rule.id).cloned();
        let mut gone = index.update(&rule.id, &songs);
        let changed = before.as_ref() != index.playlists.get(&rule.id);
        // OffSync keeps its own folder clean: what is of no song in the playlist goes too. With another
        // playlist in this folder it cannot tell what is loose.
        let alone = index.playlists.len() == 1;
        if owned && alone {
            let used: HashSet<String> =
                found.values().map(|p| same_name_key(&file_name(p))).collect();
            let loose = audio_files(&dir).iter().map(|p| file_name(p)).collect::<Vec<_>>();
            gone.extend(loose.into_iter().filter(|n| !used.contains(&same_name_key(n))));
            gone.sort();
            gone.dedup();
        }
        // YouTube does not play these now, so they could not be downloaded again.
        let stays = |stem: &str| {
            listed.unplayable.iter().any(|t| {
                is_song(stem, t)
                    || normalize(stem) == normalize(&t.display())
                    || same_name_key(stem) == same_name_key(&sanitize(&t.display()))
            })
        };
        gone.retain(|n| !stays(&Path::new(n).file_stem().unwrap_or_default().to_string_lossy()));
        let mut removed = 0;
        // Also when it has to stop now: the list below no longer knows these songs.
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
        let missing = songs.iter().filter(|t| !found.contains_key(&t.video_id));
        let ids: HashSet<&str> = missing.clone().map(|t| &t.video_id[..]).collect();
        self.state.keep_missed(&rule.id, &|song| ids.contains(song));
        let mut todo: Vec<&Track> = missing
            .filter(|t| !self.quiet || !self.state.missed_lately(&rule.id, &t.video_id))
            .collect();
        let mut news = false;
        let lent = if todo.is_empty() { None } else { self.session.lend().ok() };
        // Each download has its own copy of the sign-in.
        let at_once = cfg.at_once().min(todo.len());
        let mut files: Vec<PathBuf> = lent.iter().map(|l| l.file.clone()).collect();
        files.extend(lent.iter().flat_map(|l| (1..at_once).filter_map(|n| l.copy(n).ok())));
        let work = Mutex::new(Work {
            index,
            fresh: 0,
            present: found.len(),
            came: HashSet::new(),
            gone: HashSet::new(),
            waiting: VecDeque::new(),
            busy: vec![],
            started: 0,
            stopped: false,
        });
        let shown = |busy: &[&Track]| busy.iter().map(|t| t.display()).collect();
        let locked = || work.lock().unwrap_or_else(|e| e.into_inner());
        let music = Mutex::new((web, Albums::default()));
        // What does not come in gets another try after the rest: often it is only for a moment.
        let mut told = vec![];
        for time in 1..=TRIES {
            if files.is_empty() {
                break;
            }
            let before = {
                let mut w = locked();
                (w.waiting, w.started) = (todo.iter().copied().collect(), 0);
                w.fresh
            };
            let next = || -> Option<&Track> {
                loop {
                    let go_on =
                        !running.cancelled() && self.session.signed_in() && self.wanted(rule);
                    let mut w = locked();
                    w.stopped |= !go_on;
                    if w.stopped || w.waiting.is_empty() {
                        return None;
                    }
                    // Another song of this run can have the same artist and title: one at a time.
                    let name = |t: &Track| same_name_key(&t.download_name());
                    let Some(at) =
                        w.waiting.iter().position(|t| !w.busy.iter().any(|b| name(b) == name(t)))
                    else {
                        drop(w);
                        std::thread::sleep(Duration::from_millis(50));
                        continue;
                    };
                    let track = w.waiting.remove(at)?;
                    w.started += 1;
                    let same = dir.join(track.download_name());
                    if same.is_file() {
                        w.present += 1;
                        w.came.insert(&track.video_id);
                        w.index.files.insert(track.video_id.clone(), file_name(&same));
                        let _ = w.index.save(&dir);
                        continue;
                    }
                    w.busy.push(track);
                    running.songs(shown(&w.busy), w.waiting.iter().map(|t| t.display()));
                    running.progress(
                        Msg::new("rip.progress")
                            .with("name", &rule.name)
                            .with("at", w.started)
                            .with("of", todo.len())
                            .with("track", track.display())
                            .with("id", &rule.id)
                            .with("have", w.present + w.fresh)
                            .with("all", songs.len()),
                    );
                    return Some(track);
                }
            };
            std::thread::scope(|threads| {
                for cookies in &files {
                    threads.spawn(|| {
                        while let Some(track) = next() {
                            let result = self.download(track, &dir, cookies, &music, running);
                            let mut w = locked();
                            w.busy.retain(|t| !std::ptr::eq(*t, track));
                            running.songs(shown(&w.busy), w.waiting.iter().map(|t| t.display()));
                            match result {
                                Ok(path) => {
                                    w.fresh += 1;
                                    w.came.insert(&track.video_id);
                                    w.index.files.insert(track.video_id.clone(), file_name(&path));
                                    w.index.made.insert(file_name(&path));
                                    let _ = w.index.save(&dir);
                                    self.state.came(&rule.id, &path);
                                }
                                Err(Failed::Gone) => {
                                    w.gone.insert(&track.video_id);
                                }
                                Err(Failed::Now) => {
                                    w.gone.remove(&track.video_id[..]);
                                }
                            }
                            drop(w);
                            std::thread::sleep(self.pause);
                        }
                    });
                }
            });
            let w = locked();
            todo.retain(|t| !w.came.contains(&t.video_id[..]));
            if w.stopped || running.cancelled() {
                break;
            }
            let (fresh, gone) = (w.fresh, w.gone.clone());
            drop(w);
            // When nothing at all comes in, the same many times over does not help either.
            if todo.is_empty() || time == TRIES || fresh == before && todo.len() > MANY {
                for track in &todo {
                    let gone = gone.contains(&track.video_id[..]);
                    let song = track.display();
                    news |= self.state.missed(&rule.id, &track.video_id, &song, gone);
                    let why = if gone { "rip.missed_gone" } else { "rip.missed" };
                    told.push(Msg::new(why).with("name", name).with("track", song));
                }
                break;
            }
            for _ in 0..WAIT {
                if running.cancelled() {
                    break;
                }
                std::thread::sleep(self.pause);
            }
        }
        let Work { fresh, present, came, mut index, .. } =
            work.into_inner().unwrap_or_else(|e| e.into_inner());
        if self.quiet && self.env.tool("ffmpeg").is_some() {
            let (web, mut albums) = music.into_inner().unwrap_or_else(|e| e.into_inner());
            self.covers(rule, &songs, &dir, &mut index, (web, &mut albums), running);
        }
        // A song that came in is not missed any more.
        self.state.keep_missed(&rule.id, &|song| ids.contains(song) && !came.contains(song));
        news |= fresh + removed > 0;
        if self.quiet && !news {
            return changed;
        }
        // Each song by name; of very many the first ones are enough.
        told.into_iter().take(MANY).for_each(|song| self.state.note(song));
        self.state.note(
            Msg::new("rip.done")
                .with("name", name)
                .with("new", fresh)
                .with("present", present)
                .with("removed", removed)
                .with("failed", todo.len()),
        );
        changed || fresh + removed > 0
    }

    /// `None` when nothing was started; otherwise, is there something new for the devices?
    pub fn run(&self, web: &mut dyn Browse) -> Option<bool> {
        let cfg = self.store.load();
        let rules: Vec<&Rule> =
            cfg.playlists.iter().filter(|r| r.enabled && r.is_playlist()).collect();
        let rules: Vec<&Rule> =
            rules.into_iter().filter(|r| self.only.is_none_or(|id| r.id == id)).collect();
        if !self.session.signed_in() {
            let why = Msg::new("yt.signed_out");
            let mut news = false;
            for rule in &rules {
                news |= self.state.set_broken(&rule.id, "", Some(why.clone()));
            }
            // With folders of the user only, nothing here needs YouTube.
            if news || !self.quiet && !(rules.is_empty() && !cfg.playlists.is_empty()) {
                self.state.note(why);
            }
            return None;
        }
        let running = if self.quiet {
            self.state.start_automatic(Task::Download)?
        } else {
            self.state.start(Task::Download)?
        };
        if self.quiet && self.store.load().paused {
            return None;
        }
        let mut changed = false;
        let mut done = HashSet::new();
        let mut held = vec![];
        let mut one = |rule: &Rule, held: Option<&mut Vec<Rule>>| {
            let mut part = running.part(&download_part(rule));
            // The last time: then it waits until the removal is done.
            while part.is_none() && held.is_none() && !running.cancelled() {
                std::thread::sleep(Duration::from_millis(50));
                part = running.part(&download_part(rule));
            }
            if part.is_some() && !self.wanted(rule) {
                return;
            }
            if part.is_some() {
                let news = self.playlist(&cfg, rule, web, &running);
                changed |= news && rules.iter().any(|r| r.id == rule.id && !r.device.is_empty());
            }
            // Held back because another rule was being removed.
            if let (true, Some(held)) = (part.is_none_or(|p| p.ended()), held) {
                held.push(rule.clone());
            }
        };
        let mut once = rules.clone();
        once.retain(|r| done.insert((&r.id, &r.rip_dir, &r.source_dir)));
        for (at, rule) in once.iter().enumerate() {
            if running.cancelled() {
                break;
            }
            running.turn(rule, once[at + 1..].iter().copied());
            one(rule, Some(&mut held));
        }
        for rule in &held {
            if !running.cancelled() {
                one(rule, None);
            }
        }
        if running.cancelled() {
            self.state.note(Msg::new("rip.stopped"));
        }
        // Said before this download is over: a sync that ends now then knows that it missed something.
        if changed {
            self.state.something_new();
        }
        Some(changed)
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
                    device: "mass:U-1".into(),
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

    /// Stops the download while the playlist is being read.
    struct Stops<'a>(&'a State, Pages);
    impl Browse for Stops<'_> {
        fn ask(&mut self, what: &str, body: serde_json::Value) -> Result<serde_json::Value, Msg> {
            self.0.cancel(Task::Download);
            self.1.ask(what, body)
        }
    }

    #[test]
    fn a_stop_halfway_forgets_no_song_that_has_to_go() {
        let dir = tempfile::tempdir().unwrap();
        let (env, state, store, session) = world(dir.path(), true);
        let music = dir.path().join("Music/OffSync/Calm");
        fs::create_dir_all(&music).unwrap();
        fs::write(music.join("Band - Left.m4a"), "x").unwrap();
        let index = music.join(".shokz-sync-index.json");
        let before = r#"{"files":{"video-left":"Band - Left.m4a"},
            "playlists":{"PL-made-up":["video-left"]},"made":["Band - Left.m4a"]}"#;
        fs::write(&index, before).unwrap();
        let rip = Rip {
            env: &env,
            state: &state,
            store: &store,
            session: &session,
            pause: Duration::ZERO,
            quiet: false,
            only: None,
        };
        let page = || Pages(vec![Ok(first(vec![item("video-0001", "New", "Band")]))]);
        rip.run(&mut Stops(&state, page()));
        assert_eq!(fs::read_to_string(&index).unwrap(), before);
        rip.run(&mut page());
        assert!(!music.join("Band - Left.m4a").exists() && music.join("Band - New.m4a").exists());
    }

    /// Knows every song as one of an album with a cover, except clips.
    struct Covers(Vec<serde_json::Value>, usize);
    impl Browse for Covers {
        fn ask(&mut self, what: &str, body: serde_json::Value) -> Result<serde_json::Value, Msg> {
            use serde_json::json;
            let id = body["videoId"].as_str().unwrap_or_default();
            if what != "next" {
                let list = !body["browseId"].as_str().unwrap_or_default().starts_with("MPRE");
                return Ok(if list { first(self.0.clone()) } else { json!({}) });
            }
            self.1 += 1;
            if id.contains("mute") {
                return Err(Msg::new("yt.offline"));
            }
            let album = if id.contains("clip") { "UC-x" } else { "MPREb_x" };
            Ok(json!({"playlistPanelVideoRenderer": {"videoId": id,
                "longBylineText": {"runs": [{"text": "Blue",
                    "navigationEndpoint": {"browseEndpoint": {"browseId": album}}}]},
                "thumbnail": {"thumbnails": [{"url": "x", "width": 9, "height": 9}]}}}))
        }
        fn picture(&mut self, _: &str) -> Option<Vec<u8>> {
            Some(b"picture".to_vec())
        }
    }

    #[test]
    fn songs_that_are_here_get_their_cover_once_and_no_device_copies_them_again() {
        let dir = tempfile::tempdir().unwrap();
        let (env, state, store, session) = world(dir.path(), false);
        // Says what a file is, or adds to it; the bitrate that it sees grows with the file.
        let script = "#!/bin/sh\nfor last; do :; done\ncase \"$*\" in *' ipod '*)\n\
            while [ \"$1\" != -i ]; do shift; done; cat \"$2\" > \"$last\"; echo 'attached pic' >> \"$last\";;\n\
            *) echo \"bitrate: $((150 + $(wc -c < \"$last\"))) kb/s\" >&2; cat \"$last\" >&2; exit 1;; esac\n";
        fs::write(env.bins[0].join("ffmpeg"), script).unwrap();
        fs::set_permissions(env.bins[0].join("ffmpeg"), fs::Permissions::from_mode(0o755)).unwrap();
        let music = dir.path().join("Music/OffSync/Calm");
        fs::create_dir_all(&music).unwrap();
        let songs = [("s-new", "New"), ("s-has", "Has"), ("s-clip", "Clip"), ("s-hand", "Hand")];
        let path = |title: &str| music.join(format!("Band - {title}.m4a"));
        let mut index = Index::default();
        for (id, title) in songs {
            let text = if id == "s-has" { "music with attached pic" } else { "music" };
            fs::write(path(title), text).unwrap();
            index.files.insert(id.into(), file_name(&path(title)));
            // One was put there by the user.
            if id != "s-hand" {
                index.made.insert(file_name(&path(title)));
            }
        }
        index.save(&music).unwrap();
        let files: Vec<_> = songs.iter().map(|(_, title)| path(title)).collect();
        let goes = || {
            let all = [320, 130, 96].map(|rate| {
                crate::transcode::prepare(&env, &Default::default(), &files, rate, &["m4a"])
            });
            let same = |w: &crate::mirror::Wanted| (w.name.clone(), w.source_size, w.bitrate);
            all.map(|list| list.iter().map(same).collect::<Vec<_>>())
        };
        let before = goes();
        let rip = Rip {
            env: &env,
            state: &state,
            store: &store,
            session: &session,
            pause: Duration::ZERO,
            quiet: true,
            only: None,
        };
        let mut web = Covers(songs.map(|(id, title)| item(id, title, "Band")).to_vec(), 0);
        rip.run(&mut web);
        assert_eq!(fs::read_to_string(path("New")).unwrap(), "musicattached pic\n");
        assert_eq!(fs::read_to_string(path("Has")).unwrap(), "music with attached pic");
        assert_eq!(fs::read_to_string(path("Clip")).unwrap(), "music");
        assert_eq!(fs::read_to_string(path("Hand")).unwrap(), "music");
        assert_eq!(goes(), before);
        assert_eq!(web.1, 2);
        // The next round asks nothing and changes nothing.
        let shown = fs::read_to_string(music.join(".shokz-sync-index.json")).unwrap();
        assert_eq!(rip.run(&mut web), Some(false));
        assert_eq!((web.1, goes()), (2, before.clone()));
        assert_eq!(fs::read_to_string(music.join(".shokz-sync-index.json")).unwrap(), shown);
        // Another file under this name is a new song.
        fs::write(path("New"), "other music").unwrap();
        assert_ne!(goes(), before);
        let hidden = fs::read_dir(&music).unwrap().flatten().count();
        assert_eq!(hidden, songs.len() + 1);
    }

    #[test]
    fn a_cover_waits_for_a_sync_and_a_song_without_an_answer_is_left_in_the_end() {
        let dir = tempfile::tempdir().unwrap();
        let (env, state, store, session) = world(dir.path(), false);
        let script = "#!/bin/sh\nfor last; do :; done\ncase \"$*\" in *' ipod '*) printf 'music attached pic' > \"$last\";;\n\
            *) echo 'bitrate: 150 kb/s' >&2; cat \"$last\" >&2; exit 1;; esac\n";
        fs::write(env.bins[0].join("ffmpeg"), script).unwrap();
        fs::set_permissions(env.bins[0].join("ffmpeg"), fs::Permissions::from_mode(0o755)).unwrap();
        let music = dir.path().join("Music/OffSync/Calm");
        fs::create_dir_all(&music).unwrap();
        let mut index = Index::default();
        for name in ["One", "Two"] {
            fs::write(music.join(format!("Band - {name}.m4a")), "music").unwrap();
            index.made.insert(format!("Band - {name}.m4a"));
        }
        index.save(&music).unwrap();
        let rip = Rip {
            env: &env,
            state: &state,
            store: &store,
            session: &session,
            pause: Duration::ZERO,
            quiet: true,
            only: None,
        };
        let songs = vec![item("s-mute", "One", "Band"), item("s-two", "Two", "Band")];
        let mut web = Covers(songs, 0);
        let sync = state.start(Task::Sync).unwrap();
        rip.run(&mut web);
        assert_eq!(web.1, 0);
        drop(sync);
        rip.run(&mut web);
        let index = Index::load(&music);
        assert_eq!(index.looked.get("s-two"), Some(&LOOKS));
        assert!(index.looked.get("s-mute").is_none_or(|n| *n < LOOKS));
        assert_eq!(fs::read_to_string(music.join("Band - One.m4a")).unwrap(), "music");
        assert_eq!(index.covered.len(), 1);
    }

    #[test]
    fn as_many_downloads_at_once_as_the_user_chose() {
        for (chosen, most) in [(1, 1), (3, 3)] {
            let dir = tempfile::tempdir().unwrap();
            let (env, state, store, session) = world(dir.path(), false);
            store.change(|c| c.downloads = chosen).unwrap();
            // It counts how many run, and writes in its sign-in file as the real one does.
            let script = format!(
                "#!/bin/sh\nwhile [ $# -gt 0 ]; do case $1 in -o) out=$2;; --cookies) jar=$2;; esac; shift; done\n\
                 mkdir -p '{0}/now'; echo \"$jar\" >> '{0}/jars'; mkdir \"$jar.busy\" || exit 1; touch '{0}/now/'$$\n\
                 sleep 0.2; ls '{0}/now' | wc -l >> '{0}/counts'; sleep 0.1; rm '{0}/now/'$$; rmdir \"$jar.busy\"\n\
                 printf music > \"$(echo \"$out\" | sed 's/%(ext)s/m4a/')\"\n",
                dir.path().display()
            );
            fs::write(env.bins[0].join("yt-dlp"), script).unwrap();
            let rip = Rip {
                env: &env,
                state: &state,
                store: &store,
                session: &session,
                pause: Duration::ZERO,
                quiet: false,
                only: None,
            };
            let mut songs: Vec<_> = (0..6)
                .map(|n| item(&format!("video-000{n}"), &format!("Song {n}"), "Band"))
                .collect();
            // The same name twice is one file.
            songs.push(item("video-again", "Song 0", "Band"));
            rip.run(&mut Pages(vec![Ok(first(songs))]));
            let counts = fs::read_to_string(dir.path().join("counts")).unwrap();
            let counts: Vec<usize> = counts.lines().map(|l| l.trim().parse().unwrap()).collect();
            assert_eq!((counts.len(), counts.iter().max()), (6, Some(&most)));
            let music = dir.path().join("Music/OffSync/Calm");
            let index = Index::load(&music);
            assert_eq!((audio_files(&music).len(), index.files.len(), index.made.len()), (6, 7, 6));
            let jars = fs::read_to_string(dir.path().join("jars")).unwrap();
            assert!(jars.lines().all(|jar| !Path::new(jar).exists()), "a sign-in was left");
        }
    }

    #[test]
    fn offsync_manages_its_own_folder_and_no_other() {
        for how in ["own", "chosen", "other base", "shared", "above", "link", "off"] {
            let dir = tempfile::tempdir().unwrap();
            let (env, state, store, session) = world(dir.path(), how != "off");
            let mut cfg = store.load();
            let music = dir.path().join(match how {
                "chosen" => "mine",
                "other base" => "all/Calm",
                "link" => "Music/OffSync/Other",
                _ => "Music/OffSync/Calm",
            });
            fs::create_dir_all(&music).unwrap();
            match how {
                "chosen" => cfg.playlists[0].source_dir = music.to_string_lossy().into_owned(),
                "other base" => cfg.rip_base = "~/all".into(),
                "above" => cfg.playlists.push(Rule {
                    id: "folder:above".into(),
                    source_dir: "~/Music".into(),
                    ..Rule::default()
                }),
                "link" => std::os::unix::fs::symlink(&music, music.with_file_name("Calm")).unwrap(),
                "shared" => {
                    let also =
                        Rule { id: "PL-also".into(), enabled: false, ..cfg.playlists[0].clone() };
                    cfg.playlists.push(also);
                }
                _ => {}
            }
            store.save(&cfg).unwrap();
            for name in ["Band - By hand.m4a", "Band - Loose.m4a", "Band - Grey.m4a", "notes.txt"] {
                fs::write(music.join(name), "x").unwrap();
            }
            let rip = Rip {
                env: &env,
                state: &state,
                store: &store,
                session: &session,
                pause: Duration::ZERO,
                quiet: false,
                only: None,
            };
            let new = || item("video-0001", "New", "Band");
            let grey = || item("", "Grey", "Band");
            let with = first(vec![new(), item("video-hand", "By hand", "Band"), grey()]);
            rip.run(&mut Pages(vec![Ok(with)]));
            assert!(music.join("Band - By hand.m4a").exists());
            assert_eq!(music.join("Band - Loose.m4a").exists(), how != "own", "{how}");
            rip.run(&mut Pages(vec![Ok(first(vec![new(), grey()]))]));
            assert_eq!(music.join("Band - By hand.m4a").exists(), how != "own", "{how}");
            // YouTube does not play it now, so it could not come back.
            assert!(music.join("Band - Grey.m4a").exists() && music.join("notes.txt").exists());
            assert!(music.join("Band - New.m4a").exists());
        }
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
            quiet: false,
            only: None,
        };
        let page = first(vec![
            item("video-0001", "Old", "Band"),
            item("video-0002", "New/..", "Band"),
            item("video-0003", "New/..", "Band"),
            item("video-fail", "Broken", "Band"),
            item("", "Dead", "Band"),
        ]);
        assert_eq!(rip.run(&mut Pages(vec![Ok(page.clone())])), Some(true));
        let mut names: Vec<String> = fs::read_dir(&music)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [".shokz-sync-index.json", "Band - Dead.m4a", "Band - New-.m4a", "Band - Old.m4a",]
        );
        assert_eq!(state.keys(), ["rip.missed", "rip.done"]);
        let log = fs::read_to_string(dir.path().join("x.log")).unwrap();
        assert!(log.contains("Calm: Band - Broken did not work."), "{log}");
        // Paused: nothing by itself.
        store.change(|c| c.paused = true).unwrap();
        let quiet = Rip { quiet: true, ..rip };
        assert_eq!(quiet.run(&mut Pages(vec![])), None);
        store.change(|c| c.paused = false).unwrap();
        // By itself: nothing new, no second try of what failed, and no message.
        let calls = || fs::read_to_string(dir.path().join("calls")).unwrap().lines().count();
        let before = calls();
        assert_eq!(before, 1 + TRIES);
        assert_eq!(quiet.run(&mut Pages(vec![Ok(page)])), Some(false));
        assert_eq!((calls(), state.keys().len()), (before, 2));
        let seen = fs::read_to_string(dir.path().join("seen-cookies")).unwrap();
        assert!(seen.contains("made-up"));
        assert!(!env.data.join("private-tmp/cookies").exists());
    }

    #[test]
    fn a_song_that_does_not_come_in_is_told_and_tried_again_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let (env, state, store, session) = world(dir.path(), false);
        let tries = dir.path().join("tries");
        // One song works the second time, another one is not at YouTube until `there` exists.
        let script = format!(
            "#!/bin/sh\nwhile [ $# -gt 0 ]; do case $1 in -o) out=$2;; esac; url=$1; shift; done\n\
             echo \"$url\" >> '{0}'\nn=$(grep -c \"$url\" '{0}')\n\
             case $url in *video-once) [ $n -gt 1 ] || {{ echo 'ERROR: timed out' >&2; exit 1; }};;\n\
             *video-gone) [ -e '{1}/there' ] || {{ echo 'ERROR: Video unavailable' >&2; exit 1; }};; esac\n\
             printf music > \"$(echo \"$out\" | sed 's/%(ext)s/m4a/')\"\n",
            tries.display(),
            dir.path().display()
        );
        fs::write(dir.path().join("bin/yt-dlp"), script).unwrap();
        let rip = Rip {
            env: &env,
            state: &state,
            store: &store,
            session: &session,
            pause: Duration::ZERO,
            quiet: true,
            only: None,
        };
        let page = || {
            let songs = ["video-once", "video-gone"].map(|id| item(id, id, "Band"));
            Pages(vec![Ok(first(songs.to_vec()))])
        };
        // A download that the user threw away is still in the list of files.
        let music = dir.path().join("Music/OffSync/Calm");
        fs::create_dir_all(&music).unwrap();
        let index = r#"{"files":{"video-gone":"Band - Away.m4a"},"playlists":{},"made":[]}"#;
        fs::write(music.join(".shokz-sync-index.json"), index).unwrap();
        let count = || fs::read_to_string(&tries).unwrap().lines().count();
        assert_eq!(rip.run(&mut page()), Some(true));
        assert_eq!(count(), 2 + TRIES);
        let view = state.view("en");
        assert_eq!((view.missed.len(), view.missed[0].songs.len()), (1, 1));
        assert_eq!(view.missed[0].songs[0].name, "Band - video-gone");
        assert_eq!(view.missed[0].songs[0].why, Msg::new("missed.gone").text("en"));
        // Not again by itself for now, but at once when the user asks.
        rip.run(&mut page());
        assert_eq!(count(), 2 + TRIES);
        assert!(state.ask_missed("PL-made-up") && !state.ask_missed("PL-made-up"));
        assert!(state.view("en").missed[0].asked);
        rip.run(&mut page());
        assert_eq!(count(), 2 + 2 * TRIES);
        assert!(!state.missed_asked("PL-made-up", false));
        assert_eq!(state.view("en").missed[0].songs.len(), 1);
        // Another playlist only: nothing to do here.
        let other = Rip { only: Some("PL-other"), ..rip };
        assert_eq!(other.run(&mut Pages(vec![])), Some(false));
        fs::write(dir.path().join("there"), "").unwrap();
        state.ask_missed("PL-made-up");
        assert_eq!(Rip { only: Some("PL-made-up"), ..other }.run(&mut page()), Some(true));
        assert!(state.view("en").missed.is_empty());
    }

    #[test]
    fn a_song_is_only_gone_when_youtube_says_so() {
        for (why, says) in [
            ("ERROR: x: Video unavailable. This video is not available", Failed::Gone),
            ("ERROR: x: Private video. Sign in if you were granted access", Failed::Gone),
            (
                "ERROR: x: Video unavailable. This content isn't available, try again later.",
                Failed::Now,
            ),
            ("ERROR: x: Requested format is not available", Failed::Now),
            ("ERROR: x: timed out", Failed::Now),
        ] {
            assert_eq!(Failed::from(why), says, "{why}");
        }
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
            quiet: false,
            only: None,
        };
        for answer in [Err(Msg::new("yt.offline")), Ok(first(vec![])), Ok(serde_json::json!({}))] {
            assert_eq!(rip.run(&mut Pages(vec![answer])), Some(false));
            assert!(state.broken("PL-made-up", "").is_some());
        }
        assert!(music.join("Band - Left.m4a").exists());
        session.sign_out().unwrap();
        assert_eq!(rip.run(&mut Pages(vec![])), None);
        assert_eq!(state.view("en").broken[0].why, Msg::new("yt.signed_out").text("en"));
    }

    #[test]
    fn a_rule_without_a_device_downloads_and_starts_no_sync() {
        let dir = tempfile::tempdir().unwrap();
        let (env, state, store, session) = world(dir.path(), false);
        let to = |device: &str| store.change(|c| c.playlists[0].device = device.into()).unwrap();
        let rip = Rip {
            env: &env,
            state: &state,
            store: &store,
            session: &session,
            pause: Duration::ZERO,
            quiet: true,
            only: None,
        };
        let songs = |ids: &[&str]| first(ids.iter().map(|i| item(i, i, "Band")).collect());
        let music = dir.path().join("Music/OffSync/Calm");
        let count = || crate::files::audio_files(&music).len();
        to("");
        let one = songs(&["video-0001"]);
        assert_eq!((rip.run(&mut Pages(vec![Ok(one.clone())])), count()), (Some(false), 1));
        // With a device and without it again: nothing is downloaded twice, and nothing goes.
        let calls = || fs::read_to_string(dir.path().join("calls")).unwrap().lines().count();
        for device in ["mass:U-1", ""] {
            to(device);
            rip.run(&mut Pages(vec![Ok(one.clone())]));
            assert_eq!((calls(), count()), (1, 1));
        }
        assert_eq!(rip.run(&mut Pages(vec![Err(Msg::new("yt.offline"))])), Some(false));
        assert_eq!((state.broken("PL-made-up", ""), count()), (Some("yt.offline"), 1));
    }
}
