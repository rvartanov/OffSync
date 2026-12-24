//! What is going on now. Messages keep their key, so the window can show them in its language.

use crate::i18n::Msg;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Task {
    Download,
    Sync,
}

#[derive(Default)]
struct Job {
    running: bool,
    /// Started by OffSync itself.
    automatic: bool,
    cancel: bool,
    progress: Option<Msg>,
}

#[derive(Default)]
struct Shared {
    download: Job,
    sync: Job,
    log: Vec<(String, Msg)>,
    /// Why a rule does not work now, by playlist and device. The device is empty when the reason is
    /// the playlist itself.
    broken: BTreeMap<(String, String), Msg>,
    /// Songs that could not be downloaded, and when.
    failed: HashMap<String, Instant>,
}

impl Shared {
    fn job(&mut self, task: Task) -> &mut Job {
        match task {
            Task::Download => &mut self.download,
            Task::Sync => &mut self.sync,
        }
    }
}

pub struct State {
    shared: Mutex<Shared>,
    log_file: PathBuf,
}

#[derive(Serialize)]
pub struct JobView {
    pub running: bool,
    pub progress: String,
}

#[derive(Serialize)]
pub struct Broken {
    pub id: String,
    pub device: String,
    pub why: String,
}

#[derive(Serialize)]
pub struct View {
    pub broken: Vec<Broken>,
    pub download: JobView,
    pub sync: JobView,
    pub log: Vec<String>,
}

const LOG_LIMIT: u64 = 1_000_000;

impl State {
    pub fn new(log_file: PathBuf) -> Self {
        State { shared: Mutex::default(), log_file }
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn note(&self, msg: Msg) {
        let now = jiff::Zoned::now();
        self.write(&format!("{} {}", now.strftime("%Y-%m-%d %H:%M:%S"), msg.text("en")));
        let mut s = self.lock();
        s.log.push((now.strftime("%d-%m-%Y %H:%M").to_string(), msg));
        if s.log.len() > 300 {
            s.log.drain(..100);
        }
    }

    /// A line for the log file only.
    pub fn write(&self, line: &str) {
        if fs::metadata(&self.log_file).map(|m| m.len()).unwrap_or(0) > LOG_LIMIT {
            let _ = fs::rename(&self.log_file, self.log_file.with_extension("old.log"));
        }
        if let Some(parent) = self.log_file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let file = fs::OpenOptions::new().create(true).append(true).open(&self.log_file);
        if let Ok(mut f) = file {
            let _ = writeln!(f, "{}", line.replace(['\n', '\r'], " "));
        }
    }

    pub fn progress(&self, task: Task, msg: Msg) {
        self.lock().job(task).progress = Some(msg);
    }

    /// Start a task, unless it runs already. It ends when the returned value goes away.
    pub fn start(&self, task: Task) -> Option<Running<'_>> {
        let mut s = self.lock();
        let job = s.job(task);
        if job.running {
            return None;
        }
        *job = Job { running: true, ..Job::default() };
        Some(Running { state: self, task })
    }

    /// The same for what OffSync starts itself. Look at `paused` after this and not before: from here
    /// on `pause` stops it.
    pub fn start_automatic(&self, task: Task) -> Option<Running<'_>> {
        let running = self.start(task)?;
        self.lock().job(task).automatic = true;
        Some(running)
    }

    /// Stop what OffSync started itself. What the user started goes on.
    pub fn pause(&self) {
        let mut s = self.lock();
        for task in [Task::Download, Task::Sync] {
            let job = s.job(task);
            job.cancel |= job.automatic;
        }
    }

    pub fn cancel(&self, task: Task) {
        let mut s = self.lock();
        let job = s.job(task);
        job.cancel = job.running;
    }

    pub fn running(&self, task: Task) -> bool {
        self.lock().job(task).running
    }

    pub fn view(&self, lang: &str) -> View {
        let s = self.lock();
        let job = |j: &Job| JobView {
            running: j.running,
            progress: j.progress.as_ref().map(|m| m.text(lang)).unwrap_or_default(),
        };
        View {
            broken: s
                .broken
                .iter()
                .map(|((id, device), why)| Broken {
                    id: id.clone(),
                    device: device.clone(),
                    why: why.text(lang),
                })
                .collect(),
            download: job(&s.download),
            sync: job(&s.sync),
            log: s.log.iter().map(|(t, m)| format!("{t}  {}", m.text(lang))).collect(),
        }
    }

    /// Returns true when this is news.
    pub fn set_broken(&self, playlist: &str, device: &str, why: Option<Msg>) -> bool {
        let mut s = self.lock();
        let key = (playlist.to_string(), device.to_string());
        let before = match &why {
            Some(why) => s.broken.insert(key, why.clone()),
            None => s.broken.remove(&key),
        };
        before != why
    }

    pub fn is_broken(&self, playlist: &str, device: &str) -> bool {
        self.lock().broken.contains_key(&(playlist.to_string(), device.to_string()))
    }

    pub fn failed(&self, song: &str) {
        self.lock().failed.insert(song.into(), Instant::now());
    }

    pub fn failed_lately(&self, song: &str) -> bool {
        const DAY: Duration = Duration::from_secs(24 * 3600);
        self.lock().failed.get(song).is_some_and(|at| at.elapsed() < DAY)
    }

    /// The keys of the messages so far, for tests.
    pub fn keys(&self) -> Vec<&'static str> {
        self.lock().log.iter().map(|(_, m)| m.key).collect()
    }
}

pub struct Running<'a> {
    state: &'a State,
    task: Task,
}

impl Running<'_> {
    pub fn cancelled(&self) -> bool {
        self.state.lock().job(self.task).cancel
    }
    pub fn progress(&self, msg: Msg) {
        self.state.progress(self.task, msg);
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        *self.state.lock().job(self.task) = Job::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_runs_once_and_ends_even_after_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let state = State::new(dir.path().join("x.log"));
        let first = state.start(Task::Sync).unwrap();
        assert!(state.start(Task::Sync).is_none());
        assert!(state.start(Task::Download).is_some());
        state.cancel(Task::Sync);
        assert!(first.cancelled());
        drop(first);
        let (by_user, automatic) =
            (state.start(Task::Download).unwrap(), state.start_automatic(Task::Sync).unwrap());
        state.pause();
        assert!(automatic.cancelled() && !by_user.cancelled());
        drop((by_user, automatic));
        let crashed = std::thread::scope(|s| {
            s.spawn(|| {
                let _job = state.start(Task::Sync).unwrap();
                panic!("made up");
            })
            .join()
        });
        assert!(crashed.is_err());
        assert!(!state.start(Task::Sync).unwrap().cancelled());
    }
}
