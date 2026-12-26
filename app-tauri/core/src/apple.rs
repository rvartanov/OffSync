//! Playlists of Apple Music, through the Music app of macOS. OffSync asks it with small scripts; every
//! name and number goes along as an argument and never as a part of a script. The app knows only the
//! user's own library. With a sign-in at Apple Music, songs that are not in it come from `shop.rs`.

use crate::i18n::Msg;
use crate::links::{is_exact, Added, Item, Listing, Playlist, Service};
use crate::proc::run;
use crate::shop::{is_from_shop, Shop};
use crate::songs::{compare, take_apart, Song, Title};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Between the lists, and between the values of a list. Neither is in a title.
const LIST: char = '\u{1f}';
const VALUE: char = '\u{1e}';
/// The first time, macOS asks the user whether OffSync may use the Music app.
const LIMIT: Duration = Duration::from_secs(600);

/// `fields`, a list of lists, as one text. The first argument is a word of OffSync, so that a name that
/// starts with "-" is never an option.
macro_rules! script {
    ($ask:literal) => {
        concat!(
            "on run argv\nset argv to rest of argv\n",
            "set fields to {}\nwith timeout of 600 seconds\ntell application \"Music\"\n",
            $ask,
            "\nend tell\nend timeout\nset answer to \"\"\nrepeat with part in fields\n",
            "set AppleScript's text item delimiters to character id 30\n",
            "set joined to (contents of part) as text\n",
            "set AppleScript's text item delimiters to \"\"\n",
            "set answer to answer & joined & (character id 31)\nend repeat\nreturn answer\nend run\n"
        )
    };
}

const RUNNING: &str = "return application \"Music\" is running";
const PLAYLISTS: &str = script!(
    "set own to (every user playlist whose special kind is none)
repeat with p in own
set end of fields to {persistent ID of p, name of p, smart of p}
end repeat
try
repeat with p in (every subscription playlist)
set end of fields to {persistent ID of p, name of p, true}
end repeat
end try"
);
const SONGS: &str = script!(
    "set theId to item 1 of argv
if theId is \"library\" then
set p to library playlist 1
else
set p to first playlist whose persistent ID is theId
end if
set howMany to count of tracks of p
if howMany > 0 then
set fields to {{howMany}, persistent ID of every track of p, name of every track of p, artist of every track of p, album of every track of p, duration of every track of p}
else
set fields to {{0}}
end if"
);
const CREATE: &str = script!(
    "set theName to item 1 of argv
set p to make new user playlist with properties {name:theName}
set fields to {{persistent ID of p}}"
);
/// Never the library itself or a list that fills itself. Says what was added, what is not in the library
/// any more, the error that ended it, and the songs that the app does not take: with -10006 it refuses one
/// song, and the next can be fine.
const ADD: &str = script!(
    "set theId to item 1 of argv
set theTracks to rest of argv
set p to first user playlist whose persistent ID is theId
if smart of p or special kind of p is not none then error \"not a plain playlist\" number 1001
set added to {}
set absent to {}
set problem to 0
set refused to {}
repeat with t in theTracks
set trackId to contents of t
try
if (count of (every track of library playlist 1 whose persistent ID is trackId)) is 0 then
set end of absent to trackId
else
duplicate (first track of library playlist 1 whose persistent ID is trackId) to p
set end of added to trackId
end if
on error number n
if n is -1728 then
set end of absent to trackId
else if n is -10006 then
set end of refused to trackId
else
set problem to n
exit repeat
end if
end try
end repeat
set fields to {added, absent, {problem}, refused}"
);
const REMOVE: &str = script!(
    "set theId to item 1 of argv
set theTracks to rest of argv
set p to first user playlist whose persistent ID is theId
if smart of p or special kind of p is not none then error \"not a plain playlist\" number 1001
repeat with t in theTracks
set trackId to contents of t
delete (first track of p whose persistent ID is trackId)
end repeat"
);

pub struct AppleMusic {
    exe: PathBuf,
    /// With the titles taken apart: each song that is looked for is compared with all of it.
    library: Option<Vec<(Song, Title)>>,
    shop: Option<Shop>,
    /// The shop did not answer. Then it is not asked again in this run.
    trouble: Option<Msg>,
    /// How often it gave an error for one song. That says little about the others.
    failed: u8,
}

/// The page of Apple Music with this song. macOS opens it in the Music app or in the browser.
pub fn open_search(text: &str) -> Result<(), Msg> {
    let page = reqwest::Url::parse_with_params("https://music.apple.com/search", [("term", text)]);
    let exe = Path::new("/usr/bin/open");
    let page = page.ok().filter(|_| cfg!(target_os = "macos"));
    let page = page.ok_or_else(|| Msg::new("apple.only_mac"))?;
    let r = run(exe, &[page.as_str()], Duration::from_secs(20));
    r.ok.then_some(()).ok_or_else(|| Msg::new("error.generic"))
}

impl Default for AppleMusic {
    fn default() -> Self {
        Self::with("/usr/bin/osascript".into())
    }
}

fn is_number(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn numbers<'a>(ids: impl Iterator<Item = &'a String>) -> Result<Vec<&'a str>, Msg> {
    ids.map(|id| is_number(id).then_some(id.as_str())).collect::<Option<_>>().ok_or_else(odd)
}

fn odd() -> Msg {
    Msg::new("apple.unexpected")
}

fn problem(number: &str) -> Msg {
    match number {
        "-1743" => Msg::new("apple.not_allowed"),
        "-1728" | "-1719" => Msg::new("apple.gone"),
        "1001" => Msg::new("link.not_plain"),
        n => Msg::new("apple.failed").with("code", if n.len() < 8 { n } else { "?" }),
    }
}

/// "215.3" or "215,3", as the language of the computer writes it.
fn seconds(text: &str) -> Option<u32> {
    let n: f64 = text.replace(',', ".").parse().ok()?;
    (n > 0.0 && n < 1e6).then_some(n.round() as u32)
}

impl AppleMusic {
    pub fn with(exe: PathBuf) -> Self {
        AppleMusic { exe, library: None, shop: None, trouble: None, failed: 0 }
    }

    /// Everything of Apple Music, when the user is signed in there.
    pub fn and_shop(mut self, shop: Option<Shop>) -> Self {
        self.shop = shop;
        self
    }

    /// Does this computer have it?
    pub fn is_there(&self) -> bool {
        self.exe.exists()
    }

    /// Looking does not start the Music app; every other question does.
    pub fn is_running(&self) -> bool {
        let r = run(&self.exe, &["-e", RUNNING], Duration::from_secs(20));
        r.ok && r.out.trim() == "true"
    }

    fn ask(&self, script: &str, args: &[&str]) -> Result<Vec<Vec<String>>, Msg> {
        if !self.is_there() {
            return Err(Msg::new("apple.only_mac"));
        }
        let r = run(Path::new(&self.exe), &[&["-e", script, "offsync"], args].concat(), LIMIT);
        if !r.ok {
            // The error can hold names, so only its number counts.
            let number = r.err.trim_end().rsplit_once('(').map(|(_, n)| n.trim_end_matches(')'));
            return Err(problem(number.unwrap_or("?")));
        }
        let text = r.out.strip_suffix('\n').unwrap_or(&r.out);
        let mut lists: Vec<&str> = text.split(LIST).collect();
        // Every list ends with the mark; without it the answer was cut off.
        if lists.pop() != Some("") {
            return Err(odd());
        }
        let value = |v: &str| if v == "missing value" { String::new() } else { v.to_string() };
        Ok(lists.iter().map(|l| l.split(VALUE).map(value).collect()).collect())
    }

    fn read(&self, playlist: &str) -> Result<Vec<Song>, Msg> {
        let lists = self.ask(SONGS, &[playlist])?;
        let count: usize = lists.first().and_then(|l| l.first()?.parse().ok()).ok_or_else(odd)?;
        if count == 0 {
            return Ok(vec![]);
        }
        let [_, ids, titles, artists, albums, lengths] = &lists[..] else {
            return Err(odd());
        };
        // The playlist changed while it was read, or a part is missing.
        if [ids, titles, artists, albums, lengths].iter().any(|l| l.len() != count) {
            return Err(Msg::new("apple.incomplete"));
        }
        numbers(ids.iter())?;
        Ok((0..count)
            .map(|i| Song {
                id: ids[i].clone(),
                title: titles[i].clone(),
                artist: artists[i].clone(),
                album: albums[i].clone(),
                seconds: seconds(&lengths[i]),
            })
            .collect())
    }

    /// Read once: it can be large.
    fn library(&mut self) -> Result<&[(Song, Title)], Msg> {
        if self.library.is_none() {
            let songs = self.read("library")?;
            let songs = songs.into_iter().map(|s| (s.clone(), take_apart(&s)));
            self.library = Some(songs.collect());
        }
        Ok(self.library.as_deref().unwrap_or_default())
    }
}

impl Service for AppleMusic {
    fn playlists(&mut self) -> Result<Vec<Playlist>, Msg> {
        let mut list = Vec::new();
        for p in self.ask(PLAYLISTS, &[])? {
            let [id, title, fixed] = &p[..] else { return Err(odd()) };
            numbers(std::iter::once(id))?;
            list.push(Playlist {
                id: id.clone(),
                title: title.clone(),
                writable: fixed == "false",
            });
        }
        list.sort_by_key(|p| (p.title.to_lowercase(), p.id.clone()));
        Ok(list)
    }

    fn songs(&mut self, playlist: &str) -> Result<Listing, Msg> {
        numbers(std::iter::once(&playlist.to_string()))?;
        let songs = self.read(playlist)?;
        let items = songs.into_iter().map(|s| Item { handle: s.id.clone(), song: s }).collect();
        Ok(Listing { items, unplayable: vec![] })
    }

    fn like(&mut self, song: &Song) -> Result<Vec<Song>, Msg> {
        let mut own = self.near(song)?;
        // Something close to it in the library does for now, but the shop can have the song itself.
        if let Some(shop) = self.shop.as_mut().filter(|_| !is_exact(song, &own)) {
            if let Some(why) = &self.trouble {
                return Err(why.clone());
            }
            let found = shop.like(song, &|found| is_exact(song, found));
            own.extend(found.inspect_err(|why| {
                self.failed += u8::from(why.key == "apple.web_failed");
                if why.key != "apple.web_failed" || self.failed > 3 {
                    self.trouble = Some(why.clone());
                }
            })?);
        }
        Ok(own)
    }

    fn near(&mut self, song: &Song) -> Result<Vec<Song>, Msg> {
        let title = take_apart(song);
        let can_be = |(s, t): &&(Song, Title)| compare(song, &title, s, t).is_some();
        Ok(self.library()?.iter().filter(can_be).map(|(s, _)| s.clone()).collect())
    }

    fn search(&mut self, text: &str) -> Result<Vec<Song>, Msg> {
        let words = crate::files::normalize(text);
        let has = |(s, _): &&(Song, Title)| {
            let all = crate::files::normalize(&format!("{} {} {}", s.title, s.artist, s.album));
            words.split(' ').all(|w| all.contains(w))
        };
        let mut own: Vec<Song> =
            self.library()?.iter().filter(has).take(20).map(|(s, _)| s.clone()).collect();
        match self.shop.as_mut().map(|shop| shop.search(text)) {
            Some(Err(why)) if own.is_empty() => return Err(why),
            Some(Ok(found)) => {
                own.truncate(8);
                own.extend(found);
            }
            _ => {}
        }
        Ok(own)
    }

    fn create(&mut self, name: &str) -> Result<String, Msg> {
        let id = self.ask(CREATE, &[name])?.concat().pop().ok_or_else(odd)?;
        numbers(std::iter::once(&id))?;
        Ok(id)
    }

    fn add(&mut self, playlist: &str, songs: &[String]) -> Result<Added, Msg> {
        let list = playlist.to_string();
        if songs.iter().any(|id| is_from_shop(id)) {
            // Its present name, because the web has other numbers. Also here two can have the same.
            let lists = self.playlists()?;
            let name = lists.iter().find(|p| p.id == list && p.writable);
            let name = &name.ok_or_else(|| Msg::new("apple.gone"))?.title;
            if lists.iter().filter(|p| p.title == *name).count() > 1 {
                return Err(Msg::new("apple.web_twice").with("name", name));
            }
            let out = || Msg::new("apple.web_out");
            let known = self.shop.as_ref().ok_or_else(out)?.knows(name);
            let here = if known { vec![] } else { self.read(playlist)? };
            return self.shop.as_mut().ok_or_else(out)?.add(name, &here, songs);
        }
        let lists = self.ask(ADD, &numbers(std::iter::once(&list).chain(songs))?)?;
        let [done, gone, code, refused] = &lists[..] else { return Err(odd()) };
        let asked = |l: &Vec<String>| l.iter().filter(|i| songs.contains(i)).cloned().collect();
        let code = code.concat();
        Ok(Added {
            done: asked(done),
            gone: asked(gone),
            refused: asked(refused),
            error: (code != "0").then(|| problem(&code)),
            ..Added::default()
        })
    }

    fn remove(&mut self, playlist: &str, items: &[Item]) -> Result<(), Msg> {
        let list = playlist.to_string();
        let handles = items.iter().map(|i| &i.handle);
        self.ask(REMOVE, &numbers(std::iter::once(&list).chain(handles))?).map(|_| ())
    }

    /// In the library OffSync looks each time: that costs nothing, and it grows.
    fn look_again_after(&self) -> Duration {
        if self.shop.is_some() {
            return Duration::from_secs(7 * 24 * 3600);
        }
        Duration::ZERO
    }

    fn reach(&self) -> u32 {
        u32::from(self.shop.is_some())
    }

    fn comes_later(&self, id: &str) -> bool {
        is_from_shop(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    /// A made-up Music app: answers with a file, and keeps what it was asked.
    fn music(dir: &Path, answer: &str, code: i32) -> AppleMusic {
        let exe = dir.join("osascript");
        fs::write(dir.join("answer"), answer).unwrap();
        let script = format!(
            "#!/bin/sh\nshift 3\nprintf '%s\\n' \"$@\" >> '{0}/asked'\n\
             if [ {code} != 0 ]; then cat '{0}/answer' >&2; exit 1; fi\n\
             if [ $# = 1 ] && [ -f '{0}/songs' ]; then cat '{0}/songs'; else cat '{0}/answer'; fi\n",
            dir.display()
        );
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
        AppleMusic::with(exe)
    }
    const A: &str = "00000000000000AA";
    const B: &str = "00000000000000BB";

    #[test]
    fn a_playlist_is_read_whole_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let good = format!(
            "2\u{1f}{A}\u{1e}{B}\u{1f}One\u{1e}Two, or \"$(x)\"\u{1f}Band\u{1e}missing value\u{1f}\u{1e}Album\u{1f}215,3\u{1e}1.0E+2\u{1f}\n"
        );
        let songs = music(dir.path(), &good, 0).songs(A).unwrap().items;
        assert_eq!(songs[0].song.seconds, Some(215));
        assert_eq!(
            (songs[1].song.title.as_str(), songs[1].song.artist.as_str()),
            ("Two, or \"$(x)\"", "")
        );
        assert_eq!(songs[1].song.seconds, Some(100));
        for (bad, key) in [
            (good.replacen('2', "3", 1), "apple.incomplete"),
            (good.trim_end_matches(['\n', '\u{1f}']).to_string(), "apple.unexpected"),
            (good.replace(A, "x"), "apple.unexpected"),
            (String::new(), "apple.unexpected"),
        ] {
            assert_eq!(music(dir.path(), &bad, 0).songs(A).unwrap_err().key, key);
        }
        assert!(music(dir.path(), "0\u{1f}\n", 0).songs(A).unwrap().items.is_empty());
    }

    #[test]
    fn errors_say_what_to_do() {
        let dir = tempfile::tempdir().unwrap();
        for (err, key) in [
            (
                "1:2: execution error: Not authorized to send Apple events to Music. (-1743)\n",
                "apple.not_allowed",
            ),
            ("execution error: Can’t get playlist \"Secret (1)\". (-1728)", "apple.gone"),
            ("something else", "apple.failed"),
        ] {
            let got = music(dir.path(), err, 1).songs(A).unwrap_err();
            assert_eq!(got.key, key);
            assert!(!got.text("en").contains("Secret"));
        }
        let none = AppleMusic::with(dir.path().join("none")).playlists();
        assert_eq!(none.unwrap_err().key, "apple.only_mac");
    }

    #[test]
    fn names_are_arguments_and_only_numbers_name_a_song() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = music(dir.path(), &format!("{A}\u{1f}\n"), 0);
        assert_eq!(app.create("Run \" & quit").unwrap(), A);
        assert!(app.add(A, &["x\" & quit".into()]).is_err());
        let asked = fs::read_to_string(dir.path().join("asked")).unwrap();
        assert_eq!(asked, format!("Run \" & quit\n"));
        let mut app = music(dir.path(), &format!("{A}\u{1f}{B}\u{1f}-1743\u{1f}\u{1f}\n"), 0);
        let got = app.add(A, &[A.into(), B.into()]).unwrap();
        assert_eq!((&got.done[..], &got.gone[..]), (&[A.to_string()][..], &[B.to_string()][..]));
        assert_eq!(got.error.unwrap().key, "apple.not_allowed");
        let mut app = music(dir.path(), &format!("\u{1f}\u{1f}0\u{1f}{B}\u{1f}\n"), 0);
        let got = app.add(A, &[B.into()]).unwrap();
        assert!(got.done.is_empty() && got.gone.is_empty() && got.error.is_none());
        assert_eq!(got.refused, [B]);
        let lists = format!("{A}\u{1e}Mine\u{1e}false\u{1f}{B}\u{1e}Best of\u{1e}true\u{1f}\n");
        let lists = music(dir.path(), &lists, 0).playlists().unwrap();
        assert_eq!(lists.iter().map(|p| p.writable).collect::<Vec<_>>(), [false, true]);
    }

    #[test]
    fn what_is_not_in_the_library_comes_from_the_shop() {
        use crate::shop::tests::{playlists, shop, songs, storefront, EMPTY};
        let dir = tempfile::tempdir().unwrap();
        let library = format!("1\u{1f}{A}\u{1f}One\u{1f}Band\u{1f}\u{1f}200\u{1f}\n");
        let (web, made) = shop(vec![storefront(), songs(&[("22", "Two", "Band", 180)])]);
        let mut app = music(dir.path(), &library, 0).and_shop(Some(web));
        let want = |title: &str, s| crate::songs::tests::song("x", title, "Band", s);
        // In the library: then nothing is asked of the web.
        assert_eq!(app.like(&want("One", 200)).unwrap()[0].id, A);
        assert!(made.asked.lock().unwrap().is_empty());
        assert_eq!(app.like(&want("Two", 180)).unwrap()[0].id, "c.22");

        // By the name that the playlist has in the Music app.
        let lists = format!("{A}\u{1e}Run\u{1e}false\u{1f}{B}\u{1e}Twice\u{1e}false\u{1f}{C}\u{1e}Twice\u{1e}false\u{1f}\n", C = "00000000000000CC");
        fs::write(dir.path().join("songs"), "0\u{1f}\n").unwrap();
        let added = ("POST", 204, serde_json::Value::Null);
        let (web, _) = shop(vec![playlists(&[("p.a1", "Run", true)]), EMPTY, added]);
        let mut app = music(dir.path(), &lists, 0).and_shop(Some(web));
        assert_eq!(app.add(A, &["c.22".into()]).unwrap().done, ["c.22"]);
        assert_eq!(app.add(B, &["c.22".into()]).unwrap_err().key, "apple.web_twice");
        app = app.and_shop(None);
        assert_eq!(app.add(A, &["c.22".into()]).unwrap_err().key, "apple.web_out");
    }

    #[test]
    fn one_search_that_fails_does_not_hold_up_the_others() {
        use crate::shop::tests::{shop, songs, storefront};
        let dir = tempfile::tempdir().unwrap();
        let bad = |code| ("/search", code, serde_json::Value::Null);
        let two = songs(&[("22", "Two", "Band", 180)]);
        let (web, made) = shop(vec![storefront(), bad(500), two, bad(401)]);
        let mut app = music(dir.path(), "0\u{1f}\n", 0).and_shop(Some(web));
        let mut like = |t: &str| app.like(&crate::songs::tests::song("x", t, "Band", 180));
        assert_eq!(like("Odd").unwrap_err().key, "apple.web_failed");
        assert_eq!(like("Two").unwrap()[0].id, "c.22");
        // Signed out there: then it is not asked again.
        assert_eq!(like("Three").unwrap_err().key, "apple.web_expired");
        assert_eq!(like("Four").unwrap_err().key, "apple.web_expired");
        assert_eq!(made.asked.lock().unwrap().len(), 4);
    }
}
