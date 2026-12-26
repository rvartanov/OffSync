//! The downloads of a playlist: which file belongs to which song.

use crate::config::Config;
use crate::files::{audio_files, file_name, is_audio_name, normalize, write_private};
use crate::local;
use crate::ytm::Track;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const INDEX: &str = ".shokz-sync-index.json";

/// Kept in the folder itself. Two playlists may share one folder.
#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Index {
    /// Listed id to file name.
    pub files: BTreeMap<String, String>,
    /// Playlist id to its songs, in order, as last seen.
    pub playlists: BTreeMap<String, Vec<String>>,
    /// Files that count as made by OffSync: what it downloaded, and in its own folder also songs of
    /// a playlist that were there already. Only these are ever removed.
    pub made: BTreeSet<String>,
    /// Listed id to "artist - title", to show also what is not there yet.
    pub names: BTreeMap<String, String>,
    /// File name to what the file was before OffSync put a cover in it.
    pub covered: BTreeMap<String, Covered>,
    /// Listed id to how often its cover was looked for; at `LOOKS` that is over.
    pub looked: BTreeMap<String, u8>,
}

pub const LOOKS: u8 = 3;

/// A cover makes the file larger, but not another song: a device that has it needs no new copy.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Covered {
    pub size: u64,
    pub rate: u32,
    /// The size with the cover. With any other size this is about another file.
    pub now: u64,
}

/// A song of a rule, for the page.
#[derive(Serialize, Debug, PartialEq)]
pub struct Listed {
    pub name: String,
    /// Is it on this computer?
    pub here: bool,
}

/// The songs of a rule in their order, as last seen.
pub fn songs_of(cfg: &Config, id: &str, home: &Path) -> Vec<Listed> {
    let Some(rule) = cfg.playlists.iter().find(|r| r.id == id) else {
        return vec![];
    };
    let Some(dir) = cfg.rule_dir(rule, home) else {
        return vec![];
    };
    if !rule.is_folder() {
        return Index::load(&dir).songs(id, &dir);
    }
    let files = local::songs(&dir).unwrap_or_default();
    files.iter().map(|p| Listed { name: stem_of(&file_name(p)), here: true }).collect()
}

fn stem_of(name: &str) -> String {
    Path::new(name).file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

impl Index {
    pub fn load(dir: &Path) -> Self {
        let mut index: Index = fs::read_to_string(dir.join(INDEX))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        // The list decides what is removed, so it can only name music in this folder.
        let plain = |n: &String| is_audio_name(n) && !n.contains(['/', '\\', '\0']);
        index.files.retain(|_, n| plain(n));
        index.made.retain(plain);
        index
    }

    pub fn save(&self, dir: &Path) -> io::Result<()> {
        let text = serde_json::to_string(self).map_err(io::Error::other)?;
        write_private(&dir.join(INDEX), text.as_bytes())
    }

    /// No playlist has its downloads here any more, so this list can go too.
    pub fn forget(&self, dir: &Path) -> io::Result<()> {
        if self.playlists.is_empty() {
            return match fs::remove_file(dir.join(INDEX)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        self.save(dir)
    }

    /// Record the playlist as it is now and forget songs that no playlist here has any more.
    /// Returns the files of those songs that are in `made`.
    pub fn update(&mut self, playlist: &str, tracks: &[Track]) -> Vec<String> {
        let now: Vec<String> = tracks.iter().map(|t| t.video_id.clone()).collect();
        let before = self.playlists.insert(playlist.into(), now).unwrap_or_default();
        self.names.extend(tracks.iter().map(|t| (t.video_id.clone(), t.display())));
        let used: HashSet<&String> = self.playlists.values().flatten().collect();
        self.names.retain(|id, _| used.contains(id));
        self.looked.retain(|id, _| used.contains(id));
        let gone: Vec<String> = before.into_iter().filter(|id| !used.contains(id)).collect();
        let names: Vec<String> = gone.iter().filter_map(|id| self.files.remove(id)).collect();
        let still: HashSet<&String> = self.files.values().collect();
        names.into_iter().filter(|n| !still.contains(n) && self.made.contains(n)).collect()
    }

    /// A song without a name and without a file is left out: a list of an earlier version has no
    /// names, and the next look at the playlist gives them.
    fn songs(&self, playlist: &str, dir: &Path) -> Vec<Listed> {
        let ids = self.playlists.get(playlist).into_iter().flatten();
        ids.filter_map(|id| {
            let file = self.files.get(id).filter(|n| dir.join(n).is_file());
            let name = self.names.get(id).cloned().or_else(|| Some(stem_of(file?)))?;
            Some(Listed { name, here: file.is_some() })
        })
        .collect()
    }

    /// The files of a playlist as last seen, for when YouTube cannot be asked.
    pub fn last_seen(&self, playlist: &str, dir: &Path) -> Option<Vec<PathBuf>> {
        let ids = self.playlists.get(playlist)?;
        let mut seen = HashSet::new();
        Some(
            ids.iter()
                .filter_map(|id| self.files.get(id))
                .filter(|n| seen.insert(n.as_str()))
                .map(|n| dir.join(n))
                .filter(|p| p.is_file())
                .collect(),
        )
    }
}

/// Is this the file of the song, under a name that differs a little? The title has to be the same,
/// and with an artist in the name, one of the two has all words of the other.
pub fn is_song(stem: &str, t: &Track) -> bool {
    let title = normalize(&t.title);
    if title.is_empty() {
        return false;
    }
    if normalize(stem) == title {
        return true;
    }
    let stem = stem.replace(['–', '—'], "-");
    let artist = normalize(&t.artist);
    let within = |a: &str, b: &str| a.split(' ').all(|w| b.split(' ').any(|x| x == w));
    stem.match_indices(" - ").any(|(i, sep)| {
        let before = normalize(&stem[..i]);
        normalize(&stem[i + sep.len()..]) == title
            && (artist.is_empty()
                || !before.is_empty() && (within(&before, &artist) || within(&artist, &before)))
    })
}

/// Find the file of each song: by the index, then by "artist - title", then by a name that differs a
/// little, when exactly one file, not of another song, has it.
pub fn match_existing(tracks: &[Track], dir: &Path, index: &Index) -> HashMap<String, PathBuf> {
    let files = audio_files(dir);
    let stem = |p: &Path| normalize(&p.file_stem().unwrap_or_default().to_string_lossy());
    let by_name: HashMap<String, &PathBuf> = files.iter().map(|f| (stem(f), f)).collect();
    let mut out: HashMap<String, PathBuf> = HashMap::new();
    for t in tracks {
        let known = index.files.get(&t.video_id).map(|n| dir.join(n));
        let found = known
            .filter(|p| p.is_file())
            .or_else(|| by_name.get(&normalize(&t.display())).map(|p| p.to_path_buf()));
        if let Some(p) = found {
            out.insert(t.video_id.clone(), p);
        }
    }
    let of_others: HashSet<String> = index.files.values().cloned().collect();
    let mut taken: HashSet<PathBuf> = out.values().cloned().collect();
    for t in tracks {
        if out.contains_key(&t.video_id) {
            continue;
        }
        let mut candidates = files
            .iter()
            .filter(|p| is_song(&p.file_stem().unwrap_or_default().to_string_lossy(), t))
            .filter(|p| !taken.contains(*p) && !of_others.contains(&file_name(p)));
        if let (Some(p), None) = (candidates.next().cloned(), candidates.next()) {
            taken.insert(p.clone());
            out.insert(t.video_id.clone(), p);
        }
    }
    out
}

/// The files of these songs in the order of the playlist, each once.
pub fn in_order(tracks: &[Track], found: &HashMap<String, PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    tracks
        .iter()
        .filter_map(|t| found.get(&t.video_id))
        .filter(|p| seen.insert(p.as_path()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Rule;

    fn track(id: &str, artist: &str, title: &str) -> Track {
        Track { video_id: id.into(), artist: artist.into(), title: title.into() }
    }
    fn folder(names: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for n in names {
            fs::write(dir.path().join(n), "x").unwrap();
        }
        dir
    }

    #[test]
    fn the_page_gets_every_song_of_a_rule_in_order() {
        let home = folder(&[]);
        let dir = home.path().join("Music/OffSync/Calm");
        fs::create_dir_all(dir.join("Album")).unwrap();
        for name in ["old.m4a", "Album/deep.mp3"] {
            fs::write(dir.join(name), "x").unwrap();
        }
        let rule = |id: &str, source: &str| Rule {
            id: id.into(),
            rip_dir: "Calm".into(),
            source_dir: source.into(),
            ..Rule::default()
        };
        let cfg = Config {
            playlists: vec![rule("PL-a", ""), rule("folder:b", "~/Music/OffSync/Calm")],
            ..Config::default()
        };
        let song = |name: &str, here| Listed { name: name.into(), here };
        // From before OffSync kept names.
        let old = r#"{"files":{"b":"old.m4a"},"playlists":{"PL-a":["c","b"]}}"#;
        fs::write(dir.join(INDEX), old).unwrap();
        assert_eq!(songs_of(&cfg, "PL-a", home.path()), [song("old", true)]);
        let mut index = Index::load(&dir);
        index.update("PL-a", &[track("c", "Band", "Away"), track("b", "Band", "There")]);
        index.save(&dir).unwrap();
        let now = [song("Band - Away", false), song("Band - There", true)];
        assert_eq!(songs_of(&cfg, "PL-a", home.path()), now);
        index.update("PL-a", &[track("b", "Band", "There")]);
        assert_eq!(index.names.len(), 1);
        assert_eq!(
            songs_of(&cfg, "folder:b", home.path()),
            [song("deep", true), song("old", true)]
        );
        assert_eq!(songs_of(&cfg, "PL-unknown", home.path()), []);
    }

    #[test]
    fn a_song_with_the_same_title_by_another_artist_is_not_the_same_song() {
        let dir = folder(&["Band A - Intro.m4a"]);
        let tracks = [track("a", "Band A", "Intro"), track("b", "Band B", "Intro")];
        let found = match_existing(&tracks, dir.path(), &Index::default());
        assert_eq!(found.len(), 1);
        assert!(found.contains_key("a"));
        assert!(match_existing(&tracks[1..], dir.path(), &Index::default()).is_empty());
    }

    #[test]
    fn a_file_of_a_song_in_another_playlist_is_not_taken() {
        let dir = folder(&["Band A - Intro.m4a"]);
        let mut index = Index::default();
        index.files.insert("a".into(), "Band A - Intro.m4a".into());
        let found = match_existing(&[track("b", "Band B", "Intro")], dir.path(), &index);
        assert!(found.is_empty());
    }

    #[test]
    fn a_file_named_a_little_differently_is_reused() {
        let dir = folder(&["Band A, Guest - Morning (Official Audio).m4a"]);
        let found =
            match_existing(&[track("a", "Band A", "Morning")], dir.path(), &Index::default());
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn a_file_whose_name_only_ends_in_the_title_is_another_song() {
        let dir = folder(&["Somebody - I Love.m4a", "Somebody - Love.m4a"]);
        let found = match_existing(&[track("a", "Band", "Love")], dir.path(), &Index::default());
        assert!(found.is_empty());
    }

    #[test]
    fn two_playlists_in_one_folder_do_not_remove_each_others_songs() {
        let mut index = Index::default();
        for id in ["a", "b", "c"] {
            index.files.insert(id.into(), format!("{id}.m4a"));
            index.made.insert(format!("{id}.m4a"));
        }
        let of = |ids: &[&str]| ids.iter().map(|i| track(i, "x", i)).collect::<Vec<_>>();
        assert!(index.update("P1", &of(&["a", "b", "c"])).is_empty());
        assert!(index.update("P2", &of(&["b"])).is_empty());
        assert_eq!(index.update("P1", &of(&["a"])), ["c.m4a"]);
        assert_eq!(index.update("P2", &of(&["a"])), ["b.m4a"]);
    }

    #[test]
    fn a_list_from_an_earlier_version_gives_nothing_to_remove() {
        let dir = folder(&[]);
        fs::write(
            dir.path().join(INDEX),
            r#"{"files":{"a":"a.m4a","b":"b.m4a","c":"../c.m4a"},"playlists":{"P1":["a","b"]},
                "made":["../b.m4a"]}"#,
        )
        .unwrap();
        let mut index = Index::load(dir.path());
        assert!(!index.files.contains_key("c") && index.made.is_empty());
        // Which of these were there before OffSync is not known.
        assert!(index.update("P1", &[track("a", "x", "a")]).is_empty());
    }
}
