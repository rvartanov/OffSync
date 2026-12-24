//! Settings, one JSON file for this user.

use crate::files::{relative_folder, sanitize, write_private};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Rule {
    pub name: String,
    pub id: String,
    /// Folder below the sync folder. `source_dir`, a full path, wins when it is set.
    pub rip_dir: String,
    pub source_dir: String,
    /// Folder on the USB player and on the watch.
    pub dest_dir: String,
    pub garmin_dir: String,
    pub enabled: bool,
    pub to_shokz: bool,
    pub to_garmin: bool,
    /// 0 = the choice of the device.
    pub bitrate: u32,
}

impl Default for Rule {
    fn default() -> Self {
        Rule {
            name: String::new(),
            id: String::new(),
            rip_dir: String::new(),
            source_dir: String::new(),
            dest_dir: String::new(),
            garmin_dir: String::new(),
            enabled: true,
            to_shokz: true,
            to_garmin: false,
            bitrate: 0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Device {
    /// `mass` (a USB disk) or `mtp` (a watch).
    pub kind: String,
    pub name: String,
    pub uuid: String,
    pub serial: String,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub volume_name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub volume_uuid: String,
    pub rip_base: String,
    pub auto_eject: bool,
    pub paused: bool,
    pub prune_rip: bool,
    pub language: String,
    pub daily_rip: bool,
    /// Seconds since 1970, as text. Written by a download run only.
    pub last_rip: String,
    pub devices: Vec<Device>,
    pub playlists: Vec<Rule>,
    pub bitrate_shokz: u32,
    pub bitrate_garmin: u32,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            volume_name: String::new(),
            volume_uuid: String::new(),
            rip_base: "~/Music/OffSync".into(),
            auto_eject: true,
            paused: false,
            prune_rip: false,
            language: "nl".into(),
            daily_rip: true,
            last_rip: String::new(),
            devices: vec![],
            playlists: vec![],
            bitrate_shokz: ORIGINAL,
            bitrate_garmin: 192,
        }
    }
}

/// From this bitrate on, the file goes to the player as it was downloaded.
pub const ORIGINAL: u32 = 256;

impl Config {
    /// Bring older settings to the present form.
    pub fn tidy(mut self) -> Self {
        if self.devices.is_empty() && !self.volume_name.is_empty() {
            self.devices.push(Device {
                kind: "mass".into(),
                name: self.volume_name.clone(),
                uuid: self.volume_uuid.clone(),
                serial: String::new(),
                enabled: true,
            });
        }
        self.volume_name.clear();
        self.volume_uuid.clear();
        if self.language != "en" {
            self.language = "nl".into();
        }
        for r in &mut self.playlists {
            if r.garmin_dir.is_empty() {
                r.garmin_dir = r.name.clone();
            }
            r.bitrate = r.bitrate.min(ORIGINAL);
        }
        self.bitrate_shokz = self.bitrate_shokz.clamp(64, ORIGINAL);
        self.bitrate_garmin = self.bitrate_garmin.clamp(64, ORIGINAL);
        self
    }

    pub fn bitrate(&self, rule: &Rule, watch: bool) -> u32 {
        match (rule.bitrate, watch) {
            (0, true) => self.bitrate_garmin,
            (0, false) => self.bitrate_shokz,
            (own, _) => own,
        }
    }

    /// Where the downloads of a playlist live, or nothing for a folder outside the sync folder.
    pub fn rule_dir(&self, rule: &Rule, home: &Path) -> Option<PathBuf> {
        if !rule.source_dir.is_empty() {
            let dir = expand_home(&rule.source_dir, home);
            return dir.is_absolute().then_some(dir);
        }
        let base = expand_home(&self.rip_base, home);
        if !base.is_absolute() {
            return None;
        }
        // A folder that exists under the exact name it was given stays in use.
        let exact = Path::new(&rule.rip_dir);
        let plain = exact.components().all(|c| matches!(c, std::path::Component::Normal(_)));
        if plain && !rule.rip_dir.is_empty() && base.join(exact).is_dir() {
            return Some(base.join(exact));
        }
        relative_folder(&rule.rip_dir).map(|rel| base.join(rel))
    }
}

impl Rule {
    pub fn watch_folder(&self) -> String {
        sanitize(if self.garmin_dir.is_empty() { &self.name } else { &self.garmin_dir })
    }
}

pub fn expand_home(p: &str, home: &Path) -> PathBuf {
    match p {
        "~" => home.to_path_buf(),
        _ => match p.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => PathBuf::from(p),
        },
    }
}

pub struct Store {
    pub path: PathBuf,
    /// Settings of the script that came before the app; read once, never written.
    pub older: PathBuf,
}

impl Store {
    pub fn load(&self) -> Config {
        for path in [&self.path, &self.older] {
            let Ok(text) = fs::read_to_string(path) else {
                continue;
            };
            match serde_json::from_str::<Config>(&text) {
                Ok(cfg) => return cfg.tidy(),
                Err(_) if path == &self.path => {
                    // Keep what cannot be read: the next save would overwrite it.
                    let _ = fs::copy(path, path.with_extension("unreadable.json"));
                    return Config::default();
                }
                Err(_) => {}
            }
        }
        Config::default()
    }

    pub fn save(&self, cfg: &Config) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(cfg).map_err(io::Error::other)?;
        write_private(&self.path, text.as_bytes())
    }

    /// Settings from the window. The time of the last run belongs to the download, not to the window.
    pub fn save_from_window(&self, cfg: Config) -> io::Result<Config> {
        let mut cfg = cfg.tidy();
        cfg.last_rip = self.load().last_rip;
        self.save(&cfg)?;
        Ok(cfg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(dir: &Path) -> Store {
        Store { path: dir.join("app/config.json"), older: dir.join("old.json") }
    }

    #[test]
    fn older_settings_are_taken_over_and_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(dir.path());
        let old = r#"{"volume_name":"PLAYER","volume_uuid":"U-1","auth_file":"x",
            "playlists":[{"name":"Calm","id":"PLx","rip_dir":"Calm","dest_dir":"01-Calm","bitrate":320}]}"#;
        fs::write(&s.older, old).unwrap();
        let cfg = s.load();
        assert_eq!(cfg.devices[0].uuid, "U-1");
        assert_eq!(cfg.playlists[0].garmin_dir, "Calm");
        assert_eq!(cfg.playlists[0].bitrate, ORIGINAL);
        s.save(&cfg).unwrap();
        assert_eq!(s.load(), cfg);
        assert_eq!(fs::read_to_string(&s.older).unwrap(), old);
    }

    #[test]
    fn the_window_does_not_turn_back_the_last_run() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(dir.path());
        let window = s.load();
        s.save(&Config { last_rip: "42".into(), ..Config::default() }).unwrap();
        s.save_from_window(window).unwrap();
        assert_eq!(s.load().last_rip, "42");
    }

    #[test]
    fn unreadable_settings_are_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(dir.path());
        s.save(&Config::default()).unwrap();
        fs::write(&s.path, "{broken").unwrap();
        s.save(&s.load()).unwrap();
        let aside = s.path.with_extension("unreadable.json");
        assert_eq!(fs::read_to_string(aside).unwrap(), "{broken");
    }

    #[test]
    fn a_download_folder_stays_below_the_sync_folder() {
        let cfg = Config::default();
        let home = Path::new("/home/x");
        let rule = |rip: &str, src: &str| Rule {
            rip_dir: rip.into(),
            source_dir: src.into(),
            ..Rule::default()
        };
        assert_eq!(cfg.rule_dir(&rule("A", ""), home).unwrap(), home.join("Music/OffSync/A"));
        assert_eq!(cfg.rule_dir(&rule("../..", ""), home), None);
        assert_eq!(cfg.rule_dir(&rule("", ""), home), None);
        assert_eq!(cfg.rule_dir(&rule("A", "~/Own"), home).unwrap(), home.join("Own"));
    }
}
