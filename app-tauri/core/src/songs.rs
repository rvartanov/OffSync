//! Is this the same song on another service? There is no shared number to go by, so the title, the
//! artists and the length decide. Only a certain match goes by itself.

use crate::files::normalize;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Song {
    /// The number of the song at its own service.
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub seconds: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Sure {
    Certain,
    Probable,
    Doubtful,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Offer {
    pub song: Song,
    pub sure: Sure,
}

/// An addition that does not make it another recording. Everything else in a title counts, so that
/// "(Live)" is never the studio version.
fn says_nothing(extra: &str) -> bool {
    let words = normalize(extra);
    let first = words.split(' ').next().unwrap_or_default();
    ["feat", "ft", "featuring", "with"].contains(&first)
        || words.split(' ').all(|w| {
            ["remaster", "remastered", "album", "version", "explicit", "clean", "digital"]
                .contains(&w)
                || w.len() == 4 && w.bytes().all(|b| b.is_ascii_digit())
        })
}

/// The title without such additions.
fn bare(title: &str) -> String {
    let mut text = title.to_string();
    for (open, close) in [('(', ')'), ('[', ']')] {
        let mut kept = String::new();
        let mut rest = text.as_str();
        while let Some(start) = rest.find(open) {
            let Some(len) = rest[start..].find(close) else {
                break;
            };
            let end = start + len + close.len_utf8();
            let nothing = says_nothing(&rest[start + open.len_utf8()..start + len]);
            // A title that is only an addition is the title.
            let whole = kept.trim().is_empty() && rest[..start].trim().is_empty();
            kept.push_str(if nothing && !whole { &rest[..start] } else { &rest[..end] });
            rest = &rest[end..];
        }
        kept.push_str(rest);
        text = kept;
    }
    if let Some((before, after)) = text.rsplit_once(" - ") {
        if says_nothing(after) && !before.trim().is_empty() {
            text = before.to_string();
        }
    }
    let lower = text.to_lowercase();
    // Lower case can change the length of a text; then the title stays as it is.
    if lower.len() == text.len() {
        let cut = [" feat. ", " ft. ", " featuring "].iter().filter_map(|w| lower.find(w)).min();
        if let Some(before) = cut.and_then(|at| text.get(..at)).filter(|b| !b.trim().is_empty()) {
            text = before.to_string();
        }
    }
    let words = normalize(&text);
    // A title of signs only.
    if words.is_empty() {
        title.trim().to_lowercase()
    } else {
        words
    }
}

fn artists(text: &str) -> BTreeSet<String> {
    let mut text = text.to_lowercase();
    for word in [" feat. ", " ft. ", " featuring ", " and ", " en ", " x ", "&", "+", ";", "/"] {
        text = text.replace(word, ",");
    }
    text.split(',')
        .map(normalize)
        .map(|a| a.strip_prefix("the ").map(String::from).unwrap_or(a))
        .filter(|a| !a.is_empty())
        .collect()
}

fn is_live(song: &Song) -> bool {
    normalize(&format!("{} {}", song.title, song.album)).split(' ').any(|w| w == "live")
}

/// The same title and artist, for a song that lost its number.
pub fn same_name(a: &Song, b: &Song) -> bool {
    bare(&a.title) == bare(&b.title) && !artists(&a.artist).is_disjoint(&artists(&b.artist))
}

/// `None`: another song.
pub fn judge(song: &Song, other: &Song) -> Option<Sure> {
    let (a, b) = (bare(&song.title), bare(&other.title));
    if a.is_empty() || b.is_empty() {
        return None;
    }
    let artist = !artists(&song.artist).is_disjoint(&artists(&other.artist));
    if a != b {
        let within = |a: &str, b: &str| a.split(' ').all(|w| b.split(' ').any(|x| x == w));
        return (artist && (within(&a, &b) || within(&b, &a))).then_some(Sure::Doubtful);
    }
    if !artist {
        return Some(Sure::Doubtful);
    }
    let apart = song.seconds.zip(other.seconds).map(|(x, y)| x.abs_diff(y));
    Some(match apart {
        Some(..=3) if is_live(song) == is_live(other) => Sure::Certain,
        None | Some(..=15) => Sure::Probable,
        _ => Sure::Doubtful,
    })
}

/// The songs that can be it, the best first.
pub fn offers(song: &Song, found: Vec<Song>) -> Vec<Offer> {
    let mut seen = BTreeSet::new();
    let mut list: Vec<Offer> = found
        .into_iter()
        .filter(|other| seen.insert(other.id.clone()))
        .filter_map(|other| Some(Offer { sure: judge(song, &other)?, song: other }))
        .collect();
    list.sort_by_key(|o| o.sure);
    list
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn song(id: &str, title: &str, artist: &str, seconds: u32) -> Song {
        Song {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            seconds: Some(seconds),
        }
    }
    fn sure(a: (&str, &str, u32), b: (&str, &str, u32)) -> Option<Sure> {
        judge(&song("1", a.0, a.1, a.2), &song("2", b.0, b.1, b.2))
    }

    #[test]
    fn small_differences_are_the_same_song() {
        for (a, b) in [
            (("Éxample (feat. Person B)", "Band A", 200), ("Example", "Band A, Person B", 202)),
            (("One Way - Remastered 2011", "The Band", 200), ("One way", "Band", 199)),
            (("Again (2009 Remaster)", "A & B", 100), ("Again", "B en C", 100)),
            (("Song feat. C", "A", 100), ("Song", "A ft. C", 100)),
            (("(With You)", "A", 100), ("With You", "A", 100)),
            (("1999", "A", 100), ("1999", "A", 100)),
            (("!!!", "A", 100), ("!!!", "A", 100)),
        ] {
            assert_eq!(sure(a, b), Some(Sure::Certain), "{a:?} {b:?}");
        }
    }

    #[test]
    fn another_recording_is_never_certain() {
        let studio = ("Example", "Band A", 200);
        for other in [
            ("Example (Live)", "Band A", 200),
            ("Example - Remix", "Band A", 200),
            ("Example (Karaoke Version)", "Band A", 200),
            ("Example", "Cover Band", 200),
            ("Example", "Band A", 210),
            ("Example", "Band A", 400),
            ("Example, Part Two", "Band A", 200),
        ] {
            assert_ne!(sure(studio, other), Some(Sure::Certain), "{other:?}");
        }
        assert_eq!(sure(studio, ("Something", "Band A", 200)), None);
        let mut live = song("2", "Example", "Band A", 200);
        live.album = "Live in Exampletown".into();
        assert_eq!(judge(&song("1", "Example", "Band A", 200), &live), Some(Sure::Probable));
        live.seconds = None;
        assert_eq!(judge(&song("1", "Example", "Band A", 200), &live), Some(Sure::Probable));
    }

    #[test]
    fn the_best_comes_first() {
        let found = vec![
            song("a", "Example (Live)", "Band A", 200),
            song("b", "Other", "Band A", 200),
            song("c", "Example", "Band A", 201),
        ];
        let list = offers(&song("1", "Example", "Band A", 200), found);
        assert_eq!(list.iter().map(|o| o.song.id.as_str()).collect::<Vec<_>>(), ["c", "a"]);
    }
}
