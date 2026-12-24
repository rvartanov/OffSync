//! What has to change on a player. Pure decisions; `usb` and `mtp` carry them out.
//!
//! The rule that matters: only files that OffSync put there are ever removed. A list of those is
//! kept (on a USB player next to the music, for a watch in the app's own folder). A file from before
//! that list counts as ours when a file of the same name is in the download folder.

use crate::files::{is_audio_name, same_name_key};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

/// How a file on the player was made, so that a change of source or bitrate is noticed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Made {
    pub source: u64,
    /// 0 = copied as it is.
    pub bitrate: u32,
    pub size: u64,
}

/// Name on the player to how it was made.
pub type Ours = BTreeMap<String, Made>;

#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    pub source: PathBuf,
    pub name: String,
    pub source_size: u64,
    /// 0 = copy as it is.
    pub bitrate: u32,
    pub estimate: u64,
}

#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    /// Names on the player, exactly as they are there.
    pub remove: Vec<String>,
    pub copy: Vec<Wanted>,
    /// Bytes to write, and bytes that become free first.
    pub writes: u64,
    pub frees: u64,
    pub same: usize,
    /// Music in the folder that is not ours. It stays.
    pub others: usize,
}

/// `present`: name and size of what is on the player. `known`: names in the download folder.
/// `remove`: false when it is not certain what the playlist holds.
pub fn plan(
    wanted: &[Wanted],
    present: &[(String, u64)],
    ours: &Ours,
    known: &[String],
    remove: bool,
) -> Plan {
    let mut plan = Plan::default();
    let there: HashMap<String, u64> = present.iter().map(|(n, s)| (same_name_key(n), *s)).collect();
    let made: HashMap<String, &Made> = ours.iter().map(|(n, m)| (same_name_key(n), m)).collect();
    let known: HashSet<String> = known.iter().map(|n| same_name_key(n)).collect();
    let mut names = HashSet::new();
    for w in wanted {
        let key = same_name_key(&w.name);
        if !names.insert(key.clone()) {
            continue;
        }
        let size = there.get(&key).copied();
        let fresh = match (size, made.get(&key)) {
            (None, _) => false,
            (Some(size), Some(m)) => {
                m.size == size && m.source == w.source_size && m.bitrate == w.bitrate
            }
            (Some(size), None) => w.bitrate == 0 && size == w.source_size,
        };
        if fresh {
            plan.same += 1;
            continue;
        }
        plan.writes += w.estimate;
        plan.frees += size.unwrap_or(0);
        plan.copy.push(w.clone());
    }
    for (name, size) in present {
        let key = same_name_key(name);
        if names.contains(&key) || !is_audio_name(name) {
            continue;
        }
        if !made.contains_key(&key) && !known.contains(&key) {
            plan.others += 1;
        } else if remove {
            plan.remove.push(name.clone());
            plan.frees += size;
        }
    }
    plan
}

/// Bytes that are missing on the player, with a little room to spare; 0 when it fits.
pub fn shortage(plan: &Plan, free: u64) -> u64 {
    const SPARE: u64 = 20_000_000;
    if plan.writes == 0 {
        return 0;
    }
    (plan.writes + SPARE).saturating_sub(free + plan.frees)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(name: &str, size: u64, bitrate: u32) -> Wanted {
        Wanted {
            source: PathBuf::from("/src").join(name),
            name: name.into(),
            source_size: size,
            bitrate,
            estimate: size,
        }
    }
    fn on(names: &[(&str, u64)]) -> Vec<(String, u64)> {
        names.iter().map(|(n, s)| (n.to_string(), *s)).collect()
    }

    #[test]
    fn music_that_is_not_ours_stays() {
        let ours = Ours::from([("old.m4a".into(), Made { source: 1, bitrate: 0, size: 1 })]);
        let p = plan(
            &[wanted("a.m4a", 5, 0)],
            &on(&[("old.m4a", 1), ("own.mp3", 9), ("before.m4a", 2), ("cover.jpg", 1)]),
            &ours,
            &["before.m4a".into()],
            true,
        );
        assert_eq!(p.remove, ["old.m4a", "before.m4a"]);
        assert_eq!(p.others, 1);
        assert_eq!((p.writes, p.frees), (5, 3));
    }

    #[test]
    fn nothing_is_removed_when_the_playlist_is_uncertain() {
        let p = plan(
            &[wanted("a.m4a", 5, 0)],
            &on(&[("b.m4a", 1)]),
            &Ours::new(),
            &["b.m4a".into()],
            false,
        );
        assert!(p.remove.is_empty());
    }

    #[test]
    fn the_same_name_in_other_letters_is_not_copied_again() {
        let p = plan(
            &[wanted("Étude.m4a", 5, 0)],
            &on(&[("E\u{301}TUDE.M4A", 5)]),
            &Ours::new(),
            &["Étude.m4a".into()],
            true,
        );
        assert_eq!((p.same, p.copy.len(), p.remove.len()), (1, 0, 0));
    }

    #[test]
    fn another_bitrate_is_copied_again_once() {
        let made = |bitrate| Ours::from([("a.m4a".into(), Made { source: 9, bitrate, size: 4 })]);
        let there = on(&[("a.m4a", 4)]);
        let w = [wanted("a.m4a", 9, 128)];
        assert_eq!(plan(&w, &there, &made(192), &[], true).copy.len(), 1);
        assert_eq!(plan(&w, &there, &made(128), &[], true).copy.len(), 0);
    }

    #[test]
    fn room_counts_what_becomes_free() {
        let mut p = Plan { writes: 100_000_000, frees: 30_000_000, ..Plan::default() };
        assert_eq!(shortage(&p, 90_000_000), 0);
        assert_eq!(shortage(&p, 80_000_000), 10_000_000);
        p.writes = 0;
        assert_eq!(shortage(&p, 0), 0);
    }
}
