//! All songs of Apple Music, through the web player of Apple. The Music app can add only what is in the
//! library; the web player can add everything, with the user's sign-in there. Apple does not describe
//! this route for others, so it can stop working: then OffSync goes on with the Music app alone.

use crate::i18n::Msg;
use crate::links::Added;
use crate::songs::{plain, Song};
use crate::ytm::USER_AGENT;
use reqwest::blocking::{Client, Response};
use reqwest::header::{HeaderValue, AUTHORIZATION, ORIGIN};
use reqwest::redirect::Policy;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::Read;
use std::time::Duration;

const PAGE: &str = "https://music.apple.com";
const HOST: &str = "https://amp-api.music.apple.com";
/// A number of the shop starts with this, so that it is never taken for one of the Music app.
const MARK: &str = "c.";
/// Much more than the web player or an answer is.
const LARGEST: u64 = 40_000_000;

pub fn is_from_shop(id: &str) -> bool {
    number(id).is_some()
}

fn number(id: &str) -> Option<&str> {
    let n = id.strip_prefix(MARK)?;
    ((1..=20).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit())).then_some(n)
}

/// An id of a playlist becomes a part of an address.
fn is_playlist(id: &str) -> bool {
    id.strip_prefix("p.").is_some_and(|n| {
        (1..=64).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

/// One question to Apple: the code of the answer, and what it says.
pub trait Ask {
    fn get(&mut self, path: &str, with: &[(&str, &str)], signed: bool)
        -> Result<(u16, Value), Msg>;
    fn post(&mut self, path: &str, body: &Value) -> Result<(u16, Value), Msg>;
}

pub struct Web {
    /// The user's sign-in at Apple Music. It goes to Apple's own address only.
    sign_in: String,
    /// The client, and what the web player itself shows to be let in.
    ready: Option<(Client, HeaderValue)>,
}

impl Web {
    pub fn new(sign_in: String) -> Self {
        Web { sign_in, ready: None }
    }

    fn ready(&mut self) -> Result<(Client, HeaderValue), Msg> {
        if let Some(ready) = &self.ready {
            return Ok(ready.clone());
        }
        let client = |follow: Policy| {
            Client::builder()
                .timeout(Duration::from_secs(30))
                .https_only(true)
                .user_agent(USER_AGENT)
                .redirect(follow)
                .build()
                .map_err(|_| offline())
        };
        // The page and its script are for everybody, so the sign-in does not go along.
        let open = client(Policy::limited(5))?;
        let page = text(open.get(format!("{PAGE}/us/new")).send())?;
        let script = script(&page).ok_or_else(changed)?;
        let player = text(open.get(format!("{PAGE}{script}")).send())?;
        let key = format!("Bearer {}", key(&player).ok_or_else(changed)?);
        let mut key = HeaderValue::from_str(&key).map_err(|_| changed())?;
        key.set_sensitive(true);
        // Never sent on to another address.
        let ready = (client(Policy::none())?, key);
        self.ready = Some(ready.clone());
        Ok(ready)
    }

    fn signed(&self) -> Result<HeaderValue, Msg> {
        let mut value = HeaderValue::from_str(&self.sign_in).map_err(|_| expired())?;
        value.set_sensitive(true);
        Ok(value)
    }
}

fn offline() -> Msg {
    Msg::new("apple.web_offline")
}
/// Apple changed its web player.
fn changed() -> Msg {
    Msg::new("apple.web_changed")
}
fn expired() -> Msg {
    Msg::new("apple.web_expired")
}

/// Errors of the client can hold an address, so they are not shown.
fn text(answer: reqwest::Result<Response>) -> Result<String, Msg> {
    let answer = answer.and_then(Response::error_for_status).map_err(|_| offline())?;
    let mut text = String::new();
    answer.take(LARGEST).read_to_string(&mut text).map_err(|_| offline())?;
    Ok(text)
}

/// The address of the script of the web player.
fn script(page: &str) -> Option<&str> {
    let from = &page[page.find("/assets/index")?..];
    let path = &from[..from.find(".js")? + 3];
    let fine = |b: u8| b.is_ascii_alphanumeric() || b"/~-_.".contains(&b);
    (path.len() < 100 && path.bytes().all(fine) && !path.contains("..")).then_some(path)
}

/// Three parts with dots between them, in the script of the web player.
fn key(script: &str) -> Option<&str> {
    let fine = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    script.match_indices("eyJ").find_map(|(at, _)| {
        let rest = &script[at..];
        let key = &rest[..rest.find(|c| !fine(c)).unwrap_or(rest.len())];
        let parts: Vec<&str> = key.split('.').collect();
        let whole = parts.len() == 3 && parts[1].starts_with("eyJ") && parts[2].len() > 20;
        (whole && key.len() < 4000).then_some(key)
    })
}

fn answer(sent: reqwest::Result<Response>) -> Result<(u16, Value), Msg> {
    let sent = sent.map_err(|_| offline())?;
    let code = sent.status().as_u16();
    let mut text = String::new();
    sent.take(LARGEST).read_to_string(&mut text).map_err(|_| offline())?;
    // After a change there can be nothing in it.
    Ok((code, serde_json::from_str(&text).unwrap_or_default()))
}

impl Ask for Web {
    fn get(
        &mut self,
        path: &str,
        with: &[(&str, &str)],
        signed: bool,
    ) -> Result<(u16, Value), Msg> {
        let (client, key) = self.ready()?;
        let mut ask = client
            .get(format!("{HOST}{path}"))
            .query(with)
            .header(AUTHORIZATION, key)
            .header(ORIGIN, PAGE);
        if signed {
            ask = ask.header("media-user-token", self.signed()?);
        }
        answer(ask.send())
    }

    fn post(&mut self, path: &str, body: &Value) -> Result<(u16, Value), Msg> {
        let (client, key) = self.ready()?;
        let ask = client
            .post(format!("{HOST}{path}"))
            .json(body)
            .header(AUTHORIZATION, key)
            .header(ORIGIN, PAGE)
            .header("media-user-token", self.signed()?);
        answer(ask.send())
    }
}

pub struct Shop {
    web: Box<dyn Ask>,
    /// Between two questions, and between two looks for a new playlist.
    pause: (Duration, Duration),
    /// The country of the user's subscription.
    country: Option<String>,
    /// Apple's own id of a playlist, by its name.
    found: Option<(String, String)>,
}

fn fine(code: u16) -> Result<(), Msg> {
    match code {
        200..=299 => Ok(()),
        401 | 403 => Err(expired()),
        429 => Err(Msg::new("apple.web_busy")),
        code => Err(Msg::new("apple.web_failed").with("code", code)),
    }
}

fn read(node: &Value) -> Option<Song> {
    let about = &node["attributes"];
    // Without this it is in the shop, but not to be played.
    about.get("playParams")?;
    let text = |name: &str| about[name].as_str().unwrap_or_default().to_string();
    let id = format!("{MARK}{}", node["id"].as_str()?);
    let length = about["durationInMillis"].as_u64().filter(|n| *n > 0);
    is_from_shop(&id).then(|| Song {
        id,
        title: text("name"),
        artist: text("artistName"),
        album: text("albumName"),
        seconds: length.and_then(|n| u32::try_from((n + 500) / 1000).ok()),
    })
}

impl Shop {
    pub fn new(sign_in: String) -> Self {
        let pause = (Duration::from_millis(500), Duration::from_secs(10));
        Self::with(Box::new(Web::new(sign_in)), pause)
    }

    pub fn with(web: Box<dyn Ask>, pause: (Duration, Duration)) -> Self {
        Shop { web, pause, country: None, found: None }
    }

    fn country(&mut self) -> Result<String, Msg> {
        if let Some(country) = &self.country {
            return Ok(country.clone());
        }
        let (code, answer) = self.web.get("/v1/me/storefront", &[], true)?;
        fine(code)?;
        let country = answer["data"][0]["id"].as_str().unwrap_or_default();
        if country.len() != 2 || !country.bytes().all(|b| b.is_ascii_lowercase()) {
            return Err(changed());
        }
        self.country = Some(country.into());
        Ok(country.into())
    }

    /// Everybody can search, so only the country of the user is used.
    pub fn search(&mut self, text: &str) -> Result<Vec<Song>, Msg> {
        let path = format!("/v1/catalog/{}/search", self.country()?);
        std::thread::sleep(self.pause.0);
        let with = [("term", text), ("types", "songs"), ("limit", "20")];
        let (code, answer) = self.web.get(&path, &with, false)?;
        fine(code)?;
        let songs = answer["results"]["songs"]["data"].as_array();
        Ok(songs.map(|l| l.iter().filter_map(read).collect()).unwrap_or_default())
    }

    /// Songs that can be this one. Goes on asking until `good` is content.
    pub fn like(&mut self, song: &Song, good: &dyn Fn(&[Song]) -> bool) -> Result<Vec<Song>, Msg> {
        let (artist, title) = plain(song);
        let ways = [format!("{artist} {title}"), format!("{} {}", song.artist, song.title), title];
        let mut asked = HashSet::new();
        let mut found = Vec::new();
        for text in ways {
            // A very long question gets no answer.
            let text: String = text.trim().chars().take(150).collect();
            if text.is_empty() || !asked.insert(text.clone()) {
                continue;
            }
            found.extend(self.search(&text)?);
            if good(&found) {
                break;
            }
        }
        Ok(found)
    }

    /// Everything of a list, or an error.
    fn all(&mut self, path: &str) -> Result<Option<Vec<Value>>, Msg> {
        let mut list: Vec<Value> = Vec::new();
        for _ in 0..500 {
            let from = list.len().to_string();
            let (code, answer) =
                self.web.get(path, &[("limit", "100"), ("offset", &from)], true)?;
            if code == 404 {
                // This is how Apple says that there is nothing (more).
                return Ok((!list.is_empty()).then_some(list));
            }
            fine(code)?;
            let part = answer["data"].as_array().ok_or_else(changed)?;
            list.extend(part.iter().cloned());
            if part.is_empty() || answer["next"].as_str().is_none() {
                return Ok(Some(list));
            }
        }
        Err(changed())
    }

    /// The Music app and the web have other numbers for the same playlist, so the name decides. Two
    /// with that name: then neither is touched.
    fn playlist(&mut self, name: &str) -> Result<String, Msg> {
        if let Some((_, id)) = self.found.as_ref().filter(|(n, _)| n == name) {
            return Ok(id.clone());
        }
        for turn in 0..4 {
            if turn > 0 {
                std::thread::sleep(self.pause.1);
            }
            let lists = self.all("/v1/me/library/playlists")?.unwrap_or_default();
            let same: Vec<&Value> =
                lists.iter().filter(|l| l["attributes"]["name"].as_str() == Some(name)).collect();
            match same[..] {
                // A playlist that was made a moment ago is still on its way to Apple.
                [] => {}
                [one] if one["attributes"]["canEdit"].as_bool() == Some(true) => {
                    let id = one["id"].as_str().filter(|id| is_playlist(id));
                    let id = id.ok_or_else(changed)?.to_string();
                    self.found = Some((name.into(), id.clone()));
                    return Ok(id);
                }
                [_] => return Err(Msg::new("link.not_plain")),
                _ => return Err(Msg::new("apple.web_twice").with("name", name)),
            }
        }
        Err(Msg::new("apple.web_not_there").with("name", name))
    }

    /// Add songs of the shop to the playlist with this name. What is in it already is not added again.
    pub fn add(&mut self, name: &str, songs: &[String]) -> Result<Added, Msg> {
        let id = self.playlist(name)?;
        let path = format!("/v1/me/library/playlists/{id}/tracks");
        let there: HashSet<String> = self
            .all(&path)?
            .unwrap_or_default()
            .iter()
            .filter_map(|t| t["attributes"]["playParams"]["catalogId"].as_str())
            .map(|n| format!("{MARK}{n}"))
            .collect();
        let (there, new): (Vec<_>, Vec<_>) = songs.iter().cloned().partition(|s| there.contains(s));
        let mut got = Added { there, ..Added::default() };
        if new.is_empty() {
            return Ok(got);
        }
        let mut send = |part: &[String]| {
            let data: Vec<Value> = part
                .iter()
                .filter_map(|s| Some(json!({"id": number(s)?, "type": "songs"})))
                .collect();
            Ok::<_, Msg>(self.web.post(&path, &json!({ "data": data }))?.0)
        };
        match send(&new)? {
            // One song that Apple does not take holds up the others: then one by one.
            400 | 404 | 422 if new.len() > 1 => {
                for song in new {
                    match send(std::slice::from_ref(&song)).map(|code| (code, fine(code))) {
                        Ok((_, Ok(()))) => got.done.push(song),
                        Ok((400 | 404 | 422, _)) => got.refused.push(song),
                        Ok((_, Err(why))) | Err(why) => {
                            got.error = Some(why);
                            break;
                        }
                    }
                }
            }
            400 | 404 | 422 => got.refused = new,
            code => {
                fine(code)?;
                got.done = new;
            }
        }
        Ok(got)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    type Answers = VecDeque<(&'static str, u16, Value)>;
    /// A made-up Apple: gives its answers in order, and keeps what it was asked.
    #[derive(Clone, Default)]
    pub(crate) struct Made {
        pub answers: Arc<Mutex<Answers>>,
        pub asked: Arc<Mutex<Vec<String>>>,
    }
    impl Made {
        fn next(&mut self, what: String) -> Result<(u16, Value), Msg> {
            self.asked.lock().unwrap().push(what.clone());
            let (path, code, answer) =
                self.answers.lock().unwrap().pop_front().unwrap_or_else(|| panic!("{what}"));
            assert!(what.contains(path), "{what} is not {path}");
            Ok((code, answer))
        }
    }
    impl Ask for Made {
        fn get(
            &mut self,
            path: &str,
            with: &[(&str, &str)],
            signed: bool,
        ) -> Result<(u16, Value), Msg> {
            let with: Vec<String> = with.iter().map(|(k, v)| format!("{k}={v}")).collect();
            self.next(format!("GET {path} {} signed={signed}", with.join("&")))
        }
        fn post(&mut self, path: &str, body: &Value) -> Result<(u16, Value), Msg> {
            self.next(format!("POST {path} {body}"))
        }
    }

    pub(crate) fn shop(answers: Vec<(&'static str, u16, Value)>) -> (Shop, Made) {
        let made = Made::default();
        *made.answers.lock().unwrap() = answers.into();
        (Shop::with(Box::new(made.clone()), Default::default()), made)
    }
    pub(crate) fn storefront() -> (&'static str, u16, Value) {
        ("/me/storefront", 200, json!({"data": [{"id": "nl"}]}))
    }
    pub(crate) fn songs(list: &[(&str, &str, &str, u32)]) -> (&'static str, u16, Value) {
        let list: Vec<Value> = list
            .iter()
            .map(|(id, title, artist, s)| {
                json!({"id": id, "attributes": {"name": title, "artistName": artist,
                    "albumName": "Album", "durationInMillis": s * 1000, "playParams": {}}})
            })
            .collect();
        ("/catalog/nl/search", 200, json!({"results": {"songs": {"data": list}}}))
    }
    pub(crate) fn playlists(list: &[(&str, &str, bool)]) -> (&'static str, u16, Value) {
        let list: Vec<Value> = list
            .iter()
            .map(|(id, name, can)| json!({"id": id, "attributes": {"name": name, "canEdit": can}}))
            .collect();
        ("/me/library/playlists", 200, json!({ "data": list }))
    }
    pub(crate) const EMPTY: (&str, u16, Value) = ("/tracks", 404, Value::Null);
    const TAKEN: (&str, u16, Value) = ("POST", 204, Value::Null);

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_key_and_the_script_of_the_web_player_are_found() {
        let page = r#"<script src="/assets/index~Ab-1.js"></script>"#;
        assert_eq!(script(page), Some("/assets/index~Ab-1.js"));
        assert_eq!(script(r#""/assets/index/../@evil.test/x.js""#), None);
        assert_eq!(script("nothing"), None);
        let made = format!("eyJab.eyJcd.{}", "x".repeat(30));
        assert_eq!(key(&format!(r#"a="eyJ";b="{made}";"#)), Some(made.as_str()));
        assert_eq!(key("eyJa.eyJb"), None);
    }

    #[test]
    fn a_search_goes_without_the_sign_in_and_gives_only_songs_that_play() {
        let (mut shop, made) = shop(vec![
            storefront(),
            (
                "/catalog/nl/search",
                200,
                json!({"results": {"songs": {"data": [
                    {"id": "11", "attributes": {"name": "One", "artistName": "Band",
                        "albumName": "A", "durationInMillis": 200_400, "playParams": {}}},
                    {"id": "12", "attributes": {"name": "Not to be played"}},
                    {"id": "../13", "attributes": {"name": "Odd", "playParams": {}}},
                ]}}}),
            ),
        ]);
        let found = shop.search("band one").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].id.as_str(), found[0].seconds), ("c.11", Some(200)));
        let asked = made.asked.lock().unwrap();
        assert!(asked[0].ends_with("signed=true") && asked[1].ends_with("signed=false"));
    }

    #[test]
    fn a_song_that_is_in_the_playlist_is_not_added_again() {
        let there = json!({"data": [{"attributes": {"playParams": {"catalogId": "11"}}}]});
        let (mut shop, made) =
            shop(vec![playlists(&[("p.a1", "Run", true)]), ("/p.a1/tracks", 200, there), TAKEN]);
        let got = shop.add("Run", &ids(&["c.11", "c.12"])).unwrap();
        assert_eq!((got.there, got.done), (ids(&["c.11"]), ids(&["c.12"])));
        let asked = made.asked.lock().unwrap();
        assert!(asked[2].ends_with(r#"{"data":[{"id":"12","type":"songs"}]}"#), "{asked:?}");
    }

    #[test]
    fn one_song_that_apple_refuses_does_not_hold_up_the_others() {
        let bad = ("POST", 400, Value::Null);
        let lists = playlists(&[("p.a1", "Run", true)]);
        let (mut shop, _) = shop(vec![lists, EMPTY, bad.clone(), TAKEN, bad, TAKEN]);
        let got = shop.add("Run", &ids(&["c.1", "c.2", "c.3"])).unwrap();
        assert_eq!((got.done, got.refused), (ids(&["c.1", "c.3"]), ids(&["c.2"])));
        assert_eq!(got.error, None);
    }

    #[test]
    fn a_playlist_that_is_not_certain_is_left_alone() {
        let one = |p| shop(p).0.add("Run", &ids(&["c.1"])).unwrap_err().key;
        let twice = playlists(&[("p.a1", "Run", true), ("p.a2", "Run", true)]);
        assert_eq!(one(vec![twice]), "apple.web_twice");
        assert_eq!(one(vec![playlists(&[("p.a1", "Run", false)])]), "link.not_plain");
        assert_eq!(one(vec![playlists(&[("p.a1/../x", "Run", true)])]), "apple.web_changed");
        assert_eq!(one(vec![playlists(&[]); 4]), "apple.web_not_there");
        assert_eq!(one(vec![("/playlists", 401, Value::Null)]), "apple.web_expired");
        // Not everything of the playlist was read: then a song could go in twice.
        let lists = playlists(&[("p.a1", "Run", true)]);
        assert_eq!(one(vec![lists, ("/tracks", 500, Value::Null)]), "apple.web_failed");
    }

    #[test]
    fn long_lists_are_read_to_the_end() {
        let first =
            json!({"next": "/more", "data": [{"id": "p.a1", "attributes": {"name": "Other"}}]});
        let lists = ("offset=0", 200, first);
        let mut rest = playlists(&[("p.a2", "Run", true)]);
        rest.0 = "offset=1";
        let (mut shop, _) = shop(vec![lists, rest]);
        assert_eq!(shop.playlist("Run").unwrap(), "p.a2");
    }
}
