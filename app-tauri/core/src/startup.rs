//! Start OffSync when the user signs in to the computer. One file of this user, no service and no
//! administrator: a launch agent on macOS, an autostart entry on Linux. When the app is gone, the launch
//! agent removes itself at the next sign-in, and a desktop skips the autostart entry.

use crate::proc::run;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Tells OffSync to start without a window.
pub const BACKGROUND: &str = "--background";
const LABEL: &str = "nl.megavibe.offsync.start";
/// `$1` is the program and `$2` the file itself; as arguments, so that no path is read as code.
const SCRIPT: &str = r#"if [ -x "$1" ]; then exec "$1" --background; else rm -f -- "$2"; fi"#;

pub struct Startup {
    mac: bool,
    file: PathBuf,
    program: PathBuf,
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Did the user switch it off in the settings of macOS?
fn is_disabled(print_disabled: &str) -> bool {
    print_disabled.lines().filter_map(|l| l.split_once("=>")).any(|(label, state)| {
        label.trim() == format!("\"{LABEL}\"") && ["disabled", "true"].contains(&state.trim())
    })
}

impl Startup {
    /// `config`: the folder for settings of programs, for Linux.
    pub fn new(home: &Path, config: &Path, program: PathBuf) -> Self {
        Self::on(cfg!(target_os = "macos"), home, config, program)
    }

    fn on(mac: bool, home: &Path, config: &Path, program: PathBuf) -> Self {
        let file = if mac {
            home.join("Library/LaunchAgents").join(format!("{LABEL}.plist"))
        } else {
            config.join("autostart/offsync.desktop")
        };
        Startup { mac, file, program }
    }

    /// `None` for a path that such a file cannot hold.
    fn content(&self) -> Option<String> {
        let (program, file) = (self.program.to_str()?, self.file.to_str()?);
        // From a disk image, or the place where macOS runs a new download: gone at the next sign-in.
        let passing = self.mac
            && (program.starts_with("/Volumes/") || program.contains("/AppTranslocation/"));
        if passing
            || !self.program.is_absolute()
            || [program, file].iter().any(|p| p.contains(char::is_control))
        {
            return None;
        }
        if !self.mac {
            // No script here: desktops do not agree on how these signs are written.
            if program.contains(['"', '`', '$', '\\']) {
                return None;
            }
            let exec = program.replace('%', "%%");
            return Some(format!(
                "[Desktop Entry]\nType=Application\nName=OffSync\nTryExec={program}\n\
                 Exec=\"{exec}\" {BACKGROUND}\nTerminal=false\n"
            ));
        }
        let args = ["/bin/sh", "-c", SCRIPT, "offsync", program, file];
        let args: String = args.iter().map(|a| format!("<string>{}</string>\n", xml(a))).collect();
        Some(format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
             \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\"><dict>\n\
             <key>Label</key><string>{LABEL}</string>\n\
             <key>AssociatedBundleIdentifiers</key><string>nl.megavibe.offsync</string>\n\
             <key>ProgramArguments</key><array>\n{args}</array>\n\
             <key>RunAtLoad</key><true/>\n\
             <key>LimitLoadToSessionType</key><string>Aqua</string>\n\
             <key>ProcessType</key><string>Interactive</string>\n\
             </dict></plist>\n"
        ))
    }

    fn launchctl(&self, args: &[&str]) -> String {
        run(Path::new("/bin/launchctl"), args, Duration::from_secs(10)).out
    }

    /// The real state: also off when the user switched it off in the system, or when the file
    /// starts another copy of the app.
    pub fn is_on(&self) -> bool {
        let there = fs::read_to_string(&self.file).ok();
        if there.is_none() || there != self.content() {
            return false;
        }
        let user = format!("gui/{}", rustix::process::getuid().as_raw());
        !(self.mac && is_disabled(&self.launchctl(&["print-disabled", &user])))
    }

    /// Bring a file that an earlier version made for this same program up to date. One that the user
    /// switched off in the desktop stays off.
    pub fn renew(&self) {
        let (Ok(there), Some(content), Some(program)) =
            (fs::read_to_string(&self.file), self.content(), self.program.to_str())
        else {
            return;
        };
        let off = ["Hidden=true", "X-GNOME-Autostart-enabled=false"];
        let ours = there.contains(&xml(program)) || there.contains(program);
        if ours && there != content && !there.lines().any(|l| off.contains(&l.trim())) {
            let _ = fs::write(&self.file, content);
        }
    }

    pub fn set(&self, on: bool) -> io::Result<()> {
        if !on {
            return match fs::remove_file(&self.file) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let content = self.content().ok_or_else(|| io::Error::other("path of the app"))?;
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(&self.file, content)?;
        if self.mac {
            let agent = format!("gui/{}/{LABEL}", rustix::process::getuid().as_raw());
            self.launchctl(&["enable", &agent]);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn startup(dir: &Path, program: &str) -> Startup {
        Startup::on(false, dir, &dir.join("config"), dir.join(program))
    }

    #[test]
    fn the_switch_shows_what_the_system_has() {
        let dir = tempfile::tempdir().unwrap();
        let s = startup(dir.path(), "offsync");
        assert!(!s.is_on());
        s.set(false).unwrap();
        s.set(true).unwrap();
        assert!(s.is_on());
        assert!(!startup(dir.path(), "another-copy").is_on());
        // What a desktop adds when the user switches it off there.
        let text = fs::read_to_string(&s.file).unwrap();
        fs::write(&s.file, format!("{text}Hidden=true\n")).unwrap();
        assert!(!s.is_on());
        s.set(true).unwrap();
        s.set(false).unwrap();
        assert!(!s.file.exists());
    }

    #[test]
    fn a_file_of_an_earlier_version_is_renewed_but_not_switched_on() {
        let dir = tempfile::tempdir().unwrap();
        let s = startup(dir.path(), "offsync");
        s.renew();
        assert!(!s.file.exists());
        s.set(true).unwrap();
        let text = fs::read_to_string(&s.file).unwrap();
        fs::write(&s.file, text.replace("Terminal=false", "Terminal=true")).unwrap();
        startup(dir.path(), "another-copy").renew();
        assert!(!s.is_on());
        s.renew();
        assert!(s.is_on());
        fs::write(&s.file, format!("{text}Hidden=true\n")).unwrap();
        s.renew();
        assert!(!s.is_on());
    }

    #[test]
    fn it_starts_the_app_and_cleans_up_when_the_app_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let name = "Off $(touch hacked) \"Sync\" & `x` 100%";
        let s = Startup::on(true, dir.path(), dir.path(), dir.path().join(name));
        fs::create_dir_all(s.file.parent().unwrap()).unwrap();
        fs::write(&s.file, s.content().unwrap()).unwrap();
        let run_it = || {
            let (program, file) = (s.program.to_str().unwrap(), s.file.to_str().unwrap());
            run(
                Path::new("/bin/sh"),
                &["-c", SCRIPT, "offsync", program, file],
                Duration::from_secs(10),
            )
        };
        fs::write(&s.program, "#!/bin/sh\necho \"started $*\"\n").unwrap();
        fs::set_permissions(&s.program, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(run_it().out.trim(), format!("started {BACKGROUND}"));
        assert!(s.file.exists());
        fs::remove_file(&s.program).unwrap();
        run_it();
        assert!(!s.file.exists());
    }

    #[test]
    fn a_path_is_written_as_text_in_both_files() {
        let on = |p: &str| Startup::on(false, Path::new("/h"), Path::new("/c"), p.into()).content();
        assert!(on("/a b/5%")
            .unwrap()
            .contains("TryExec=/a b/5%\nExec=\"/a b/5%%\" --background\n"));
        assert!(on("/a$b").is_none() && on("/a\"b").is_none());
        let mac = Startup::on(true, Path::new("/h"), Path::new("/c"), "/A <&> B/OffSync".into());
        assert!(mac.content().unwrap().contains("<string>/A &lt;&amp;&gt; B/OffSync</string>"));
        assert!(mac.file.ends_with("Library/LaunchAgents/nl.megavibe.offsync.start.plist"));
        let bad = Startup::on(true, Path::new("/h"), Path::new("/c"), "/a\nb".into());
        assert!(bad.content().is_none());
        let image = "/Volumes/OffSync/OffSync.app/Contents/MacOS/OffSync";
        let image = Startup::on(true, Path::new("/h"), Path::new("/c"), image.into());
        assert!(image.content().is_none());
    }

    #[test]
    fn switched_off_in_macos_is_off() {
        let out = |state: &str| format!("disabled services = {{\n\t\"{LABEL}\" => {state}\n}}");
        assert!(is_disabled(&out("disabled")) && is_disabled(&out("true")));
        assert!(!is_disabled(&out("enabled")) && !is_disabled("\t\"other\" => disabled"));
    }
}
