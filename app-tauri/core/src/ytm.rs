//! Playlists of YouTube Music, as its own web page asks for them. The answers are not a documented
//! interface, so everything read from them is checked and an answer that is not understood is an
//! error, never an empty playlist.

use crate::files::sanitize;
use crate::i18n::Msg;
use crate::session::Session;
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
pub trait Browse {
    fn browse(&mut self, body: Value) -> Result<Value, Msg>;
}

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
    fn browse(&mut self, mut body: Value) -> Result<Value, Msg> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let Some(auth) = self.session.authorization(now) else {
            return Err(Msg::new("yt.signed_out"));
        };
        let client = self.client()?;
        body["context"] = json!({"client": {"clientName": "WEB_REMIX",
            "clientVersion": self.version, "hl": self.lang}});
        let mut url =
            String::from("https://music.youtube.com/youtubei/v1/browse?prettyPrint=false");
        if !self.key.is_empty() {
            url.push_str(&format!("&key={}", self.key));
        }
        // Errors of the client can hold the address with the key, so they are not shown.
        let resp = client
            .post(url)
            .json(&body)
            .header("Cookie", self.session.header())
            .header("Origin", "https://music.youtube.com")
            .header("X-Origin", "https://music.youtube.com")
            .header("X-Goog-AuthUser", "0")
            .header("Authorization", auth)
            .send()
            .map_err(|_| Msg::new("yt.offline"))?;
        match resp.status().as_u16() {
            200 => resp.json().map_err(|_| Msg::new("yt.unexpected")),
            401 | 403 => Err(Msg::new("yt.expired")),
            code => Err(Msg::new("yt.http").with("code", code)),
        }
    }
}

fn walk<'v>(node: &'v Value, visit: &mut dyn FnMut(&'v Value)) {
    match node {
        Value::Object(map) => {
            visit(node);
            map.values().for_each(|v| walk(v, visit));
        }
        Value::Array(list) => list.iter().for_each(|v| walk(v, visit)),
        _ => {}
    }
}

fn runs(node: Option<&Value>) -> String {
    node.and_then(|n| n.get("runs"))
        .and_then(Value::as_array)
        .map(|r| r.iter().filter_map(|x| x.get("text").and_then(Value::as_str)).collect())
        .unwrap_or_default()
}

fn columns(item: &Value) -> Vec<String> {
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

pub fn library(web: &mut dyn Browse) -> Result<Vec<RemotePlaylist>, Msg> {
    let root = web.browse(json!({"browseId": "FEmusic_liked_playlists"}))?;
    let mut found: HashMap<String, RemotePlaylist> = HashMap::new();
    walk(&root, &mut |node| {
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
    if found.is_empty() {
        return Err(Msg::new("yt.no_playlists"));
    }
    let mut list: Vec<_> = found.into_values().collect();
    list.sort_by_key(|p| (p.title.to_lowercase(), p.id.clone()));
    Ok(list)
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

/// All songs of a playlist, or an error. Never a part of it: what is missing here would be removed
/// from the player.
pub fn tracks(web: &mut dyn Browse, playlist: &str) -> Result<Songs, Msg> {
    if !is_id(playlist) {
        return Err(Msg::new("yt.unexpected"));
    }
    let mut out = Songs::default();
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
                } else if t.video_id.is_empty() {
                    out.unplayable.push(t);
                } else if seen.insert(t.video_id.clone()) {
                    out.tracks.push(t);
                }
            }
        });
        match next_page(list) {
            None if unreadable || has_unknown_rest(list) => return Err(Msg::new("yt.incomplete")),
            None if out.tracks.is_empty() => return Err(Msg::new("yt.empty")),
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
        fn browse(&mut self, _: Value) -> Result<Value, Msg> {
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
