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
    /// Between two questions.
    pause: Duration,
    /// The country of the user's subscription.
    country: Option<String>,
    /// The playlist that songs go to.
    found: Option<Found>,
}

/// A playlist as Apple's web has it.
struct Found {
    name: String,
    id: String,
    /// The songs of the shop that are in it.
    songs: HashSet<String>,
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
        Self::with(Box::new(Web::new(sign_in)), Duration::from_millis(500))
    }

    pub fn with(web: Box<dyn Ask>, pause: Duration) -> Self {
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
        std::thread::sleep(self.pause);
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

    /// The Music app and the web have other numbers for the same playlist, so the name decides, and what
    /// is in it: `here`, the songs in the Music app. When that is not certain, nothing is touched.
    fn find(&mut self, name: &str, here: &[Song]) -> Result<Found, Msg> {
        let lists = self.all("/v1/me/library/playlists")?.unwrap_or_default();
        let same: Vec<&Value> =
            lists.iter().filter(|l| l["attributes"]["name"].as_str() == Some(name)).collect();
        let id = match same[..] {
            // One that was made a moment ago is still on its way to Apple.
            [] => return Err(Msg::new("apple.web_not_there").with("name", name)),
            [one] if one["attributes"]["canEdit"].as_bool() == Some(true) => {
                let id = one["id"].as_str().filter(|id| is_playlist(id));
                id.ok_or_else(changed)?.to_string()
            }
            [_] => return Err(Msg::new("link.not_plain")),
            _ => return Err(Msg::new("apple.web_twice").with("name", name)),
        };
        let tracks =
            self.all(&format!("/v1/me/library/playlists/{id}/tracks"))?.unwrap_or_default();
        // With another account, or without a shared library, it can be another playlist.
        let title = |t: &str| crate::files::normalize(t);
        let there: HashSet<String> =
            tracks.iter().filter_map(|t| Some(title(t["attributes"]["name"].as_str()?))).collect();
        let known = here.iter().filter(|s| there.contains(&title(&s.title))).count();
        if known * 2 < here.len() || here.is_empty() && !tracks.is_empty() {
            return Err(Msg::new("apple.web_other").with("name", name));
        }
        let songs = tracks
            .iter()
            .filter_map(|t| t["attributes"]["playParams"]["catalogId"].as_str())
            .map(|n| format!("{MARK}{n}"))
            .collect();
        Ok(Found { name: name.into(), id, songs })
    }

    /// Is it known which playlist this is? Then `here` is not needed any more.
    pub fn knows(&self, name: &str) -> bool {
        self.found.as_ref().is_some_and(|f| f.name == name)
    }

    /// Add songs of the shop to the playlist with this name. What is in it already is not added again.
    pub fn add(&mut self, name: &str, here: &[Song], songs: &[String]) -> Result<Added, Msg> {
        // Kept again only after an answer that says what happened.
        let mut found = match self.found.take().filter(|f| f.name == name) {
            Some(found) => found,
            None => self.find(name, here)?,
        };
        let (there, new): (Vec<_>, Vec<_>) =
            songs.iter().cloned().partition(|s| found.songs.contains(s));
        let mut got = Added { there, ..Added::default() };
        if new.is_empty() {
            self.found = Some(found);
            return Ok(got);
        }
        let data: Vec<Value> =
            new.iter().filter_map(|s| Some(json!({"id": number(s)?, "type": "songs"}))).collect();
        let path = format!("/v1/me/library/playlists/{}/tracks", found.id);
        match self.web.post(&path, &json!({ "data": data })) {
            Ok((200..=299, _)) => {
                found.songs.extend(new.iter().cloned());
                got.done = new;
            }
            // One song that Apple does not take holds up the others: then one by one.
            Ok((400 | 404 | 422, _)) if new.len() > 1 => got.one_by_one = true,
            Ok((400 | 404 | 422, _)) => got.refused = new,
            Ok((code @ (401 | 403 | 429), _)) => fine(code)?,
            // It can have arrived.
            Ok((code, _)) => {
                (got.unsure, got.error) = (new, fine(code).err());
                return Ok(got);
            }
            Err(why) => {
                (got.unsure, got.error) = (new, Some(why));
                return Ok(got);
            }
        }
        self.found = Some(found);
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
        let there =
            json!({"data": [{"attributes": {"name": "One", "playParams": {"catalogId": "11"}}}]});
        let here = [crate::songs::tests::song("AA", "One", "Band", 100)];
        let (mut shop, made) =
            shop(vec![playlists(&[("p.a1", "Run", true)]), ("/p.a1/tracks", 200, there), TAKEN]);
        let got = shop.add("Run", &here, &ids(&["c.11", "c.12"])).unwrap();
        assert_eq!((got.there, got.done), (ids(&["c.11"]), ids(&["c.12"])));
        let asked = made.asked.lock().unwrap();
        assert!(asked[2].ends_with(r#"{"data":[{"id":"12","type":"songs"}]}"#), "{asked:?}");
    }

    #[test]
    fn one_song_that_apple_refuses_does_not_hold_up_the_others() {
        let bad = ("POST", 400, Value::Null);
        let lists = playlists(&[("p.a1", "Run", true)]);
        // The playlist is looked up once.
        let (mut shop, _) = shop(vec![lists, EMPTY, bad.clone(), TAKEN, bad]);
        assert!(shop.add("Run", &[], &ids(&["c.1", "c.2"])).unwrap().one_by_one);
        assert_eq!(shop.add("Run", &[], &ids(&["c.1"])).unwrap().done, ["c.1"]);
        assert_eq!(shop.add("Run", &[], &ids(&["c.2"])).unwrap().refused, ["c.2"]);
        // What it added itself is there from then on.
        assert_eq!(shop.add("Run", &[], &ids(&["c.1"])).unwrap().there, ["c.1"]);
    }

    #[test]
    fn a_change_without_a_clear_answer_is_unsure() {
        let lists = playlists(&[("p.a1", "Run", true)]);
        let (mut shop, _) = shop(vec![lists.clone(), EMPTY, ("POST", 502, Value::Null), lists]);
        let got = shop.add("Run", &[], &ids(&["c.1"])).unwrap();
        assert_eq!((got.unsure, got.done.len()), (ids(&["c.1"]), 0));
        assert_eq!(got.error.unwrap().key, "apple.web_failed");
        // Then the playlist is read again before the next change.
        assert!(!shop.knows("Run"));
    }

    #[test]
    fn another_playlist_with_the_same_name_is_left_alone() {
        let song = |t: &str| crate::songs::tests::song("AA", t, "Band", 100);
        let there = || {
            let data = json!([{"attributes": {"name": "One"}}, {"attributes": {"name": "Two"}}]);
            ("/tracks", 200, json!({ "data": data }))
        };
        for (here, fine) in [
            (vec![], false),
            (vec![song("Nine")], false),
            (vec![song("One"), song("Eight"), song("Nine")], false),
            (vec![song("one"), song("Only here")], true),
        ] {
            let lists = playlists(&[("p.a1", "Run", true)]);
            let (mut shop, made) = shop(vec![lists, there(), TAKEN]);
            let got = shop.add("Run", &here, &ids(&["c.1"]));
            assert_eq!(got.is_ok(), fine, "{here:?}");
            assert_eq!(made.asked.lock().unwrap().len(), if fine { 3 } else { 2 });
        }
    }

    #[test]
    fn a_playlist_that_is_not_certain_is_left_alone() {
        let one = |p| shop(p).0.add("Run", &[], &ids(&["c.1"])).unwrap_err().key;
        let twice = playlists(&[("p.a1", "Run", true), ("p.a2", "Run", true)]);
        assert_eq!(one(vec![twice]), "apple.web_twice");
        assert_eq!(one(vec![playlists(&[("p.a1", "Run", false)])]), "link.not_plain");
        assert_eq!(one(vec![playlists(&[("p.a1/../x", "Run", true)])]), "apple.web_changed");
        assert_eq!(one(vec![playlists(&[])]), "apple.web_not_there");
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
        let (mut shop, _) = shop(vec![lists, rest, EMPTY]);
        assert_eq!(shop.find("Run", &[]).unwrap().id, "p.a2");
    }
}
