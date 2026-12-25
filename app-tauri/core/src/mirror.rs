//! What has to change on a player. Pure decisions; `usb` and `mtp` carry them out.
//!
//! The rule that matters: only files that OffSync put there are ever removed or replaced. A list of
//! those is kept (on a USB player next to the music, for a watch in the app's own folder). Without a
//! list nothing on the player is ours.

use crate::files::{is_audio_name, same_name_key, same_stem_key};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

/// How a file on the player was made, so that a change of source or bitrate is noticed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Made {
    /// Size of the download; 0 = not known, or not finished.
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
    /// Of `same`: were there already, not put there by this install. They stay.
    pub found: usize,
    /// The largest file to write.
    pub largest: u64,
    /// Music in the folder that is not ours. It stays.
    pub others: usize,
    /// Songs that are not copied, because a file that is not ours has the name.
    pub blocked: usize,
}

/// What a sync may do besides adding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct May {
    /// False when it is not certain what the playlist holds.
    pub remove: bool,
    /// Make a song again when only the bitrate changed.
    pub convert: bool,
}

/// Put what is about to be written on the list, so that it is ours also after a break.
pub fn claim(ours: &mut Ours, copy: &[Wanted]) {
    let keys: HashSet<String> = ours.keys().map(|n| same_name_key(n)).collect();
    for w in copy.iter().filter(|w| !keys.contains(&same_name_key(&w.name))) {
        ours.insert(w.name.clone(), Made { source: 0, bitrate: 0, size: 0 });
    }
}

/// Take off the list what was not written after all. A half file can be there of what was `begun`.
pub fn unclaim(ours: &mut Ours, begun: &HashSet<String>) {
    ours.retain(|n, m| m.size > 0 || begun.contains(n));
}

/// `present`: name and size of what is on the player. `keep`: names, without extension, of songs that
/// are in the playlist but have no download now.
pub fn plan(
    wanted: &[Wanted],
    present: &[(String, u64)],
    ours: &Ours,
    keep: &[String],
    may: May,
) -> Plan {
    let mut plan = Plan::default();
    let there: HashMap<String, u64> = present.iter().map(|(n, s)| (same_name_key(n), *s)).collect();
    // Another size than OffSync wrote: someone else put another file there.
    let made: HashMap<String, &Made> = ours
        .iter()
        .map(|(n, m)| (same_name_key(n), m))
        .filter(|(k, m)| m.size == 0 || there.get(k).is_none_or(|s| *s == m.size))
        .collect();
    let keep: HashSet<String> = keep.iter().map(|n| same_name_key(n)).collect();
    let mut names = HashSet::new();
    // What becomes smaller goes first: it makes room for the rest.
    let (mut smaller, mut rest) = (vec![], vec![]);
    for w in wanted {
        let key = same_name_key(&w.name);
        if !names.insert(key.clone()) {
            continue;
        }
        let size = there.get(&key).copied();
        let fresh = match (size, made.get(&key)) {
            (None, _) => false,
            (Some(_), Some(m)) if m.source != 0 => {
                m.source == w.source_size && (m.bitrate == w.bitrate || !may.convert)
            }
            // As it is now, or as it was before it got a cover.
            (Some(size), _) => w.bitrate == 0 && (size == w.source_size || size == w.estimate),
        };
        if fresh {
            plan.same += 1;
            plan.found += usize::from(!made.contains_key(&key));
            continue;
        }
        if size.is_some() && !made.contains_key(&key) {
            plan.blocked += 1;
            continue;
        }
        plan.writes += w.estimate;
        plan.largest = plan.largest.max(w.estimate);
        plan.frees += size.unwrap_or(0);
        if size.is_some_and(|s| s >= w.estimate) { &mut smaller } else { &mut rest }
            .push(w.clone());
    }
    plan.copy = smaller;
    plan.copy.append(&mut rest);
    for (name, size) in present {
        let key = same_name_key(name);
        if names.contains(&key) || !is_audio_name(name) {
            continue;
        }
        // Without a size it was never finished, and it could be another file by now.
        if made.get(&key).is_none_or(|m| m.size == 0) {
            plan.others += 1;
        } else if may.remove && !keep.contains(&same_stem_key(name)) {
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
    // On a disk the old file goes only after the new one is there.
    (plan.writes + SPARE.max(plan.largest)).saturating_sub(free + plan.frees)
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
    const ALL: May = May { remove: true, convert: true };
    fn on(names: &[(&str, u64)]) -> Vec<(String, u64)> {
        names.iter().map(|(n, s)| (n.to_string(), *s)).collect()
    }

    fn made(source: u64, bitrate: u32, size: u64) -> Made {
        Made { source, bitrate, size }
    }

    #[test]
    fn music_that_is_not_ours_stays() {
        let ours = Ours::from([("old.m4a".into(), made(1, 0, 1))]);
        let there = on(&[("old.m4a", 1), ("own.mp3", 9), ("cover.jpg", 1)]);
        let p = plan(&[wanted("a.m4a", 5, 0)], &there, &ours, &[], ALL);
        assert_eq!(p.remove, ["old.m4a"]);
        assert_eq!(p.others, 1);
        assert_eq!((p.writes, p.frees), (5, 1));
    }

    #[test]
    fn a_file_that_is_not_ours_is_not_replaced() {
        let there = on(&[("A.m4a", 9), ("b.m4a", 5)]);
        let w = [wanted("a.m4a", 5, 0), wanted("b.m4a", 5, 0)];
        let p = plan(&w, &there, &Ours::new(), &[], ALL);
        assert_eq!((p.blocked, p.same, p.found, p.copy.len(), p.remove.len()), (1, 1, 1, 0, 0));
    }

    #[test]
    fn a_song_with_a_cover_is_known_also_when_the_list_was_lost() {
        let covered = Wanted { estimate: 6, ..wanted("a.m4a", 5, 0) };
        for size in [5, 6] {
            for ours in [Ours::new(), Ours::from([("a.m4a".into(), made(0, 0, 0))])] {
                let p =
                    plan(std::slice::from_ref(&covered), &on(&[("a.m4a", size)]), &ours, &[], ALL);
                assert_eq!((p.same, p.copy.len(), p.blocked), (1, 0, 0));
            }
        }
    }

    #[test]
    fn a_file_of_ours_that_was_replaced_by_hand_is_not_ours_any_more() {
        let ours = Ours::from([("a.m4a".into(), made(5, 0, 5)), ("b.m4a".into(), made(5, 0, 5))]);
        let there = on(&[("a.m4a", 7), ("b.m4a", 7)]);
        let p = plan(&[wanted("a.m4a", 5, 0)], &there, &ours, &[], ALL);
        assert_eq!((p.blocked, p.others, p.copy.len(), p.remove.len()), (1, 1, 0, 0));
    }

    #[test]
    fn what_was_only_going_to_be_written_is_not_removed() {
        let mut ours = Ours::new();
        claim(&mut ours, &[wanted("b.m4a", 5, 0)]);
        let p = plan(&[wanted("a.m4a", 5, 0)], &on(&[("b.m4a", 5)]), &ours, &[], ALL);
        assert_eq!((p.remove.len(), p.others), (0, 1));
    }

    #[test]
    fn another_bitrate_for_new_songs_only_leaves_the_others() {
        let ours = Ours::from([("a.m4a".into(), made(9, 192, 4))]);
        let w = [wanted("a.m4a", 9, 128), wanted("b.m4a", 9, 128)];
        let may = May { convert: false, ..ALL };
        let p = plan(&w, &on(&[("a.m4a", 4)]), &ours, &[], may);
        assert_eq!((p.same, p.copy.len(), p.copy[0].name.as_str()), (1, 1, "b.m4a"));
        // Another download is made again all the same.
        let p = plan(&[wanted("a.m4a", 8, 128)], &on(&[("a.m4a", 4)]), &ours, &[], may);
        assert_eq!(p.copy.len(), 1);
    }

    #[test]
    fn a_song_without_a_download_stays_on_the_player() {
        let ours = Ours::from([("b.m4a".into(), made(1, 0, 1)), ("c.m4a".into(), made(1, 0, 1))]);
        let there = on(&[("b.m4a", 1), ("c.m4a", 1)]);
        let p = plan(&[wanted("a.m4a", 5, 0)], &there, &ours, &["B".into()], ALL);
        assert_eq!(p.remove, ["c.m4a"]);
    }

    #[test]
    fn what_was_being_written_at_a_break_is_ours_and_made_again() {
        let mut ours = Ours::new();
        claim(&mut ours, &[wanted("a.m4a", 5, 128), wanted("b.m4a", 5, 0)]);
        let there = on(&[("a.m4a", 4), ("b.m4a", 5)]);
        let w = [wanted("a.m4a", 5, 128), wanted("b.m4a", 5, 0)];
        let p = plan(&w, &there, &ours, &[], ALL);
        assert_eq!((p.copy.len(), p.same, p.blocked), (1, 1, 0));
        unclaim(&mut ours, &HashSet::from(["b.m4a".to_string()]));
        assert_eq!(ours.keys().collect::<Vec<_>>(), ["b.m4a"]);
    }

    #[test]
    fn nothing_is_removed_when_the_playlist_is_uncertain() {
        let ours = Ours::from([("b.m4a".into(), made(1, 0, 1))]);
        let p = plan(
            &[wanted("a.m4a", 5, 0)],
            &on(&[("b.m4a", 1)]),
            &ours,
            &[],
            May { remove: false, ..ALL },
        );
        assert!(p.remove.is_empty());
    }

    #[test]
    fn the_same_name_in_other_letters_is_not_copied_again() {
        let there = on(&[("E\u{301}TUDE.M4A", 5)]);
        let ours = Ours::from([("E\u{301}TUDE.M4A".into(), made(5, 0, 5))]);
        let p = plan(&[wanted("Étude.m4a", 5, 0)], &there, &ours, &[], ALL);
        assert_eq!((p.same, p.copy.len(), p.remove.len()), (1, 0, 0));
    }

    #[test]
    fn another_bitrate_is_copied_again_once() {
        let ours = |bitrate| Ours::from([("a.m4a".into(), made(9, bitrate, 4))]);
        let there = on(&[("a.m4a", 4)]);
        let w = [wanted("a.m4a", 9, 128)];
        assert_eq!(plan(&w, &there, &ours(192), &[], ALL).copy.len(), 1);
        assert_eq!(plan(&w, &there, &ours(128), &[], ALL).copy.len(), 0);
    }

    #[test]
    fn room_counts_what_becomes_free() {
        let mut p = Plan { writes: 100_000_000, frees: 30_000_000, ..Plan::default() };
        assert_eq!(shortage(&p, 90_000_000), 0);
        assert_eq!(shortage(&p, 80_000_000), 10_000_000);
        p.largest = 30_000_000;
        assert_eq!(shortage(&p, 90_000_000), 10_000_000);
        p.writes = 0;
        assert_eq!(shortage(&p, 0), 0);
    }
}
