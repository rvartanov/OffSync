//! Run a bundled program: no shell, with a time limit, and stoppable.

use rustix::process::{kill_process_group, Pid, Signal};
use std::io::{ErrorKind, Read};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Default)]
pub struct Output {
    pub ok: bool,
    pub out: String,
    pub err: String,
    pub stopped: bool,
}

pub fn run(exe: &Path, args: &[&str], limit: Duration) -> Output {
    run_until(exe, args, limit, &|| false)
}

pub fn run_until(
    exe: &Path,
    args: &[&str],
    limit: Duration,
    cancelled: &dyn Fn() -> bool,
) -> Output {
    let mut command = Command::new(exe);
    command
        .args(args)
        .env("LANG", "en_US.UTF-8")
        .env("DENO_NO_UPDATE_CHECK", "1")
        // A program can start others, as the downloader does; as a group they stop together.
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut spawned = command.spawn();
    // A program that was written a moment ago can still be open for writing somewhere.
    for _ in 0..20 {
        if !matches!(&spawned, Err(e) if e.kind() == ErrorKind::ExecutableFileBusy) {
            break;
        }
        thread::sleep(Duration::from_millis(50));
        spawned = command.spawn();
    }
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => return Output { err: e.to_string(), ..Output::default() },
    };
    let reader = |pipe: Option<Box<dyn Read + Send>>| {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut bytes);
            }
            String::from_utf8_lossy(&bytes).into_owned()
        })
    };
    let out = reader(child.stdout.take().map(|p| Box::new(p) as _));
    let err = reader(child.stderr.take().map(|p| Box::new(p) as _));
    let start = Instant::now();
    let mut stopped = false;
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if start.elapsed() > limit || cancelled() => {
                stopped = true;
                let group = Pid::from_child(&child);
                // A moment to clean up. The number stays ours until `wait`.
                let _ = kill_process_group(group, Signal::TERM);
                thread::sleep(Duration::from_millis(700));
                let _ = kill_process_group(group, Signal::KILL);
                let _ = child.wait();
                break false;
            }
            Ok(None) => {
                thread::sleep(Duration::from_millis(if start.elapsed().as_millis() < 500 {
                    5
                } else {
                    100
                }))
            }
            Err(_) => break false,
        }
    };
    if stopped {
        return Output { stopped, ..Output::default() };
    }
    Output { ok, out: out.join().unwrap_or_default(), err: err.join().unwrap_or_default(), stopped }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_is_still_being_written_is_waited_for() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("tool");
        std::fs::write(&exe, "#!/bin/sh\necho ok\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let open = std::fs::OpenOptions::new().append(true).open(&exe).unwrap();
        assert_eq!(Command::new(&exe).spawn().unwrap_err().kind(), ErrorKind::ExecutableFileBusy);
        let writer = thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            drop(open);
        });
        assert_eq!(run(&exe, &[], Duration::from_secs(10)).out, "ok\n");
        writer.join().unwrap();
    }

    #[test]
    fn a_program_that_hangs_is_stopped() {
        let start = Instant::now();
        let r = run(Path::new("/bin/sleep"), &["20"], Duration::from_millis(200));
        assert!(r.stopped && !r.ok);
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn what_a_program_started_stops_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let late = dir.path().join("late");
        let script = format!("(trap '' TERM; sleep 2; echo x > '{}') & wait", late.display());
        assert!(run(Path::new("/bin/sh"), &["-c", &script], Duration::from_millis(200)).stopped);
        thread::sleep(Duration::from_millis(2200));
        assert!(!late.exists());
    }

    #[test]
    fn output_larger_than_a_pipe_does_not_block() {
        let r = run(
            Path::new("/bin/sh"),
            &["-c", "head -c 300000 /dev/zero | tr '\\0' a"],
            Duration::from_secs(20),
        );
        assert!(r.ok);
        assert_eq!(r.out.len(), 300000);
    }
}
