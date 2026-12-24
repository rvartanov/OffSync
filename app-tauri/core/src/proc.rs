//! Run a bundled program: no shell, with a time limit, and stoppable.

use std::io::Read;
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
    let spawned = Command::new(exe)
        .args(args)
        .env("LANG", "en_US.UTF-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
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
                let _ = child.kill();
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
        // A grandchild can keep the pipes open; do not wait for it.
        return Output { stopped, ..Output::default() };
    }
    Output { ok, out: out.join().unwrap_or_default(), err: err.join().unwrap_or_default(), stopped }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_hangs_is_stopped() {
        let start = Instant::now();
        let r = run(Path::new("/bin/sleep"), &["20"], Duration::from_millis(200));
        assert!(r.stopped && !r.ok);
        assert!(start.elapsed() < Duration::from_secs(5));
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
