//! Which install this is, and what it remembers of devices that may not be connected: which folders it filled there, and
//! how much room they had. Losing this list only means that nothing is removed once.

use crate::config::FEED;
use crate::files::{same_name_key, write_private};
use crate::usb::Owner;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Filled {
    pub playlist: String,
    /// The folder as it is written. Empty when an earlier version filled it.
    pub folder: String,
    /// Size of what OffSync put there.
    pub bytes: u64,
    /// How many songs those are. 0 with a size is from an earlier version: then it is not known.
    pub songs: u32,
    /// Only for a podcast: the names of its files, because all podcasts share one folder.
    pub names: Vec<String>,
    /// Only for a podcast: what it is called in those names. It stays the same once it is chosen.
    pub label: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Room {
    pub free: u64,
    pub total: u64,
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
#[serde(default)]
struct Data {
    /// A made-up number. A list on a player is of this install only when it carries it.
    install: String,
    /// This install came after a version whose lists do not carry a number.
    older: bool,
    folders: BTreeMap<String, Filled>,
    room: BTreeMap<String, Room>,
}

pub struct Known {
    path: PathBuf,
    data: Mutex<Data>,
}

fn key(device: &str, folder: &str) -> String {
    format!("{device}/{}", same_name_key(folder))
}

/// Under this name a podcast is known in the folder that it shares. No folder can have it.
pub fn show(folder: &str, podcast: &str) -> String {
    format!("{folder}/{podcast}")
}

pub fn made_up_number() -> String {
    let mut bytes = [0u8; 8];
    // Without it the number is not saved as a good one, and nothing on a player counts as ours.
    let read = fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes));
    match read {
        Ok(()) => bytes.iter().map(|b| format!("{b:02x}")).collect(),
        Err(_) => format!("unknown-{}", std::process::id()),
    }
}

impl Known {
    pub fn load(path: PathBuf) -> Self {
        let text = fs::read_to_string(&path).unwrap_or_default();
        let known =
            Known { path, data: Mutex::new(serde_json::from_str(&text).unwrap_or_default()) };
        let plain = |id: &str| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit());
        let install = known.lock().install.clone();
        if !plain(&install) {
            known.change(|d| d.install = made_up_number());
        }
        known
    }

    /// The settings are of an earlier version, so its lists on a player are ours too.
    pub fn follow_older_version(&self) {
        self.change(|d| d.older = true);
    }

    pub fn owner(&self) -> Owner {
        let data = self.lock();
        Owner { install: data.install.clone(), older: data.older }
    }

    fn lock(&self) -> MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn change(&self, work: impl FnOnce(&mut Data)) {
        let mut data = self.lock();
        let before = data.clone();
        work(&mut data);
        if *data == before {
            return;
        }
        if let Ok(text) = serde_json::to_string(&*data) {
            let _ = write_private(&self.path, text.as_bytes());
        }
    }

    pub fn filled(&self, device: &str, folder: &str) -> Option<Filled> {
        self.lock().folders.get(&key(device, folder)).cloned()
    }

    /// The folder on this device that has the music of a playlist.
    pub fn folder_of(&self, device: &str, playlist: &str) -> Option<String> {
        let start = format!("{device}/");
        let data = self.lock();
        let mut of = data.folders.iter().filter(|(k, _)| k.starts_with(&start));
        let found = of.find(|(_, f)| f.playlist == playlist && !f.folder.is_empty());
        found.map(|(_, f)| f.folder.clone())
    }

    pub fn fill(&self, device: &str, folder: &str, playlist: &str, (bytes, songs): (u64, u32)) {
        let (playlist, folder_name) = (playlist.into(), folder.into());
        let filled = Filled { playlist, folder: folder_name, bytes, songs, ..Filled::default() };
        self.change(|d| {
            d.folders.insert(key(device, folder), filled);
        });
    }

    /// What of the folder with podcasts is of one podcast: name and size of its files. Size 0: it is
    /// about to come.
    pub fn fill_show(&self, device: &str, folder: &str, podcast: &str, files: &[(String, u64)]) {
        let filled = Filled {
            playlist: podcast.into(),
            folder: String::new(),
            bytes: files.iter().map(|f| f.1).sum(),
            songs: files.iter().filter(|f| f.1 > 0).count() as u32,
            names: files.iter().map(|f| f.0.clone()).collect(),
            label: String::new(),
        };
        self.change(|d| {
            let entry = d.folders.entry(key(device, &show(folder, podcast))).or_default();
            *entry = Filled { label: std::mem::take(&mut entry.label), ..filled };
        });
    }

    pub fn name_show(&self, device: &str, folder: &str, podcast: &str, label: &str) {
        self.change(|d| {
            let entry = d.folders.entry(key(device, &show(folder, podcast))).or_default();
            (entry.playlist, entry.label) = (podcast.into(), label.into());
        });
    }

    /// The podcasts that have files in this folder, also those without a rule now.
    pub fn shows(&self, device: &str, folder: &str) -> Vec<Filled> {
        let start = key(device, &show(folder, FEED));
        let data = self.lock();
        data.folders.iter().filter(|(k, _)| k.starts_with(&start)).map(|(_, f)| f.clone()).collect()
    }

    /// Only another size: what is there of OffSync now, after the user took something off.
    pub fn resize(&self, device: &str, folder: &str, (bytes, songs): (u64, u32)) {
        self.change(|d| {
            if let Some(filled) = d.folders.get_mut(&key(device, folder)) {
                (filled.bytes, filled.songs) = (bytes, songs);
            }
        });
    }

    pub fn forget(&self, device: &str, folder: &str) {
        self.change(|d| {
            d.folders.remove(&key(device, folder));
        });
    }

    pub fn room(&self, device: &str) -> Option<Room> {
        self.lock().room.get(device).copied()
    }

    pub fn saw(&self, device: &str, room: Room) {
        self.change(|d| {
            d.room.insert(device.into(), room);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_still_known_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("known.json");
        let known = Known::load(path.clone());
        known.fill("d1", "Étude", "PL-a", (5, 1));
        known.saw("d1", Room { free: 1, total: 2 });
        let again = Known::load(path.clone());
        assert_eq!(again.owner().install, known.owner().install);
        assert_ne!(
            Known::load(dir.path().join("other.json")).owner().install,
            known.owner().install
        );
        assert_eq!(again.filled("d1", "E\u{301}TUDE").unwrap().bytes, 5);
        assert_eq!(again.filled("d2", "Étude"), None);
        assert_eq!(again.room("d1").unwrap().total, 2);
        again.forget("d1", "étude");
        assert_eq!(Known::load(path).filled("d1", "Étude"), None);
    }
}
