//! Where everything is: the folders of the app and the programs it brings along.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// The folders of this install.
#[derive(Clone, Debug)]
pub struct Env {
    pub home: PathBuf,
    /// Private folder of the app.
    pub data: PathBuf,
    /// Folders with the bundled programs, first match wins.
    pub bins: Vec<PathBuf>,
}

pub fn is_executable(p: &Path) -> bool {
    fs::metadata(p).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
}

/// The versions of `deps.json`, which the build script checks by checksum.
const DEPS: &str = include_str!("../../deps.json");

pub fn bundled_version(name: &str) -> String {
    serde_json::from_str::<serde_json::Value>(DEPS)
        .ok()
        .and_then(|v| v.pointer(&format!("/{name}/version"))?.as_str().map(String::from))
        .unwrap_or_default()
}

impl Env {
    fn own_downloader(&self) -> PathBuf {
        self.data.join("bin").join("yt-dlp")
    }

    pub fn bundled(&self, name: &str) -> Option<PathBuf> {
        self.bins.iter().map(|b| b.join(name)).find(|p| is_executable(p))
    }

    /// The program by this name. Only the downloader can be newer than the app: YouTube changes
    /// more often than OffSync does.
    pub fn tool(&self, name: &str) -> Option<PathBuf> {
        let own = self.own_downloader();
        if name == "yt-dlp" && is_executable(&own) {
            return Some(own);
        }
        self.bundled(name)
    }

    /// A copy of the downloader that may update itself; the bundled one stays as it is.
    pub fn updatable_downloader(&self) -> Option<PathBuf> {
        let own = self.own_downloader();
        if !is_executable(&own) {
            let bundled = self.bundled("yt-dlp")?;
            fs::create_dir_all(own.parent()?).ok()?;
            fs::copy(bundled, &own).ok()?;
        }
        Some(own)
    }

    /// After an update of the app the bundled downloader can be the newer one.
    pub fn drop_older_downloader(&self, own_version: &str) {
        // Versions are dates, such as 2026.01.31, so they compare as text.
        if own_version < bundled_version("yt-dlp").as_str() {
            let _ = fs::remove_file(self.own_downloader());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn only_the_downloader_can_be_replaced_from_the_app_folder() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env {
            home: dir.path().into(),
            data: dir.path().join("data"),
            bins: vec![dir.path().join("bundle")],
        };
        for name in ["yt-dlp", "ffmpeg"] {
            program(&dir.path().join("bundle").join(name));
            program(&dir.path().join("data/bin").join(name));
        }
        assert!(env.tool("yt-dlp").unwrap().starts_with(&env.data));
        assert!(env.tool("ffmpeg").unwrap().starts_with(&env.bins[0]));
        env.drop_older_downloader("2020.01.01");
        assert!(env.tool("yt-dlp").unwrap().starts_with(&env.bins[0]));
    }
}
