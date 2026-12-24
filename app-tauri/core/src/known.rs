//! What OffSync remembers of devices that may not be connected: which folders it filled there, and
//! how much room they had. Losing this list only means that nothing is removed once.

use crate::files::{same_name_key, write_private};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Filled {
    pub playlist: String,
    /// Size of what OffSync put there.
    pub bytes: u64,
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

impl Known {
    pub fn load(path: PathBuf) -> Self {
        let text = fs::read_to_string(&path).unwrap_or_default();
        Known { path, data: Mutex::new(serde_json::from_str(&text).unwrap_or_default()) }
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

    pub fn fill(&self, device: &str, folder: &str, playlist: &str, bytes: u64) {
        let filled = Filled { playlist: playlist.into(), bytes };
        self.change(|d| {
            d.folders.insert(key(device, folder), filled);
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
        known.fill("d1", "Étude", "PL-a", 5);
        known.saw("d1", Room { free: 1, total: 2 });
        let again = Known::load(path.clone());
        assert_eq!(again.filled("d1", "E\u{301}TUDE").unwrap().bytes, 5);
        assert_eq!(again.filled("d2", "Étude"), None);
        assert_eq!(again.room("d1").unwrap().total, 2);
        again.forget("d1", "étude");
        assert_eq!(Known::load(path).filled("d1", "Étude"), None);
    }
}
