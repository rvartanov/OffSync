//! Playlists of YouTube Music, as its own web page asks for them. The answers are not a documented
//! interface, so everything read from them is checked and an answer that is not understood is an
//! error, never an empty playlist.

use crate::files::sanitize;
use crate::i18n::Msg;
use crate::links::{Item, Listing};
use crate::session::Session;
use crate::songs::Song;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct RemotePlaylist {
    pub id: String,
    pub title: String,
    pub count: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub video_id: String,
    pub title: String,
    pub artist: String,
}

impl Track {
    /// Name of its file in the download folder.
    pub fn download_name(&self) -> String {
        format!("{}.m4a", sanitize(&self.display()))
    }
    pub fn display(&self) -> String {
        if self.artist.is_empty() {
            self.title.clone()
        } else {
            format!("{} - {}", self.artist, self.title)
        }
    }
}

/// Asks YouTube Music one question; a test answers with made-up data.
pub trait Browse: Send {
    fn ask(&mut self, what: &str, body: Value) -> Result<Value, Msg>;
    fn browse(&mut self, body: Value) -> Result<Value, Msg> {
        self.ask("browse", body)
    }
    /// The cover of an album.
    fn picture(&mut self, _address: &str) -> Option<Vec<u8>> {
        None
    }
}

const SEARCH: &str = "search";
const EDIT: &str = "browse/edit_playlist";

/// An id from YouTube becomes part of a file name and an address.
pub fn is_id(id: &str) -> bool {
    (2..=128).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub struct Web<'a> {
    session: &'a Session,
    lang: String,
    client: Option<reqwest::blocking::Client>,
    key: String,
    version: String,
}

/// The sign-in window and the questions afterwards show the same browser.
pub const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
    AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.4 Safari/605.1.15";

impl<'a> Web<'a> {
    pub fn new(session: &'a Session, lang: &str) -> Self {
        Web {
            session,
            lang: lang.into(),
            client: None,
            key: String::new(),
            version: "1.20241201.01.00".into(),
        }
    }

    fn client(&mut self) -> Result<reqwest::blocking::Client, Msg> {
        if let Some(c) = &self.client {
            return Ok(c.clone());
        }
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(30))
            .https_only(true)
            .user_agent(USER_AGENT)
            .build()
            .map_err(|_| Msg::new("yt.offline"))?;
        let html = client
            .get("https://music.youtube.com/")
            .header("Cookie", self.session.header())
            .send()
            .and_then(|r| r.text())
            .map_err(|_| Msg::new("yt.offline"))?;
        let grab = |name: &str| {
            let (_, rest) = html.split_once(&format!("\"{name}\":\""))?;
            rest.split('"').next().map(String::from)
        };
        self.key = grab("INNERTUBE_API_KEY").filter(|k| is_id(k)).unwrap_or_default();
        if let Some(v) = grab("INNERTUBE_CLIENT_VERSION") {
            self.version = v;
        }
        self.client = Some(client.clone());
        Ok(client)
    }
}

impl Browse for Web<'_> {
    fn ask(&mut self, what: &str, mut body: Value) -> Result<Value, Msg> {
        if what == SEARCH {
            // Signed in, YouTube can leave out the very song and give only covers of it. Everybody
            // can search, so the sign-in goes along only when there is nothing without it.
            if let Ok(found) = self.post(what, &mut body, None) {
                if has_rows(&found) {
                    return Ok(found);
                }
            }
        }
        // Everybody can ask what a song is, and an album; that is not about the user.
        if what == "next" || body["browseId"].as_str().is_some_and(|id| id.starts_with("MPRE")) {
            return self.post(what, &mut body, None);
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let Some(auth) = self.session.authorization(now) else {
            return Err(Msg::new("yt.signed_out"));
        };
        self.post(what, &mut body, Some(auth))
    }

    fn picture(&mut self, address: &str) -> Option<Vec<u8>> {
        const LARGEST: u64 = 3_000_000;
        let url = reqwest::Url::parse(address).ok()?;
        if !url.host_str()?.ends_with(".googleusercontent.com") {
            return None;
        }
        // Without the sign-in.
        let answer = self.client().ok()?.get(url).send().ok()?.error_for_status().ok()?;
        let mut picture = vec![];
        std::io::Read::read_to_end(&mut std::io::Read::take(answer, LARGEST + 1), &mut picture)
            .ok()?;
        let whole = picture.len() as u64 <= LARGEST;
        (whole && picture.starts_with(&[0xff, 0xd8, 0xff])).then_some(picture)
    }
}

impl Web<'_> {
    fn post(&mut self, what: &str, body: &mut Value, auth: Option<String>) -> Result<Value, Msg> {
        let client = self.client()?;
        body["context"] = json!({"client": {"clientName": "WEB_REMIX",
            "clientVersion": self.version, "hl": self.lang}});
        let mut url = format!("https://music.youtube.com/youtubei/v1/{what}?prettyPrint=false");
        if !self.key.is_empty() {
            url.push_str(&format!("&key={}", self.key));
        }
        let mut ask = client
            .post(url)
            .json(&body)
            .header("Origin", "https://music.youtube.com")
            .header("X-Origin", "https://music.youtube.com");
        if let Some(auth) = auth {
            ask = ask
                .header("Cookie", self.session.header())
                .header("X-Goog-AuthUser", "0")
                .header("Authorization", auth);
        }
        // Errors of the client can hold the address with the key, so they are not shown.
        let resp = ask.send().map_err(|_| Msg::new("yt.offline"))?;
        match resp.status().as_u16() {
            200 => resp.json().map_err(|_| Msg::new("yt.unexpected")),
            // Not the user's own playlist.
            403 if what == EDIT => Err(Msg::new("yt.not_changed")),
            401 | 403 => Err(Msg::new("yt.expired")),
            code => Err(Msg::new("yt.http").with("code", code)),
        }
    }
}

pub(crate) fn walk<'v>(node: &'v Value, visit: &mut dyn FnMut(&'v Value)) {
    match node {
        Value::Object(map) => {
            visit(node);
            map.values().for_each(|v| walk(v, visit));
        }
        Value::Array(list) => list.iter().for_each(|v| walk(v, visit)),
        _ => {}
    }
}

fn has_rows(root: &Value) -> bool {
    let mut any = false;
    walk(root, &mut |node| any |= node.get("musicResponsiveListItemRenderer").is_some());
    any
}

pub(crate) fn runs(node: Option<&Value>) -> String {
    node.and_then(|n| n.get("runs"))
        .and_then(Value::as_array)
        .map(|r| r.iter().filter_map(|x| x.get("text").and_then(Value::as_str)).collect())
        .unwrap_or_default()
}

pub(crate) fn columns(item: &Value) -> Vec<String> {
    item.get("flexColumns")
        .and_then(Value::as_array)
        .map(|cols| {
            cols.iter()
                .map(|c| runs(c.pointer("/musicResponsiveListItemFlexColumnRenderer/text")))
                .collect()
        })
        .unwrap_or_default()
}

/// "123 nummers", "Name • 1.234 tracks" and the like.
fn track_count(text: &str) -> Option<u32> {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.windows(2).find_map(|w| {
        let unit = w[1].to_lowercase();
        if !["nummer", "track", "song"].iter().any(|u| unit.starts_with(u)) {
            return None;
        }
        w[0].replace(['.', ','], "").parse().ok().filter(|n| *n > 0)
    })
}

/// All playlists of the user. YouTube gives them in pages of about 25.
pub fn library(web: &mut dyn Browse) -> Result<Vec<RemotePlaylist>, Msg> {
    let mut found: HashMap<String, RemotePlaylist> = HashMap::new();
    let mut asked = HashSet::new();
    let mut body = json!({"browseId": "FEmusic_liked_playlists"});
    // The end is a page without a next one. A page that comes again adds nothing.
    for _ in 0..200 {
        let root = web.browse(body)?;
        playlists_on(&root, &mut found);
        match next_playlists(&root).filter(|t| asked.insert(t.clone())) {
            Some(t) => body = json!({"continuation": t}),
            None => break,
        }
    }
    if found.is_empty() {
        return Err(Msg::new("yt.no_playlists"));
    }
    let mut list: Vec<_> = found.into_values().collect();
    list.sort_by_key(|p| (p.title.to_lowercase(), p.id.clone()));
    Ok(list)
}

fn next_playlists(root: &Value) -> Option<String> {
    let lists = [
        "gridRenderer",
        "gridContinuation",
        "musicShelfRenderer",
        "musicShelfContinuation",
        "appendContinuationItemsAction",
    ];
    let mut token = None;
    walk(root, &mut |node| {
        if token.is_none() {
            token = lists.iter().find_map(|k| next_page(node.get(k)?));
        }
    });
    token
}

fn playlists_on(root: &Value, found: &mut HashMap<String, RemotePlaylist>) {
    walk(root, &mut |node| {
        let Some(item) = [
            "musicTwoColumnItemRenderer",
            "musicTwoRowItemRenderer",
            "musicResponsiveListItemRenderer",
        ]
        .iter()
        .find_map(|k| node.get(k)) else {
            return;
        };
        let mut id = None;
        walk(item, &mut |d| {
            let browse = d.pointer("/browseEndpoint/browseId").and_then(Value::as_str);
            if let Some(rest) = browse.and_then(|b| b.strip_prefix("VL")) {
                id.get_or_insert(rest);
            }
        });
        let Some(id) = id.filter(|i| is_id(i)) else {
            return;
        };
        let cols = columns(item);
        let mut title = runs(item.get("title"));
        if title.is_empty() {
            title = cols.first().cloned().unwrap_or_default();
        }
        if title.is_empty() {
            return;
        }
        let count = std::iter::once(runs(item.get("subtitle")))
            .chain(cols.into_iter().skip(1))
            .find_map(|t| track_count(&t));
        found.insert(id.into(), RemotePlaylist { id: id.into(), title, count });
    });
}

/// The songs on a page: only those of the playlist, not the suggestions below it.
fn song_list(root: &Value) -> Option<&Value> {
    let mut found = None;
    walk(root, &mut |node| {
        let shelf = node
            .get("musicPlaylistShelfRenderer")
            .or_else(|| node.get("musicPlaylistShelfContinuation"))
            .or_else(|| node.get("appendContinuationItemsAction"));
        if found.is_none() {
            found = shelf;
        }
    });
    found
}

fn next_page(list: &Value) -> Option<String> {
    let mut token =
        list.pointer("/continuations/0/nextContinuationData/continuation").and_then(Value::as_str);
    walk(list, &mut |node| {
        if let Some(t) = node
            .pointer("/continuationItemRenderer/continuationEndpoint/continuationCommand/token")
            .and_then(Value::as_str)
        {
            token = Some(t);
        }
    });
    token.map(String::from)
}

/// Does the list say that there is more, in a way that `next_page` does not know?
fn has_unknown_rest(list: &Value) -> bool {
    let odd = |v: &Value| {
        v.as_object().is_some_and(|m| {
            m.keys().any(|k| k != "continuationItems" && k.to_lowercase().contains("continuation"))
        })
    };
    let items = ["contents", "continuationItems"].iter().filter_map(|k| list.get(k)?.as_array());
    odd(list) || items.flatten().any(odd)
}

/// A row of the list. Without a usable id it is a song that cannot be played now.
fn song(node: &Value) -> Option<Track> {
    let item = node.get("musicResponsiveListItemRenderer")?;
    let id = item.pointer("/playlistItemData/videoId").and_then(Value::as_str);
    let id = id.filter(|i| is_id(i)).unwrap_or_default();
    let cols = columns(item);
    let title = cols.first().map(|t| t.trim().to_string()).unwrap_or_default();
    let artist = cols.get(1).and_then(|s| s.split(" • ").next()).unwrap_or_default();
    (!title.is_empty() || !id.is_empty()).then(|| Track {
        video_id: id.into(),
        title,
        artist: artist.trim().into(),
    })
}

#[derive(Debug, Default)]
pub struct Songs {
    pub tracks: Vec<Track>,
    /// Still in the playlist, but YouTube does not play them now. What was downloaded stays.
    pub unplayable: Vec<Track>,
}

/// "3:45" or "1:02:03".
fn length(text: &str) -> Option<u32> {
    let parts: Vec<u32> = text.trim().split(':').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let sum = parts.iter().try_fold(0u32, |sum, p| sum.checked_mul(60)?.checked_add(*p))?;
    (2..=3).contains(&parts.len()).then_some(sum)
}

/// The songs with everything that helps to find them at another service.
pub fn listing(web: &mut dyn Browse, playlist: &str) -> Result<Listing, Msg> {
    let mut out = Listing::default();
    for (track, row) in rows(web, playlist)? {
        let item = &row["musicResponsiveListItemRenderer"];
        let time = item.pointer("/fixedColumns/0/musicResponsiveListItemFixedColumnRenderer/text");
        let song = Song {
            id: track.video_id,
            title: track.title,
            artist: track.artist,
            album: columns(item).get(2).cloned().unwrap_or_default(),
            seconds: length(&runs(time)),
        };
        let handle = item.pointer("/playlistItemData/playlistSetVideoId").and_then(Value::as_str);
        if song.id.is_empty() {
            out.unplayable.push(song);
        } else {
            out.items.push(Item { handle: handle.unwrap_or_default().into(), song });
        }
    }
    Ok(out)
}

/// What the web page asks when "Songs" or "Videos" is chosen.
pub const SONGS: &str = "EgWKAQIIAWoMEA4QChADEAQQCRAF";
pub const VIDEOS: &str = "EgWKAQIQAWoMEA4QChADEAQQCRAF";

pub fn search(web: &mut dyn Browse, text: &str, kind: &str) -> Result<Vec<Song>, Msg> {
    let body = json!({"query": text, "params": kind});
    let root = web.ask(SEARCH, body)?;
    if root.get("contents").is_none() {
        return Err(Msg::new("yt.unexpected"));
    }
    let mut found = Vec::new();
    walk(&root, &mut |node| {
        let Some(mut track) = song(node) else {
            return;
        };
        if track.video_id.is_empty() {
            // Some rows have the number only at what the title plays.
            let at = "/musicResponsiveListItemRenderer/flexColumns/0\
                /musicResponsiveListItemFlexColumnRenderer/text/runs/0\
                /navigationEndpoint/watchEndpoint/videoId";
            let id = node.pointer(at).and_then(Value::as_str).filter(|i| is_id(i));
            let Some(id) = id else { return };
            track.video_id = id.into();
        }
        // "Artist • Album • 3:45"
        let about = columns(&node["musicResponsiveListItemRenderer"]).into_iter().nth(1);
        let about = about.unwrap_or_default();
        let parts: Vec<&str> = about.split(" • ").collect();
        found.push(Song {
            id: track.video_id,
            title: track.title,
            artist: track.artist,
            album: if parts.len() > 2 && kind == SONGS { parts[1].into() } else { String::new() },
            seconds: parts.last().and_then(|p| length(p)),
        });
    });
    Ok(found)
}

/// Make a playlist that only the user sees.
pub fn create(web: &mut dyn Browse, name: &str) -> Result<String, Msg> {
    let body = json!({"title": name, "description": "", "privacyStatus": "PRIVATE"});
    let answer = web.ask("playlist/create", body)?;
    let id = answer.get("playlistId").and_then(Value::as_str).filter(|i| is_id(i));
    id.map(String::from).ok_or_else(|| Msg::new("yt.not_changed"))
}

fn edit(web: &mut dyn Browse, playlist: &str, actions: Vec<Value>) -> Result<(), Msg> {
    let answer = web.ask(EDIT, json!({"playlistId": playlist, "actions": actions}))?;
    match answer.get("status").and_then(Value::as_str) {
        Some("STATUS_SUCCEEDED") => Ok(()),
        _ => Err(Msg::new("yt.not_changed")),
    }
}

pub fn add(web: &mut dyn Browse, playlist: &str, songs: &[String]) -> Result<(), Msg> {
    if !is_id(playlist) || !songs.iter().all(|s| is_id(s)) {
        return Err(Msg::new("yt.unexpected"));
    }
    // Skips the question about songs that are in the list already, not the songs themselves: without it
    // one such song stops them all.
    let actions = songs.iter().map(|s| {
        json!({"action": "ACTION_ADD_VIDEO", "addedVideoId": s,
            "dedupeOption": "DEDUPE_OPTION_SKIP"})
    });
    edit(web, playlist, actions.collect())
}

/// By its place in the list, so that another copy of the same song stays.
pub fn remove(web: &mut dyn Browse, playlist: &str, items: &[Item]) -> Result<(), Msg> {
    if !is_id(playlist) || !items.iter().all(|i| is_id(&i.handle) && is_id(&i.song.id)) {
        return Err(Msg::new("yt.unexpected"));
    }
    let actions = items.iter().map(|i| {
        json!({"action": "ACTION_REMOVE_VIDEO", "setVideoId": i.handle,
            "removedVideoId": i.song.id})
    });
    edit(web, playlist, actions.collect())
}

/// All songs of a playlist, or an error. Never a part of it: what is missing here would be removed
/// from the player.
pub fn tracks(web: &mut dyn Browse, playlist: &str) -> Result<Songs, Msg> {
    let mut out = Songs::default();
    for (t, _) in rows(web, playlist)? {
        if t.video_id.is_empty() {
            out.unplayable.push(t);
        } else {
            out.tracks.push(t);
        }
    }
    if out.tracks.is_empty() {
        return Err(Msg::new("yt.empty"));
    }
    Ok(out)
}

/// All rows of a playlist, each song once, or an error. Can be empty.
fn rows(web: &mut dyn Browse, playlist: &str) -> Result<Vec<(Track, Value)>, Msg> {
    if !is_id(playlist) {
        return Err(Msg::new("yt.unexpected"));
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut asked = HashSet::new();
    let mut unreadable = false;
    let mut body = json!({"browseId": format!("VL{playlist}")});
    for _ in 0..200 {
        let root = web.browse(body)?;
        let list = song_list(&root).ok_or_else(|| Msg::new("yt.unexpected"))?;
        walk(list, &mut |node| {
            if let Some(t) = song(node) {
                if t.title.is_empty() {
                    unreadable = true;
                } else if t.video_id.is_empty() || seen.insert(t.video_id.clone()) {
                    out.push((t, node.clone()));
                }
            }
        });
        match next_page(list) {
            None if unreadable || has_unknown_rest(list) => return Err(Msg::new("yt.incomplete")),
            None => return Ok(out),
            Some(t) if !asked.insert(t.clone()) => return Err(Msg::new("yt.incomplete")),
            Some(t) => body = json!({"continuation": t}),
        }
    }
    Err(Msg::new("yt.incomplete"))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub struct Pages(pub Vec<Result<Value, Msg>>);
    impl Browse for Pages {
        fn ask(&mut self, _: &str, _: Value) -> Result<Value, Msg> {
            self.0.remove(0)
        }
    }

    pub fn item(id: &str, title: &str, sub: &str) -> Value {
        let col = |t: &str| json!({"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": t}]}}});
        json!({"musicResponsiveListItemRenderer": {"playlistItemData": {"videoId": id},
            "flexColumns": [col(title), col(sub)]}})
    }
    fn more(token: &str) -> Value {
        json!({"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": token}}}})
    }
    pub fn first(items: Vec<Value>) -> Value {
        json!({"contents": [{"musicPlaylistShelfRenderer": {"contents": items}},
            {"musicShelfRenderer": {"contents": [item("suggested01", "Suggestion", "Somebody")]}}]})
    }
    fn next(items: Vec<Value>) -> Value {
        json!({"onResponseReceivedActions": [{"appendContinuationItemsAction": {"continuationItems": items}}]})
    }

    #[test]
    fn all_pages_and_no_suggestions() {
        let mut web = Pages(vec![
            Ok(first(vec![item("video-0001", "One", "Band A • Album"), more("t1")])),
            Ok(next(vec![item("video-0002", "Two", "Band B")])),
        ]);
        let got = tracks(&mut web, "PL-made-up").unwrap();
        assert_eq!(
            got.tracks.iter().map(Track::display).collect::<Vec<_>>(),
            ["Band A - One", "Band B - Two"]
        );
    }

    #[test]
    fn a_page_that_fails_is_an_error_and_not_a_short_playlist() {
        let begin = || Ok(first(vec![item("video-0001", "One", "A"), more("t1")]));
        let mut offline = Pages(vec![begin(), Err(Msg::new("yt.offline"))]);
        assert_eq!(tracks(&mut offline, "PL-made-up").unwrap_err().key, "yt.offline");
        let mut again = Pages(vec![begin(), Ok(next(vec![more("t1")]))]);
        assert_eq!(tracks(&mut again, "PL-made-up").unwrap_err().key, "yt.incomplete");
        let odd = json!({"continuationViewModel": {"next": "t2"}});
        let mut unknown = Pages(vec![Ok(first(vec![item("video-0001", "One", "A"), odd]))]);
        assert_eq!(tracks(&mut unknown, "PL-made-up").unwrap_err().key, "yt.incomplete");
        let mut nameless = Pages(vec![Ok(first(vec![
            item("video-0001", "One", "A"),
            item("video-0002", "", ""),
        ]))]);
        assert_eq!(tracks(&mut nameless, "PL-made-up").unwrap_err().key, "yt.incomplete");
        let mut other = Pages(vec![Ok(json!({"messageRenderer": {}}))]);
        assert_eq!(tracks(&mut other, "PL-made-up").unwrap_err().key, "yt.unexpected");
        let mut empty = Pages(vec![Ok(first(vec![]))]);
        assert_eq!(tracks(&mut empty, "PL-made-up").unwrap_err().key, "yt.empty");
    }

    #[test]
    fn a_song_without_a_usable_id_is_not_downloaded_but_still_in_the_playlist() {
        let mut web = Pages(vec![Ok(first(vec![
            item("../../etc/x", "Bad", "A"),
            item("video-0002", "Good", "A"),
        ]))]);
        let got = tracks(&mut web, "PL-made-up").unwrap();
        assert_eq!((got.tracks.len(), got.unplayable[0].title.as_str()), (1, "Bad"));
    }

    #[test]
    fn a_row_that_has_its_number_only_at_the_title_is_found_too() {
        let mut row = item("video-0001", "One", "Band A • Album • 3:45");
        let row_of = &mut row["musicResponsiveListItemRenderer"];
        row_of.as_object_mut().unwrap().remove("playlistItemData");
        row_of["flexColumns"][0]["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"][0]
            ["navigationEndpoint"] = json!({"watchEndpoint": {"videoId": "video-0009"}});
        let mut web = Pages(vec![Ok(json!({"contents": [row]}))]);
        assert_eq!(search(&mut web, "x", SONGS).unwrap()[0].id, "video-0009");
    }

    #[test]
    fn a_search_gives_songs_with_their_length() {
        let shelf =
            |rows: Vec<Value>| json!({"contents": [{"musicShelfRenderer": {"contents": rows}}]});
        let mut web = Pages(vec![
            Ok(shelf(vec![
                item("video-0001", "One", "Band A en B • Album • 1:02:03"),
                item("video-0002", "Two", "Band A • 3:45"),
                item("../x", "Bad", "Band"),
            ])),
            Ok(shelf(vec![])),
            Ok(json!({"other": 1})),
        ]);
        let got = search(&mut web, "x", SONGS).unwrap();
        assert_eq!(got.iter().map(|s| s.seconds).collect::<Vec<_>>(), [Some(3723), Some(225)]);
        assert_eq!((got[0].artist.as_str(), got[0].album.as_str()), ("Band A en B", "Album"));
        assert!(search(&mut web, "x", SONGS).unwrap().is_empty());
        assert_eq!(search(&mut web, "x", SONGS).unwrap_err().key, "yt.unexpected");
    }

    #[test]
    fn a_change_counts_only_when_youtube_says_so() {
        let mut web = Pages(vec![
            Ok(json!({"status": "STATUS_SUCCEEDED"})),
            Ok(json!({"status": "STATUS_FAILED"})),
            Ok(json!({"playlistId": "PL-new"})),
        ]);
        let songs = ["video-0001".to_string()];
        add(&mut web, "PL-a", &songs).unwrap();
        assert!(add(&mut web, "PL-a", &songs).is_err());
        assert!(add(&mut web, "PL-a", &["../x".to_string()]).is_err());
        assert_eq!(create(&mut web, "New").unwrap(), "PL-new");
        let nowhere = Item { handle: String::new(), song: Song::default() };
        assert!(remove(&mut web, "PL-a", &[nowhere]).is_err());
    }

    #[test]
    fn a_library_of_more_than_one_page_is_complete() {
        let row = |id: &str, title: &str| {
            json!({"musicTwoRowItemRenderer": {"title": {"runs": [{"text": title,
                "navigationEndpoint": {"browseEndpoint": {"browseId": id}}}]}}})
        };
        let more = |t: &str| json!([{"nextContinuationData": {"continuation": t}}]);
        let begin = || {
            Ok(json!({"contents": [{"gridRenderer": {
                "items": [row("VLPL-one", "One")], "continuations": more("t1")}}]}))
        };
        let mut web = Pages(vec![
            begin(),
            Ok(json!({"continuationContents": {"gridContinuation": {
                "items": [row("VLPL-two", "Two")], "continuations": more("t2")}}})),
            Ok(json!({"continuationContents": {"gridContinuation": {
                "items": [row("VLPL-six", "Six")]}}})),
        ]);
        let titles: Vec<_> = library(&mut web).unwrap().into_iter().map(|p| p.title).collect();
        assert_eq!((titles, web.0.len()), (vec!["One".into(), "Six".into(), "Two".to_string()], 0));
        // A part is never shown as if it were everything.
        let mut offline = Pages(vec![begin(), Err(Msg::new("yt.offline"))]);
        assert_eq!(library(&mut offline).unwrap_err().key, "yt.offline");
    }

    #[test]
    fn the_library_with_counts_in_two_languages() {
        let row = |id: &str, title: &str, sub: &str| {
            json!({"musicTwoRowItemRenderer": {"title": {"runs": [{"text": title,
                "navigationEndpoint": {"browseEndpoint": {"browseId": id}}}]},
                "subtitle": {"runs": [{"text": sub}]}}})
        };
        let mut web = Pages(vec![Ok(json!([
            row("VLPL-two", "Run", "person-a • 1.234 nummers"),
            row("VLPL-one", "Calm", "44 tracks"),
            row("UC-channel", "No playlist", ""),
        ]))]);
        let got = library(&mut web).unwrap();
        assert_eq!(
            got.iter().map(|p| (p.title.as_str(), p.count)).collect::<Vec<_>>(),
            [("Calm", Some(44)), ("Run", Some(1234))]
        );
    }
}
