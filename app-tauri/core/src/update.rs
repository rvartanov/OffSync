//! Put a newer OffSync in the place of this one (macOS). The new app is only used when it has the same
//! signature as the one that runs, so a file that somebody else put at the release does nothing.

use crate::i18n::Msg;
use crate::proc::run;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(300);
const NAME: &str = "OffSync.app";
const NEW: &str = ".OffSync-new.app";
const OLD: &str = ".OffSync-old.app";

/// Process, `open`, the app, and the places for the new and the old one.
const START: &str = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done
start() { for i in 1 2 3 4 5; do "$1" "$2" && return 0; sleep 1; done; return 1; }
start "$2" "$3" && exit
mv "$3" "$4" && mv "$5" "$3" && start "$2" "$3""#;

pub struct Update {
    /// The app that runs.
    app: PathBuf,
    /// Private folder for the download.
    work: PathBuf,
    /// Programs of macOS.
    tools: PathBuf,
}

/// The app that this program is a part of. `None` when it runs from a disk image, or from the
/// hidden copy that macOS makes of an app that was never moved: that place cannot be renewed.
fn app_of(exe: &Path) -> Option<PathBuf> {
    let app = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app"))?;
    let odd = app.starts_with("/Volumes")
        || app.components().any(|c| c.as_os_str() == "AppTranslocation");
    (!odd).then(|| app.to_path_buf())
}

impl Update {
    pub fn new(exe: &Path, data: &Path) -> Option<Self> {
        Some(Update { app: app_of(exe)?, work: data.join("update"), tools: "/usr/bin".into() })
    }

    fn beside(&self, name: &str) -> PathBuf {
        self.app.with_file_name(name)
    }

    /// What this app is signed with. Only a certificate says who made it: without one the
    /// signature is of this one build.
    fn signer(&self) -> Option<String> {
        let app = self.app.to_string_lossy();
        let r = run(&self.tools.join("codesign"), &["-d", "-r-", &app], LIMIT);
        let who = r.out.lines().find_map(|l| l.split_once("designated => "))?.1.trim().to_string();
        (r.ok && who.contains("certificate")).then_some(who)
    }

    /// Get the new version and check it. After this only `replace` is left to do.
    /// `fetch` writes a file of the release to a path.
    pub fn prepare(
        &self,
        version: &str,
        fetch: &dyn Fn(&str, &Path) -> io::Result<()>,
    ) -> Result<(), Msg> {
        let signer = self.signer().ok_or_else(|| Msg::new("update.not_signed"))?;
        self.clean();
        let done = self.stage(version, &signer, fetch);
        let _ = fs::remove_dir_all(&self.work);
        if done.is_none() {
            let _ = fs::remove_dir_all(self.beside(NEW));
            return Err(Msg::new("update.failed").with("version", version));
        }
        Ok(())
    }

    fn stage(
        &self,
        version: &str,
        signer: &str,
        fetch: &dyn Fn(&str, &Path) -> io::Result<()>,
    ) -> Option<()> {
        let tool = |name: &str, args: &[&str]| run(&self.tools.join(name), args, LIMIT);
        let (image, sum) = (self.work.join("OffSync.dmg"), self.work.join("OffSync.dmg.sha256"));
        let disk = self.work.join("disk");
        fs::create_dir_all(&disk).ok()?;
        fetch("OffSync.dmg.sha256", &sum).ok()?;
        fetch("OffSync.dmg", &image).ok()?;
        let said = fs::read_to_string(&sum).ok()?;
        let said = said.split_whitespace().next()?.to_lowercase();
        let (image, disk_path) = (image.to_string_lossy(), disk.to_string_lossy());
        let is = tool("shasum", &["-a", "256", &image]);
        if !is.ok || is.out.split_whitespace().next()? != said {
            return None;
        }
        let new = self.beside(NEW);
        let new_path = new.to_string_lossy();
        let attach =
            ["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint", &disk_path, &image];
        if !tool("hdiutil", &attach).ok {
            return None;
        }
        let copied = tool("ditto", &[&disk.join(NAME).to_string_lossy(), &new_path]).ok;
        if !tool("hdiutil", &["detach", &disk_path]).ok {
            tool("hdiutil", &["detach", "-force", &disk_path]);
        }
        // The copy is checked, not the image: nothing can change it in between.
        let needs = format!("={signer}");
        let same = ["--verify", "--deep", "--strict", "-R", &needs, &new_path];
        if !copied || !tool("codesign", &same).ok {
            return None;
        }
        // An older app with the same signature is no update.
        let info = new.join("Contents/Info");
        let told = tool("defaults", &["read", &info.to_string_lossy(), "OffSyncVersion"]);
        (told.ok && told.out.trim() == version).then_some(())
    }

    /// The new app takes the place of this one. The old one goes at the next start.
    pub fn replace(&self) -> io::Result<()> {
        let old = self.beside(OLD);
        if old.exists() {
            fs::remove_dir_all(&old)?;
        }
        fs::rename(&self.app, &old)?;
        fs::rename(self.beside(NEW), &self.app).inspect_err(|_| {
            let _ = fs::rename(&old, &self.app);
        })
    }

    /// Start the app again as soon as this process has ended. When macOS does not start the new one,
    /// the old one comes back.
    pub fn start_after(&self, process: u32) -> io::Result<()> {
        use std::os::unix::process::CommandExt;
        std::process::Command::new("/bin/sh")
            .args(["-c", START, "sh", &process.to_string()])
            .arg(self.tools.join("open"))
            .args([&self.app, &self.beside(NEW), &self.beside(OLD)])
            .process_group(0)
            .spawn()
            .map(|_| ())
    }

    /// Remove what an earlier update left.
    pub fn clean(&self) {
        // Only when somebody opened the old one by hand.
        if self.app.ends_with(OLD) || self.app.ends_with(NEW) {
            return;
        }
        let disk = self.work.join("disk");
        if disk.exists() {
            let args = ["detach", "-force", &disk.to_string_lossy()];
            run(&self.tools.join("hdiutil"), &args, LIMIT);
        }
        for left in [self.beside(NEW), self.beside(OLD), self.work.clone()] {
            let _ = fs::remove_dir_all(left);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const SIGNER: &str = "identifier \"made.up\" and certificate leaf = H\"aa\"";

    /// Stand-ins for the programs of macOS. An app says in `signer` who made it.
    fn world(dir: &Path) -> Update {
        let tools = dir.join("tools");
        fs::create_dir_all(&tools).unwrap();
        for (name, does) in [
            ("shasum", "[ \"$1\" = -a ] && echo \"$(cat \"$3\")  $3\"".to_string()),
            ("hdiutil", format!("[ $1 = detach ] || cp -R '{}/image/.' \"$6\"", dir.display())),
            ("ditto", "cp -R \"$1\" \"$2\"".into()),
            (
                "codesign",
                "[ $1 = -d ] && { echo \"designated => $(cat \"$3/signer\")\"; exit 0; }\n\
                 [ \"$5\" = \"=$(cat \"$6/signer\")\" ]"
                    .into(),
            ),
            ("defaults", "cat \"$2.version\"".into()),
        ] {
            let path = tools.join(name);
            fs::write(&path, format!("#!/bin/sh\n{does}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        app(&dir.join("Apps/OffSync.app"), SIGNER, "1.0.0");
        app(&dir.join("image/OffSync.app"), SIGNER, "1.1.0");
        Update { app: dir.join("Apps/OffSync.app"), work: dir.join("data/update"), tools }
    }

    fn app(path: &Path, signer: &str, version: &str) {
        fs::create_dir_all(path.join("Contents")).unwrap();
        fs::write(path.join("signer"), signer).unwrap();
        fs::write(path.join("Contents/Info.version"), version).unwrap();
    }

    fn version(update: &Update) -> String {
        fs::read_to_string(update.app.join("Contents/Info.version")).unwrap()
    }

    fn good(name: &str, to: &Path) -> io::Result<()> {
        fs::write(to, if name.ends_with("sha256") { "abc  OffSync.dmg" } else { "abc" })
    }

    #[test]
    fn a_newer_app_takes_the_place_of_this_one() {
        let dir = tempfile::tempdir().unwrap();
        let update = world(dir.path());
        update.prepare("1.1.0", &good).unwrap();
        // Until then nothing changes.
        assert_eq!(version(&update), "1.0.0");
        update.replace().unwrap();
        assert_eq!(version(&update), "1.1.0");
        update.clean();
        let left: Vec<_> = fs::read_dir(dir.path().join("Apps")).unwrap().flatten().collect();
        assert_eq!((left.len(), update.work.exists()), (1, false));
    }

    #[test]
    fn anything_that_is_not_right_leaves_the_app_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let update = world(dir.path());
        let image = dir.path().join("image/OffSync.app");
        let refused = |why: &str, version: &str, fetch: &dyn Fn(&str, &Path) -> io::Result<()>| {
            let said = update.prepare(version, fetch).unwrap_err();
            assert_eq!(said.key, why);
            assert!(!update.beside(NEW).exists() && !update.work.exists());
            assert!(update.replace().is_err());
            assert_eq!(self::version(&update), "1.0.0");
        };
        refused("update.failed", "1.1.0", &|_, _| Err(io::ErrorKind::TimedOut.into()));
        refused("update.failed", "1.1.0", &|name, to| {
            fs::write(to, if name.ends_with("sha256") { "abc" } else { "other" })
        });
        // An older app under a new number.
        refused("update.failed", "1.2.0", &good);
        fs::write(image.join("signer"), "identifier \"made.up\" and certificate leaf = H\"bb\"")
            .unwrap();
        refused("update.failed", "1.1.0", &good);
        // Built without a certificate: then it cannot be known who made the new one.
        for app in [&image, &update.app] {
            fs::write(app.join("signer"), "cdhash H\"cc\"").unwrap();
        }
        refused("update.not_signed", "1.1.0", &good);
    }

    #[test]
    fn the_old_app_comes_back_when_the_new_one_does_not_start() {
        let dir = tempfile::tempdir().unwrap();
        let update = world(dir.path());
        let open = update.tools.join("open");
        let does = "[ \"$(cat \"$1/Contents/Info.version\")\" = 1.0.0 ] && touch \"$1/started\"";
        fs::write(&open, format!("#!/bin/sh\n{does}\n")).unwrap();
        fs::set_permissions(&open, fs::Permissions::from_mode(0o755)).unwrap();
        update.prepare("1.1.0", &good).unwrap();
        update.replace().unwrap();
        // A process that has ended.
        let mut ended = std::process::Command::new("true").spawn().unwrap();
        ended.wait().unwrap();
        update.start_after(ended.id()).unwrap();
        for _ in 0..150 {
            if update.app.join("started").exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(
            (version(&update).as_str(), update.app.join("started").exists()),
            ("1.0.0", true)
        );
    }

    #[test]
    fn only_an_app_in_a_lasting_place_can_be_renewed() {
        let of = |p: &str| app_of(Path::new(p));
        assert_eq!(
            of("/Applications/OffSync.app/Contents/MacOS/OffSync"),
            Some("/Applications/OffSync.app".into())
        );
        assert_eq!(of("/Volumes/OffSync/OffSync.app/Contents/MacOS/OffSync"), None);
        assert_eq!(
            of("/private/var/x/AppTranslocation/1/d/OffSync.app/Contents/MacOS/OffSync"),
            None
        );
        assert_eq!(of("/home/person-a/offsync/offsync"), None);
    }
}
