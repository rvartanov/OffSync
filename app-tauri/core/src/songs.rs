//! Is this the same song on another service? There is no shared number to go by, so the title, the
//! artists and the length decide. A match that is doubtful waits for the user; the others go by themselves.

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
    /// Goes by itself too: the same song, perhaps of another release.
    Probable,
    /// Another recording, or perhaps another song.
    Doubtful,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Offer {
    pub song: Song,
    pub sure: Sure,
}

/// Another recording of the same song. A word in an addition to the title, and what it says.
const KINDS: &[(&str, &str)] = &[
    ("live", "live"),
    ("unplugged", "live"),
    ("concert", "live"),
    ("remix", "remix"),
    ("rmx", "remix"),
    ("remixed", "remix"),
    ("bootleg", "remix"),
    ("mashup", "remix"),
    ("rework", "remix"),
    ("dub", "remix"),
    ("extended", "extended"),
    ("acoustic", "acoustic"),
    ("akoestisch", "acoustic"),
    ("stripped", "acoustic"),
    ("instrumental", "instrumental"),
    ("karaoke", "karaoke"),
    ("cover", "cover"),
    ("tribute", "cover"),
    ("originally", "cover"),
    ("demo", "demo"),
    ("boosted", "boosted"),
    ("8d", "boosted"),
    ("sped", "speed"),
    ("nightcore", "speed"),
    ("slowed", "slow"),
    ("orchestral", "orchestral"),
    ("symphonic", "orchestral"),
    ("acapella", "voice"),
    ("cappella", "voice"),
    ("reprise", "reprise"),
    // Sung again years later.
    ("taylors", "again"),
    ("rerecorded", "again"),
    // As normalize() writes "karaoke" and "cover" in Japanese, and "karaoke" in Korean.
    ("カラオケ", "karaoke"),
    ("カハー", "cover"),
    ("노래방", "karaoke"),
    ("turkish", "turkish"),
    ("spanish", "spanish"),
    ("french", "french"),
    ("german", "german"),
    ("italian", "italian"),
    ("english", "english"),
    ("japanese", "japanese"),
    ("korean", "korean"),
    ("arabic", "arabic"),
    ("dutch", "dutch"),
    ("portuguese", "portuguese"),
    ("hindi", "hindi"),
];

/// Words that only say how the same recording was released.
const RELEASE: [&str; 24] = [
    "remaster",
    "remastered",
    "album",
    "single",
    "version",
    "versie",
    "explicit",
    "clean",
    "digital",
    "radio",
    "edit",
    "mix",
    "original",
    "mono",
    "stereo",
    "bonus",
    "track",
    "official",
    "video",
    "music",
    "audio",
    "lyric",
    "lyrics",
    "visualizer",
];

/// And these, next to "version".
const SHORT: [&str; 14] = [
    "the",
    "uk",
    "us",
    "lp",
    "film",
    "movie",
    "soundtrack",
    "inch",
    "full",
    "short",
    "long",
    "studio",
    "deluxe",
    "extended",
];

/// Who plays along. YouTube writes "feat." in the language of the user: "met" in Dutch.
const GUESTS: [&str; 6] = ["feat", "ft", "featuring", "with", "met", "prod"];

fn words(text: &str) -> Vec<String> {
    let all = normalize(&text.replace(['\'', '’', '`', '´'], "").replace('&', " and "));
    all.split(' ').filter(|w| !w.is_empty()).map(String::from).collect()
}

/// A title as it is compared: without "and", and in Latin letters, because one service writes a
/// name in its own script and the other does not.
fn key(text: &str) -> String {
    let kept: Vec<String> =
        words(text).into_iter().filter(|w| !["and", "en", "n"].contains(&w.as_str())).collect();
    let latin = deunicode::deunicode(&kept.join(" ")).to_lowercase();
    latin.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_year(word: &str) -> bool {
    word.len() == 4 && word.bytes().all(|b| b.is_ascii_digit())
}

/// What a title says, taken apart.
#[derive(Default)]
struct Title {
    /// Without what only says something about the release or the guests.
    full: String,
    /// The same, when the title begins with the number of the song on the album.
    numbered: String,
    /// The same names for it: without any addition, and each side of "title - translation".
    names: BTreeSet<String>,
    /// The two sides of "one - two". A video is often called "Artist - Title".
    sides: Vec<String>,
    kinds: BTreeSet<&'static str>,
    guests: String,
    /// "Part 2", when an addition says so.
    part: String,
}

fn take_apart(title: &str) -> Title {
    let mut out = Title::default();
    // The parts between brackets, and what is left.
    let mut rest = String::new();
    let mut additions: Vec<String> = Vec::new();
    let mut depth = 0;
    for c in title.chars() {
        match c {
            '(' | '[' | '（' | '【' => {
                depth += 1;
                if depth == 1 {
                    additions.push(String::new());
                    rest.push(' ');
                    continue;
                }
            }
            ')' | ']' | '）' | '】' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    continue;
                }
            }
            _ => {}
        }
        match additions.last_mut().filter(|_| depth > 0) {
            Some(a) => a.push(c),
            None => rest.push(c),
        }
    }
    // A title that is only an addition is the title.
    if key(&rest).is_empty() && !additions.is_empty() {
        rest = additions.remove(0);
    }
    let mut main = rest.clone();
    let mut sides: Vec<&str> = rest.split(" - ").collect();
    while sides.len() > 1 {
        let last = words(sides[sides.len() - 1]);
        let says = |w: &String| {
            RELEASE.contains(&w.as_str()) || is_year(w) || KINDS.iter().any(|k| k.0 == w)
        };
        if !last.iter().any(says) {
            break;
        }
        additions.push(sides.pop().unwrap_or_default().to_string());
        main = sides.join(" - ");
    }
    let lower = main.to_lowercase();
    // Lower case can change the length of a text; then the title stays as it is.
    if lower.len() == main.len() {
        let cut =
            [" feat. ", " feat ", " ft. ", " featuring "].iter().filter_map(|w| lower.find(w));
        if let Some(at) = cut.min().filter(|at| *at > 0 && main.is_char_boundary(*at)) {
            additions.push(main[at..].to_string());
            main.truncate(at);
        }
    }
    let mut full = main.clone();
    for a in &additions {
        let w = words(a);
        let Some(first) = w.first() else { continue };
        if GUESTS.contains(&first.as_str()) {
            out.guests.push_str(&format!("{},", w[1..].join(" ")));
            // For names with a sign in them, such as "A/B".
            out.guests.push_str(&format!("{},", a.trim().split_once(' ').map_or("", |x| x.1)));
            continue;
        }
        if w.iter().any(|x| {
            ["part", "pt", "vol", "volume", "act", "deel", "chapter"].contains(&x.as_str())
        }) {
            out.part = numerals(&w.join(" ")).join(" ");
        }
        let kinds = KINDS.iter().filter(|(word, _)| w.iter().any(|x| x == word));
        let before = out.kinds.len();
        out.kinds.extend(kinds.map(|k| k.1));
        // "(Example Version)": sung or played otherwise, unless it is only about the release.
        let version =
            |x: &String| ["version", "versie", "versione", "versao"].contains(&x.as_str());
        let release = |x: &String| {
            RELEASE.contains(&x.as_str())
                || SHORT.contains(&x.as_str())
                || x.bytes().all(|b| b.is_ascii_digit())
        };
        if out.kinds.len() == before && w.iter().any(version) && !w.iter().all(release) {
            out.kinds.insert("version");
        }
        if !w.iter().all(|x| RELEASE.contains(&x.as_str()) || is_year(x)) {
            full.push_str(&format!(" {a}"));
        }
    }
    out.full = key(&full);
    out.names.insert(key(&main));
    let mut numbered = String::new();
    // "07 - Title", as some albums number their songs.
    let digits = main.trim_start_matches(|c: char| c.is_ascii_digit());
    if main.len() - digits.len() <= 2 && digits.len() < main.len() {
        if let Some(name) = digits.trim_start().strip_prefix(['-', '.']) {
            out.names.insert(key(name));
            numbered = key(name);
        }
    }
    if let [one, two] = &main.split(" - ").collect::<Vec<_>>()[..] {
        out.sides = vec![key(one), key(two)];
        out.names.extend(out.sides.iter().cloned());
    }
    out.numbered = numbered;
    out.names.retain(|n| !n.is_empty());
    // A title of signs only.
    if out.full.is_empty() {
        out.full = title.trim().to_lowercase();
        out.names.insert(out.full.clone());
    }
    out
}

fn artists(text: &str) -> BTreeSet<String> {
    let whole = key(text).replace(' ', "");
    let mut text = text.to_lowercase();
    for word in [
        " feat. ",
        " ft. ",
        " featuring ",
        " with ",
        " and ",
        " en ",
        " x ",
        " vs. ",
        "&",
        "+",
        ";",
        "/",
    ] {
        text = text.replace(word, ",");
    }
    // "AC/DC" and "ACDC" are the same name.
    let mut all = BTreeSet::from([whole]);
    // "Name (the same name in another script)": both count.
    for part in text.split([',', '(', ')', '（', '）', '、']) {
        let name = key(part);
        all.insert(name.strip_prefix("the ").map(String::from).unwrap_or(name));
    }
    all.retain(|a| !a.is_empty());
    all
}

fn is_live(song: &Song, title: &Title) -> bool {
    let album = words(&song.album);
    title.kinds.contains("live")
        || album.last().is_some_and(|w| w == "live")
        || album.windows(2).any(|w| {
            w[0] == "live" && ["at", "in", "from", "on", "version"].contains(&w[1].as_str())
        })
}

fn numerals(name: &str) -> Vec<&str> {
    const WORDS: [&str; 18] = [
        "i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "one", "two", "three", "four", "five",
        "een", "twee", "drie", "vier", "vijf",
    ];
    let is = |w: &&str| WORDS.contains(w) || w.bytes().any(|b| b.is_ascii_digit());
    name.split(' ').filter(is).collect()
}

/// Nearly the same spelling, but never "Part 1" for "Part 2".
fn nearly(a: &str, b: &str) -> bool {
    let (x, y): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let longest = x.len().max(y.len());
    if !(6..=200).contains(&longest) || numerals(a) != numerals(b) {
        return false;
    }
    let mut row: Vec<usize> = (0..=y.len()).collect();
    for (i, c) in x.iter().enumerate() {
        let mut before = row[0];
        row[0] = i + 1;
        for (j, d) in y.iter().enumerate() {
            let change = before + usize::from(c != d);
            before = row[j + 1];
            row[j + 1] = change.min(row[j] + 1).min(before + 1);
        }
    }
    row[y.len()] * 100 <= longest * 15
}

#[derive(Clone, Copy, PartialEq)]
enum Who {
    Same,
    /// Nearly the same name, or the title says it: "Artist - Title".
    Close,
    /// One name in Latin letters and one in another script: it can be the same.
    Unclear,
    Other,
}

fn who(song: &Song, a: &Title, other: &Song, b: &Title) -> Who {
    let main = (artists(&song.artist), artists(&other.artist));
    let mut all = (main.0.clone(), main.1.clone());
    all.0.extend(artists(&a.guests));
    all.1.extend(artists(&b.guests));
    if !main.0.is_disjoint(&all.1) || !main.1.is_disjoint(&all.0) {
        return Who::Same;
    }
    // "Band" and "Band Orchestra", or a small difference in spelling.
    let begins = |x: &String, y: &String| x.len() > 3 && y.starts_with(&format!("{x} "));
    let close = |x: &String| main.1.iter().any(|y| begins(x, y) || begins(y, x) || nearly(x, y));
    if main.0.iter().any(close)
        || a.sides.iter().any(|x| main.1.contains(x))
        || b.sides.iter().any(|x| main.0.contains(x))
    {
        return Who::Close;
    }
    let latin = |s: &str| !normalize(s).chars().any(|c| c.is_alphabetic() && !c.is_ascii());
    if latin(&song.artist) != latin(&other.artist) {
        Who::Unclear
    } else {
        Who::Other
    }
}

/// The same title and artist, for a song that lost its number.
pub fn same_name(a: &Song, b: &Song) -> bool {
    let (x, y) = (take_apart(&a.title), take_apart(&b.title));
    x.full == y.full && matches!(who(a, &x, b, &y), Who::Same | Who::Close)
}

/// What to look for: the first artist, and the title without additions.
pub fn plain(song: &Song) -> (String, String) {
    let title = song.title.split(['(', '[']).next().unwrap_or_default().trim();
    let title = title.split(" - ").next().unwrap_or(title);
    let artist = song.artist.split([',', '&', '(']).next().unwrap_or_default().trim();
    let title = if title.is_empty() { &song.title } else { title };
    (artist.to_string(), title.to_string())
}

/// `None`: another song.
pub fn judge(song: &Song, other: &Song) -> Option<Sure> {
    let (mut a, mut b) = (take_apart(&song.title), take_apart(&other.title));
    // "Karaoke Band", "A Tribute To": then the artist says what kind it is.
    for (title, artist) in [(&mut a, &song.artist), (&mut b, &other.artist)] {
        let says = words(artist);
        let kinds = KINDS.iter().filter(|k| ["karaoke", "cover"].contains(&k.1));
        title.kinds.extend(kinds.filter(|k| says.iter().any(|w| w == k.0)).map(|k| k.1));
    }
    let who = who(song, &a, other, &b);
    let apart = song.seconds.zip(other.seconds).map(|(x, y)| x.abs_diff(y));
    let within = |most: u32| apart.is_some_and(|d| d <= most);
    let full = a.full == b.full || a.numbered == b.full || a.full == b.numbered;
    let same_live = is_live(song, &a) == is_live(other, &b);
    if !full && a.names.is_disjoint(&b.names) {
        let near = nearly(&a.full, &b.full);
        let part = |a: &str, b: &str| a.split(' ').all(|w| b.split(' ').any(|x| x == w));
        let part = part(&a.full, &b.full) || part(&b.full, &a.full);
        let same = a.kinds == b.kinds && a.part == b.part && same_live;
        return match who {
            Who::Same if near && same && within(3) => Some(Sure::Probable),
            Who::Same | Who::Close if near || part => Some(Sure::Doubtful),
            _ => None,
        };
    }
    // The album can say what the title does not: then the length has to agree.
    let only_live = a.kinds.symmetric_difference(&b.kinds).all(|k| *k == "live");
    let same_kind = a.kinds == b.kinds || only_live && same_live && within(5);
    // Two remixes with other names are two remixes.
    let two = !full && a.kinds.iter().any(|k| *k != "live");
    if !same_kind || two || a.part != b.part {
        return Some(Sure::Doubtful);
    }
    // Someone else on the same album, such as a collection. A single is named after the song.
    let album = take_apart(&song.album).full;
    let album = !key(&song.album).is_empty()
        && album == take_apart(&other.album).full
        && !a.names.contains(&album);
    Some(match who {
        Who::Same if full && same_live && within(3) => Sure::Certain,
        Who::Same if full && (within(3) || apart.is_none()) => Sure::Probable,
        // Another release of the same song, faded out sooner or later.
        Who::Same if full && same_live && within(song.seconds.max(other.seconds)? * 3 / 10) => {
            Sure::Probable
        }
        Who::Same if same_live && within(5) => Sure::Probable,
        Who::Close if same_live && within(3) => Sure::Probable,
        // Then only the length is left to go by.
        Who::Unclear if full && same_live && within(1) => Sure::Probable,
        Who::Other if full && album && within(2) => Sure::Probable,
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
    let apart =
        |o: &Offer| song.seconds.zip(o.song.seconds).map_or(u32::MAX, |(a, b)| a.abs_diff(b));
    let album = |o: &Offer| key(&o.song.album) != key(&song.album);
    // Of two that are both certain, the one of the same album.
    list.sort_by_cached_key(|o| (o.sure, apart(o) > 3, album(o), apart(o)));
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

    /// Pairs as the two services really write them, with well-known or made-up songs.
    #[test]
    fn the_same_song_goes_by_itself() {
        for (a, b) in [
            // Guests, also in the language of the user.
            (("Éxample (feat. Person B)", "Band A", 200), ("Example", "Band A, Person B", 202)),
            (
                ("Crazy in Love (feat. JAŸ-Z)", "Beyoncé", 236),
                ("Crazy In Love (met JAŸ-Z)", "Beyoncé", 237),
            ),
            (("Smooth", "Santana & Rob Thomas", 295), ("Smooth (met Rob Thomas)", "Santana", 295)),
            (("Song feat. C", "A", 100), ("Song", "A ft. C", 100)),
            (("Song", "A", 100), ("Song", "B, A, C en D", 100)),
            // Releases of the same recording.
            (("One Way - Remastered 2011", "The Band", 200), ("One way", "Band", 199)),
            (("Again (2009 Remaster)", "A & B", 100), ("Again", "B en C", 100)),
            (("Again (Single Version)", "A", 240), ("Again", "A", 221)),
            (("Again (UK Single Version)", "A", 240), ("Again (1984 Version)", "A", 240)),
            (("Again (Radio Edit)", "A", 180), ("Again", "A", 240)),
            (("Rockin' Around (Single)", "A", 126), ("Rockin’ Around", "A", 127)),
            (("07 - Again", "A", 100), ("Again", "A", 101)),
            (("Song (From \"A Film\")", "A", 100), ("Song", "A", 102)),
            // Spelling and signs.
            (("Hoppípolla", "Sigur Rós", 269), ("Hoppipolla", "Sigur Ros", 269)),
            (("Rock & Roll", "Guns N' Roses", 100), ("Rock and Roll", "Guns N Roses", 100)),
            (("So What", "P!nk", 215), ("So What", "P!NK", 216)),
            (("Thunderstruck", "AC/DC", 292), ("Thunderstruck", "ACDC", 293)),
            (("Colour of Example", "A", 100), ("Color of Example", "A", 101)),
            (("(With You)", "A", 100), ("With You", "A", 100)),
            (("1999", "A", 100), ("1999", "A", 100)),
            (("!!!", "A", 100), ("!!!", "A", 100)),
            // Another script.
            (("結び", "Ayumu Imazu", 207), ("結び - musubi", "Ayumu Imazu", 207)),
            (("Пример", "Группа", 200), ("Primer", "Gruppa", 201)),
            (("All I Want", "マライア・キャリー", 242), ("All I Want", "Mariah Carey", 242)),
            // A video.
            (
                ("Example", "Band A", 200),
                ("Band A - Example (Official Video)", "Some Channel", 202),
            ),
        ] {
            for (a, b) in [(a, b), (b, a)] {
                let found = sure(a, b);
                assert!(
                    matches!(found, Some(Sure::Certain | Sure::Probable)),
                    "{found:?} {a:?} {b:?}"
                );
            }
        }
    }

    #[test]
    fn another_recording_waits_for_the_user() {
        let studio = ("Example", "Band A", 200);
        for other in [
            ("Example (Live)", "Band A", 200),
            ("Example - Remix", "Band A", 200),
            ("Example (Karaoke Version)", "Band A", 200),
            ("Example (カラオケ)", "Band A", 200),
            ("Example", "Karaoke Band A", 200),
            ("Example (Sped Up)", "Band A", 200),
            ("Example (Taylor's Version)", "Band A", 200),
            ("Example (Spanish Version)", "Band A", 200),
            ("Example (Versión Italiana)", "Band A", 200),
            ("Example (Bass Boosted)", "Band A", 200),
            ("Example (Part 2)", "Band A", 200),
            ("Example", "Cover Band", 200),
            ("Example", "Band A", 400),
            ("Example, Part Two", "Band A", 200),
            ("Example 2", "Band A", 200),
        ] {
            for (a, b) in [(studio, other), (other, studio)] {
                assert!(matches!(sure(a, b), None | Some(Sure::Doubtful)), "{a:?} {b:?}");
            }
        }
        for (a, b) in [
            ("Example (Band B Remix)", "Example (Band C Remix)"),
            ("Example (Part 1)", "Example (Part 2)"),
            ("Example Part II", "Example Part III"),
        ] {
            let found = sure((a, "Band A", 200), (b, "Band A", 200));
            assert!(matches!(found, None | Some(Sure::Doubtful)), "{a}");
        }
        assert_eq!(sure(studio, ("Something", "Band A", 200)), None);
        let mut live = song("2", "Example", "Band A", 215);
        live.album = "Live in Exampletown".into();
        assert_eq!(judge(&song("1", "Example", "Band A", 200), &live), Some(Sure::Doubtful));
    }

    #[test]
    fn an_unknown_length_does_not_stop_the_same_title_and_artist() {
        let mut other = song("2", "Example", "Band A", 0);
        other.seconds = None;
        assert_eq!(judge(&song("1", "Example", "Band A", 200), &other), Some(Sure::Probable));
        other.artist = "Someone".into();
        assert_eq!(judge(&song("1", "Example", "Band A", 200), &other), Some(Sure::Doubtful));
    }

    #[test]
    fn a_strange_title_breaks_nothing() {
        for t in [
            "",
            "(",
            ")",
            "((",
            "[] - ()",
            " - ",
            "İ feat. x",
            "（",
            "1",
            "- feat.",
            "日本 (",
            "é - ",
        ] {
            let s = song("1", t, "", 1);
            judge(&s, &song("2", "Example (Live)", "Band", 1));
            judge(&s, &s);
            plain(&s);
        }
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
