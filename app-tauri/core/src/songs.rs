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
    /// The same song by the same artist, but another recording. Better than nothing, so it goes
    /// too, and the rule shows it.
    Recording,
    /// Another artist, or perhaps another song.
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
    ("recorded", "again"),
    ("recording", "again"),
    ("rerecording", "again"),
    ("piano", "piano"),
    ("strings", "strings"),
    ("session", "session"),
    ("sessions", "session"),
    ("take", "take"),
    ("outtake", "take"),
    ("alternate", "take"),
    ("rehearsal", "take"),
    ("capella", "voice"),
    ("speed", "speed"),
    ("lofi", "lofi"),
    ("lo", "lofi"),
    ("club", "remix"),
    ("interlude", "interlude"),
    ("intro", "intro"),
    ("outro", "outro"),
    ("skit", "skit"),
    ("medley", "medley"),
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
    let text = text.replace(['\'', '’', '`', '´'], "").replace('&', " and ");
    // "Ke$ha" and "P!nk": a sign between two letters stands for a letter.
    let all: Vec<char> = text.chars().collect();
    let letter = |i: Option<usize>| i.and_then(|i| all.get(i)).is_some_and(|c| c.is_alphabetic());
    let read = |(i, c): (usize, &char)| match c {
        '$' if letter(i.checked_sub(1)) && letter(Some(i + 1)) => 's',
        '!' if letter(i.checked_sub(1)) && letter(Some(i + 1)) => 'i',
        c => *c,
    };
    let text: String = all.iter().enumerate().map(read).collect();
    normalize(&text).split(' ').filter(|w| !w.is_empty()).map(String::from).collect()
}

fn number(word: &str) -> Option<&'static str> {
    let same: [&[&str]; 10] = [
        &["1", "i", "one", "een"],
        &["2", "ii", "two", "twee"],
        &["3", "iii", "three", "drie"],
        &["4", "iv", "four", "vier"],
        &["5", "v", "five", "vijf"],
        &["6", "vi", "six", "zes"],
        &["7", "vii", "seven", "zeven"],
        &["8", "viii", "eight", "acht"],
        &["9", "ix", "nine", "negen"],
        &["10", "x", "ten", "tien"],
    ];
    same.iter().find(|s| s.contains(&word)).map(|s| s[0])
}

/// A title as it is compared: without "and", in Latin letters, because one service writes a name in
/// its own script and the other does not, and with "Pt. II" as "part 2".
fn key(text: &str) -> String {
    let kept: Vec<String> =
        words(text).into_iter().filter(|w| !["and", "en", "n"].contains(&w.as_str())).collect();
    let latin = deunicode::deunicode(&kept.join(" ")).to_lowercase();
    let mut out: Vec<&str> = Vec::new();
    let mut counting = false;
    for w in latin.split_whitespace() {
        let w = if ["pt", "pts", "part", "parts", "deel"].contains(&w) { "part" } else { w };
        let as_number = number(w).filter(|_| counting);
        counting = w == "part" || as_number.is_some();
        // "Stayin'" and "Staying".
        let w = if w.len() > 4 && w.ends_with("ing") { &w[..w.len() - 1] } else { w };
        out.push(as_number.unwrap_or(w));
    }
    out.join(" ")
}

fn is_year(word: &str) -> bool {
    word.len() == 4 && word.bytes().all(|b| b.is_ascii_digit())
}

/// Letters that `key` has to write in another way.
fn is_foreign(text: &str) -> bool {
    normalize(text).chars().any(|c| c.is_alphabetic() && !c.is_ascii())
}

/// What a title says, taken apart.
#[derive(Default)]
pub struct Title {
    /// Without what only says something about the release or the guests.
    full: String,
    /// The same, when the title begins with the number of the song on the album.
    numbered: Option<String>,
    /// Without any addition, and each side of "title - the same in Latin letters".
    names: BTreeSet<String>,
    /// The two sides of "one - two". A video is often called "Artist - Title".
    sides: Vec<String>,
    kinds: BTreeSet<&'static str>,
    guests: String,
    /// "Part 2".
    part: String,
    live: bool,
}

/// The title without its additions, and those additions.
fn additions(title: &str) -> (String, Vec<String>) {
    let mut rest = String::new();
    let mut found: Vec<String> = Vec::new();
    let mut depth = 0;
    for c in title.chars() {
        match c {
            '(' | '[' | '（' | '【' => {
                depth += 1;
                if depth == 1 {
                    found.push(String::new());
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
        match found.last_mut().filter(|_| depth > 0) {
            Some(a) => a.push(c),
            None => rest.push(c),
        }
    }
    // A title that is only an addition is the title.
    if key(&rest).is_empty() && !found.is_empty() {
        rest = found.remove(0);
    }
    let mut sides: Vec<&str> = rest.split(" - ").collect();
    while sides.len() > 1 {
        let last = words(sides[sides.len() - 1]);
        let says = |w: &String| {
            RELEASE.contains(&w.as_str()) || is_year(w) || KINDS.iter().any(|k| k.0 == w)
        };
        if !last.iter().any(says) {
            break;
        }
        found.push(sides.pop().unwrap_or_default().to_string());
    }
    let mut main = sides.join(" - ");
    let lower = main.to_lowercase();
    // Lower case can change the length of a text; then the title stays as it is.
    if lower.len() == main.len() {
        let cut =
            [" feat. ", " feat ", " ft. ", " featuring "].iter().filter_map(|w| lower.find(w));
        if let Some(at) = cut.min().filter(|at| *at > 0 && main.is_char_boundary(*at)) {
            found.push(main[at..].to_string());
            main.truncate(at);
        }
    }
    (main, found)
}

pub fn take_apart(song: &Song) -> Title {
    let title = song.title.replace(['–', '—'], "-");
    let (main, found) = additions(&title);
    let mut out = Title::default();
    let mut full = main.clone();
    for a in &found {
        let w = words(a);
        let Some(first) = w.first() else { continue };
        if GUESTS.contains(&first.as_str()) {
            // The second for names with a sign in them, such as "A/B".
            let signs = a.trim().split_once(' ').map_or("", |x| x.1);
            out.guests.push_str(&format!("{},{signs},", w[1..].join(" ")));
            continue;
        }
        let kinds: Vec<_> =
            KINDS.iter().filter(|(k, _)| w.iter().any(|x| x == k)).map(|k| k.1).collect();
        let release = |x: &String| RELEASE.contains(&x.as_str()) || is_year(x);
        // "(Example Version)": sung or played otherwise, unless it is only about the release.
        let version =
            |x: &String| ["version", "versie", "versione", "versao"].contains(&x.as_str());
        let short = |x: &String| {
            release(x) || SHORT.contains(&x.as_str()) || x.bytes().all(|b| b.is_ascii_digit())
        };
        if kinds.is_empty() && w.iter().any(version) && !w.iter().all(short) {
            out.kinds.insert("version");
        }
        if w.iter().all(release) || kinds.is_empty() && first == "from" {
            continue;
        }
        // "Acoustic" and "Acoustic Version" are the same; "Live 1994" and "Live 2001" are not.
        let says = |x: &&String| is_year(x) || !RELEASE.contains(&x.as_str());
        let says: Vec<&str> = w.iter().filter(says).map(|x| x.as_str()).collect();
        full.push_str(&format!(" {}", says.join(" ")));
        out.kinds.extend(kinds);
    }
    out.full = key(&full);
    out.names.insert(key(&main));
    // "07 - Title", as some albums number their songs.
    let digits = main.trim_start_matches(|c: char| c.is_ascii_digit());
    if (1..=2).contains(&(main.len() - digits.len())) {
        let name = digits.trim_start().strip_prefix(['-', '.']).map(key);
        out.numbered = name.filter(|n| !n.is_empty());
    }
    if let [one, two] = &main.split(" - ").collect::<Vec<_>>()[..] {
        out.sides = vec![key(one), key(two)];
        if is_foreign(one) != is_foreign(two) {
            out.names.extend(out.sides.iter().cloned());
        }
    }
    // A title of signs only.
    if out.full.is_empty() {
        out.full = title.trim().to_lowercase();
        out.names.insert(out.full.clone());
    }
    out.names.retain(|n| !n.is_empty());
    out.part = out.full.split_once("part ").map_or("", |p| p.1).to_string();
    // "Karaoke Band", "A Tribute To": then the artist says what kind it is.
    let artist = words(&song.artist);
    let kinds = KINDS.iter().filter(|k| ["karaoke", "cover"].contains(&k.1));
    out.kinds.extend(kinds.filter(|k| artist.iter().any(|w| w == k.0)).map(|k| k.1));
    let live = |w: &String| ["live", "unplugged", "concert"].contains(&w.as_str());
    out.live = out.kinds.contains("live") || words(&song.album).iter().any(live);
    out
}

fn artists(text: &str) -> BTreeSet<String> {
    // "AC/DC" and "ACDC" are the same name.
    let mut all = BTreeSet::from([key(text).replace(' ', "")]);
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
    // "Name (the same name in another script)": both count.
    for part in text.split([',', '(', ')', '（', '）', '、']) {
        let name = key(part);
        all.insert(name.strip_prefix("the ").map(String::from).unwrap_or(name));
    }
    all.retain(|a| !a.is_empty());
    all
}

/// A small difference in spelling: one letter more inside a long word. Never another letter, a
/// letter more at the end or another number: "Dream" and "Dreams" are two songs.
fn nearly(a: &str, b: &str) -> bool {
    let inside = |x: &str, y: &str| {
        let (short, long) = if x.len() < y.len() { (x, y) } else { (y, x) };
        long.len() >= 6
            && long.len() == short.len() + 1
            && long.is_ascii()
            && (1..long.len() - 1).any(|i| long[..i] == short[..i] && long[i + 1..] == short[i..])
    };
    let (x, y): (Vec<&str>, Vec<&str>) = (a.split(' ').collect(), b.split(' ').collect());
    x.len() == y.len() && x.iter().zip(&y).all(|(x, y)| x == y || inside(x, y))
}

/// The sounds of a name that stay the same when it is written in another script.
fn sounds(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        let c = match c {
            'c' | 'q' => 'k',
            'l' => 'r',
            'v' => 'b',
            'z' => 's',
            'a' | 'e' | 'i' | 'o' | 'u' | 'h' | 'w' | 'y' => continue,
            c if c.is_ascii_lowercase() => c,
            _ => continue,
        };
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Who {
    Same,
    /// The title says it, as in "Artist - Title", or the name sounds the same in another script.
    Close,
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
    let in_title =
        a.sides.iter().any(|x| main.1.contains(x)) || b.sides.iter().any(|x| main.0.contains(x));
    let spelled = main.0.iter().any(|x| main.1.iter().any(|y| nearly(x, y)));
    let sound = is_foreign(&song.artist) != is_foreign(&other.artist)
        && main.0.iter().any(|x| {
            let x = sounds(x);
            x.len() >= 3 && main.1.iter().any(|y| sounds(y) == x)
        });
    if in_title || spelled || sound {
        Who::Close
    } else {
        Who::Other
    }
}

/// The same title and artist, for a song that lost its number.
pub fn same_name(a: &Song, b: &Song) -> bool {
    let (x, y) = (take_apart(a), take_apart(b));
    !x.full.is_empty() && x.full == y.full && who(a, &x, b, &y) != Who::Other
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
    compare(song, &take_apart(song), other, &take_apart(other))
}

/// The same, for who has the titles taken apart already.
pub fn compare(song: &Song, a: &Title, other: &Song, b: &Title) -> Option<Sure> {
    if a.full.is_empty() || b.full.is_empty() {
        return None;
    }
    let numbered = a.numbered.as_ref() == Some(&b.full) || b.numbered.as_ref() == Some(&a.full);
    // "Artist - Title" of a video. "Title - Something" is not that.
    let video = |x: &Title, y: &Title, by: &Song| match &x.sides[..] {
        // Not with an addition that says something else.
        [one, two] if x.names.contains(&x.full) => {
            let by = artists(&by.artist);
            *two == y.full && by.contains(one) || *one == y.full && by.contains(two)
        }
        _ => false,
    };
    let side = video(a, b, other) || video(b, a, song);
    let full = a.full == b.full || numbered;
    let name = full || side || !a.names.is_disjoint(&b.names);
    let near = !name && nearly(&a.full, &b.full);
    let part = |a: &str, b: &str| a.split(' ').all(|w| b.split(' ').any(|x| x == w));
    if !name && !near && !part(&a.full, &b.full) && !part(&b.full, &a.full) {
        return None;
    }
    let who = who(song, a, other, b);
    let apart = song.seconds.zip(other.seconds).map(|(x, y)| x.abs_diff(y));
    let within = |most: u32| apart.is_some_and(|d| d <= most);
    if !name && who == Who::Other {
        return None;
    }
    // The album can say that it is live when the title does not: then the length has to agree.
    let only_live = a.kinds.symmetric_difference(&b.kinds).all(|k| *k == "live");
    let kind = a.kinds == b.kinds || only_live && within(5);
    // Two remixes with other names are two remixes.
    let two = !full && a.kinds.iter().any(|k| *k != "live");
    if !kind || two || a.live != b.live || a.part != b.part || !name && !near {
        // Not a part of a song, a fan edit or somebody else singing.
        let known = |k: &&str| {
            ["live", "remix", "acoustic", "piano", "strings", "session", "again"].contains(k)
        };
        let other = who == Who::Same && name && a.part == b.part;
        let other = other && a.kinds.symmetric_difference(&b.kinds).all(known);
        return Some(if other { Sure::Recording } else { Sure::Doubtful });
    }
    let longest = song.seconds.max(other.seconds).unwrap_or(0);
    Some(match who {
        Who::Same if full && within(3) => Sure::Certain,
        // Another release of the same song, faded out sooner or later.
        Who::Same if full && (apart.is_none() || within(longest * 3 / 10)) => Sure::Probable,
        // An addition that says nothing known, or another spelling.
        Who::Same if within(2) => Sure::Probable,
        Who::Close if (full || side) && within(3) => Sure::Probable,
        Who::Same if full => Sure::Recording,
        _ => Sure::Doubtful,
    })
}

/// The songs that can be it, the best first.
pub fn offers(song: &Song, found: Vec<Song>) -> Vec<Offer> {
    let mut seen = BTreeSet::new();
    let title = take_apart(song);
    let mut list: Vec<Offer> = found
        .into_iter()
        .filter(|other| seen.insert(other.id.clone()))
        .filter_map(|other| {
            let sure = compare(song, &title, &other, &take_apart(&other))?;
            Some(Offer { sure, song: other })
        })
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
            (("Example", "Yorushika", 232), ("Example", "ヨルシカ", 232)),
            (("Example (Acoustic)", "A", 200), ("Example - Acoustic Version", "A", 201)),
            (("Example, Pt. 2", "A", 200), ("Example (Part II)", "A", 204)),
            (("Example, Pts. 1-5", "A", 200), ("Example (Parts I-V)", "A", 200)),
            (("Example – Remastered 2011", "A", 200), ("Example", "A", 200)),
            (("Example", "Ke$ha", 200), ("Example", "Kesha", 200)),
            (("Stayin' Alive", "A", 200), ("Staying Alive", "A", 200)),
            (("All I Want", "マライア・キャリー", 242), ("All I Want", "Mariah Carey", 242)),
            // A video.
            (("Example", "Band A", 200), ("Band A – Example (Official Video)", "Channel", 202)),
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
    fn another_recording_is_never_taken_for_the_same() {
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
            ("", "Band A", 200),
            ("  ", "Band A", 200),
            ("Example - Pt. 2", "Band A", 200),
            ("Example - Interlude", "Band A", 200),
            ("Example - Goodbye", "Band A", 200),
            ("Example (Re-Recorded)", "Band A", 200),
            ("Example (Piano)", "Band A", 200),
            ("Example (Alternate Take)", "Band A", 200),
            ("Example (Radio Session)", "Band A", 200),
            ("Example (A Capella)", "Band A", 200),
            ("Example (Speed Up)", "Band A", 200),
            ("Example (Lo-Fi)", "Band A", 200),
            ("Band A - Example (Top of the Shows 1985)", "Channel", 200),
            ("Band A - Example (Piano)", "Person P", 200),
            ("Example", "Band A Revival", 200),
            ("Example", "ヤマダ", 200),
            ("Examples", "Band A", 200),
        ] {
            for (a, b) in [(studio, other), (other, studio)] {
                assert!(sure(a, b).is_none_or(|s| s >= Sure::Recording), "{a:?} {b:?}");
            }
        }
        for (a, b) in
            [("Example (Part 1)", "Example (Part 2)"), ("Example Part II", "Example Part III")]
        {
            let found = sure((a, "Band A", 200), (b, "Band A", 200));
            assert!(matches!(found, None | Some(Sure::Doubtful)), "{a}");
        }
        // Better than nothing: another recording by the artist. Not somebody else, or a fan edit.
        for (other, artist, want) in [
            ("Example (Live)", "Band A", Sure::Recording),
            ("Example - Remix", "Band A", Sure::Recording),
            ("Example", "Band A", Sure::Recording),
            ("Example (Karaoke Version)", "Band A", Sure::Doubtful),
            ("Example (Sped Up)", "Band A", Sure::Doubtful),
            ("Example (Part 2)", "Band A", Sure::Doubtful),
            ("Example (Live)", "Band B", Sure::Doubtful),
        ] {
            assert_eq!(sure(studio, (other, artist, 400)), Some(want), "{other}");
        }
        assert_eq!(sure(studio, ("Something", "Band A", 200)), None);
        for (a, b) in [("Example A", "Example B"), ("Love Example", "Live Example")] {
            assert_eq!(sure((a, "Band A", 200), (b, "Band A", 200)), None, "{a}");
        }
        for album in ["Live in Exampletown", "Live 1975", "Live and Loud", "MTV Unplugged in X"] {
            let mut live = song("2", "Example", "Band A", 201);
            live.album = album.into();
            assert_eq!(judge(&song("1", "Example", "Band A", 200), &live), Some(Sure::Recording));
        }
        // The same collection, but someone else.
        let mut two = [song("1", "Example", "Band A", 200), song("2", "Example", "Band B", 200)];
        two.iter_mut().for_each(|s| s.album = "Greatest Hits".into());
        assert_eq!(judge(&two[0], &two[1]), Some(Sure::Doubtful));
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
