//! Podcasts: find one, read its feed, and keep its newest episodes on this computer. A device gets
//! them in the same sync as the music.

use crate::config::{Config, Rule, Store, FEED};
use crate::files::{extension, same_name_key, sanitize, AUDIO_EXTS};
use crate::i18n::Msg;
use crate::library::Index;
use crate::rip::download_part;
use crate::state::{Running, State, Task};
use crate::tools::Env;
use crate::transcode::rate_and_cover;
use crate::ytm::Track;
use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};
use serde::Serialize;
use sha1::{Digest, Sha1};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// A feed of thousands of episodes is some 12 MB.
const FEED_LIMIT: u64 = 60_000_000;
const EPISODE_LIMIT: u64 = 2_000_000_000;
/// A feed that takes longer than this is left for the next time.
const FEED_TIME: Duration = Duration::from_secs(120);
/// No feed has this many levels.
const DEEPEST: usize = 200;
/// So often an episode is tried before OffSync says that it does not work.
const TRIES: usize = 3;
/// Said about an episode that is in the feed while the server has no such file.
const NO_FILE: &str = "the server does not have this file";
/// Episodes of a podcast that come in at the same time, whatever the number for songs is.
const AT_ONCE: usize = 3;
/// A server that cannot say whether its feed changed is asked for it less often.
const SELDOM: Duration = Duration::from_secs(3600);

#[derive(Clone, Debug, PartialEq)]
pub struct Episode {
    pub id: String,
    pub title: String,
    /// The day it came out, such as 2030-01-31; empty when the feed does not say.
    pub day: String,
    /// Its page with the show notes; empty when the feed does not give one.
    page: String,
    url: String,
    kind: &'static str,
}

impl Episode {
    /// With the day first, so that a player shows them in order.
    fn name(&self) -> String {
        [&self.day[..], &self.title].join(" ").trim().to_string()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Feed {
    pub title: String,
    pub author: String,
    page: String,
    /// The newest first.
    pub episodes: Vec<Episode>,
}

/// A podcast that can be chosen.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Found {
    /// The id of its rule.
    pub id: String,
    pub title: String,
    pub author: String,
    pub feed: String,
}

/// What a server said about a feed, to ask next time only whether it changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub etag: Option<String>,
    pub modified: Option<String>,
}

/// Gets things from the internet; a test answers with made-up data.
pub trait Fetch: Sync {
    /// A text, or nothing when it is the same as what was `seen`.
    fn text(
        &self,
        url: &str,
        seen: &Seen,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<(String, Seen)>, Msg>;
    /// Save an episode. The error is for the log, so without the address: that can hold a key.
    fn save(&self, url: &str, to: &Path, stop: &dyn Fn() -> bool) -> Result<(), String>;
}

pub struct Web;

/// Feeds and episodes are often behind an address without encryption, so that is allowed.
fn client() -> reqwest::Result<reqwest::blocking::Client> {
    let limit = Duration::from_secs(30);
    // `timeout` holds for each wait, not for a whole episode.
    reqwest::blocking::Client::builder()
        .user_agent("OffSync")
        .connect_timeout(limit)
        .timeout(limit)
        .build()
}

impl Fetch for Web {
    fn text(
        &self,
        url: &str,
        seen: &Seen,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<(String, Seen)>, Msg> {
        let begin = Instant::now();
        let offline = |_| Msg::new("podcast.offline");
        let mut ask = client().map_err(offline)?.get(url);
        if let Some(etag) = &seen.etag {
            ask = ask.header("If-None-Match", etag);
        }
        if let Some(modified) = &seen.modified {
            ask = ask.header("If-Modified-Since", modified);
        }
        let mut answer = ask.send().map_err(offline)?;
        if answer.status().as_u16() == 304 {
            return Ok(None);
        }
        if !answer.status().is_success() {
            let code = answer.status().as_u16();
            return Err(Msg::new("podcast.refused").with("code", code));
        }
        let header = |name| Some(answer.headers().get(name)?.to_str().ok()?.to_string());
        let seen = Seen { etag: header("etag"), modified: header("last-modified") };
        let mut bytes = vec![];
        let mut some = vec![0; 64 * 1024];
        loop {
            // A server that sends a little at a time does not hold up the rest.
            if stop() || begin.elapsed() > FEED_TIME {
                return Err(Msg::new("podcast.offline"));
            }
            let n = answer.read(&mut some).map_err(|_| Msg::new("podcast.offline"))?;
            if n == 0 {
                break;
            }
            bytes.extend_from_slice(&some[..n]);
            if bytes.len() as u64 > FEED_LIMIT {
                return Err(Msg::new("podcast.no_feed"));
            }
        }
        // What is not UTF-8 is nearly always Latin-1, of which each byte is one character.
        let text = String::from_utf8(bytes)
            .unwrap_or_else(|e| e.as_bytes().iter().map(|b| char::from(*b)).collect());
        Ok(Some((text, seen)))
    }

    fn save(&self, url: &str, to: &Path, stop: &dyn Fn() -> bool) -> Result<(), String> {
        let plain = |e: reqwest::Error| e.without_url().to_string();
        let answer = client().map_err(plain)?.get(url).send().map_err(plain)?;
        if matches!(answer.status().as_u16(), 404 | 410) {
            return Err(NO_FILE.into());
        }
        let mut answer = answer.error_for_status().map_err(plain)?;
        let size = answer.content_length();
        if size.is_some_and(|s| s > EPISODE_LIMIT) {
            return Err("too large".into());
        }
        let mut file = fs::File::create(to).map_err(|e| e.to_string())?;
        let mut some = vec![0; 256 * 1024];
        let mut have = 0;
        loop {
            if stop() {
                return Err("stopped".into());
            }
            let n = answer.read(&mut some).map_err(|_| "the connection broke off")?;
            if n == 0 {
                break;
            }
            have += n as u64;
            if have > EPISODE_LIMIT {
                return Err("too large".into());
            }
            file.write_all(&some[..n]).map_err(|e| e.to_string())?;
        }
        if have == 0 || size.is_some_and(|s| s != have) {
            return Err("not complete".into());
        }
        file.sync_all().map_err(|e| e.to_string())
    }
}

/// A short mark for something that can be long, or can hold a key.
fn mark(text: &str) -> String {
    format!("{:x}", Sha1::digest(text.as_bytes()))[..16].to_string()
}

/// `http` or `https`, also when an app wrote it as `feed:` or `pcast:`.
fn address(text: &str) -> Option<String> {
    let text = text.trim();
    let (scheme, rest) = text.split_once(':')?;
    let url = match &scheme.to_lowercase()[..] {
        "http" | "https" => text.to_string(),
        "feed" | "pcast" if rest.starts_with("http") => rest.to_string(),
        "feed" | "pcast" => format!("https:{rest}"),
        _ => return None,
    };
    reqwest::Url::parse(&url).ok().filter(|u| ["http", "https"].contains(&u.scheme()))?;
    Some(url)
}

fn kind(mime: &str, url: &str) -> Option<&'static str> {
    let mime = mime.trim().to_lowercase();
    let known = match mime.split(';').next().unwrap_or_default() {
        "audio/mpeg" | "audio/mp3" | "audio/mpeg3" | "audio/x-mpeg" | "audio/x-mp3" => Some("mp3"),
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => Some("m4a"),
        "audio/aac" | "audio/aacp" => Some("aac"),
        "audio/ogg" => Some("ogg"),
        "audio/opus" => Some("opus"),
        "audio/flac" | "audio/x-flac" => Some("flac"),
        "audio/wav" | "audio/x-wav" => Some("wav"),
        _ => None,
    };
    if known.is_some() || mime.starts_with("video/") {
        return known;
    }
    let path = reqwest::Url::parse(url).ok()?.path().to_string();
    let end = extension(&path);
    AUDIO_EXTS.into_iter().find(|e| *e == end).or(mime.starts_with("audio/").then_some("mp3"))
}

/// When an episode came out, in seconds and as a day. Feeds write this in many ways, such as
/// `Mon, 7 Jan 2030 9:00:00 +0100` or `2030-01-07T09:00:00Z`.
fn moment(text: &str) -> Option<(i64, String)> {
    if let Ok(at) = text.parse::<jiff::Timestamp>() {
        return Some((at.as_second(), text.get(..10)?.to_string()));
    }
    const MONTHS: [&str; 12] =
        ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let (mut day, mut month, mut year) = (None, None, None);
    let (mut time, mut east) = ((0, 0, 0), 0);
    for word in text.split([' ', ',']).filter(|w| !w.is_empty()) {
        let lower = word.to_lowercase();
        let digits = word.bytes().all(|b| b.is_ascii_digit());
        if digits && word.len() == 4 {
            year = word.parse().ok();
        } else if digits && word.len() <= 2 && day.is_none() {
            day = word.parse().ok();
        } else if let (true, Ok(date)) = (day.is_none(), word.parse::<jiff::civil::Date>()) {
            (year, month, day) = (Some(date.year()), Some(date.month()), Some(date.day()));
        } else if let Some(sign) = word
            .strip_prefix('+')
            .map(|w| (w, 1))
            .or_else(|| word.strip_prefix('-').map(|w| (w, -1)))
        {
            let zone: String = sign.0.chars().filter(char::is_ascii_digit).collect();
            let zone: i64 = zone.parse().unwrap_or(0);
            east = sign.1 * (zone / 100 * 3600 + zone % 100 * 60);
        } else if word.contains(':') {
            let part = |n: usize| word.split(':').nth(n).and_then(|p| p.parse::<i64>().ok());
            time = (part(0)?, part(1)?, part(2).unwrap_or(0));
        } else if let Some(n) = MONTHS.iter().position(|m| lower.starts_with(m)) {
            month = i8::try_from(n + 1).ok();
        } else {
            let hours = match &lower[..] {
                "edt" => -4,
                "est" | "cdt" => -5,
                "cst" | "mdt" => -6,
                "mst" | "pdt" => -7,
                "pst" => -8,
                _ => continue,
            };
            east = hours * 3600;
        }
    }
    let date = jiff::civil::Date::new(year?, month?, day?).ok()?;
    let midnight = date.to_zoned(jiff::tz::TimeZone::UTC).ok()?.timestamp().as_second();
    Some((midnight + time.0 * 3600 + time.1 * 60 + time.2 - east, date.to_string()))
}

/// Some feeds begin with the oldest one. An episode without a readable day stays with the one
/// that is beside it.
fn newest_first(episodes: &mut [(Option<i64>, Episode)]) {
    let days: Vec<i64> = episodes.iter().filter_map(|e| e.0).collect();
    let up = days.windows(2).filter(|d| d[0] < d[1]).count();
    let down = days.windows(2).filter(|d| d[0] > d[1]).count();
    if up > down {
        episodes.reverse();
    }
    let mut last = episodes.iter().find_map(|e| e.0);
    for episode in episodes.iter_mut() {
        last = episode.0.or(last);
        episode.0 = last;
    }
    episodes.sort_by_key(|e| std::cmp::Reverse(e.0));
}

/// The episodes of a feed. `None` when it is no feed, or only a part of one.
pub fn read(text: &str) -> Option<Feed> {
    #[derive(Default)]
    struct Item {
        guid: String,
        title: String,
        day: String,
        page: String,
        file: Option<(String, &'static str)>,
    }
    let mut reader = Reader::from_str(text.trim_start_matches('\u{feff}').trim_start());
    // Many feeds are not quite as XML has to be.
    reader.config_mut().check_end_names = false;
    reader.config_mut().allow_dangling_amp = true;
    let mut feed = Feed::default();
    let mut episodes: Vec<(Option<i64>, Episode)> = vec![];
    let mut ids = HashSet::new();
    let mut at: Vec<String> = vec![];
    let mut item: Option<Item> = None;
    let mut words = String::new();
    let mut complete = false;
    let clean = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    loop {
        let event = reader.read_event().ok()?;
        match event {
            Event::Eof => break,
            Event::Start(ref e) | Event::Empty(ref e) => {
                let name = e.name().as_ref().to_string();
                words.clear();
                if name == "item" {
                    item = Some(Item::default());
                }
                if let (Some(item), "enclosure") = (&mut item, &name[..]) {
                    let get = |name: &str| {
                        let found = e.html_attributes().flatten().find(|a| a.key.as_ref() == name);
                        let found = found?;
                        // An address with a bare `&` is not as XML has to be, and still clear.
                        let value = found.normalized_value(XmlVersion::Implicit1_0);
                        let value = value.map(|v| v.to_string());
                        let raw = || found.value.replace("&amp;", "&").replace("&#38;", "&");
                        Some(value.unwrap_or_else(|_| raw()).trim().to_string())
                    };
                    // The first one with sound: a picture can come before it.
                    let file = get("url").and_then(|u| address(&u)).and_then(|url| {
                        let kind = kind(&get("type").unwrap_or_default(), &url)?;
                        Some((url, kind))
                    });
                    item.file = item.file.take().or(file);
                }
                if matches!(event, Event::Start(_)) {
                    if at.len() >= DEEPEST {
                        return None;
                    }
                    at.push(name);
                }
            }
            Event::Text(e) => words.push_str(&e.xml10_content()),
            Event::CData(e) => words.push_str(&e.xml10_content()),
            Event::GeneralRef(e) => {
                let named = || quick_xml::escape::resolve_predefined_entity(e.as_ref());
                match e.resolve_char_ref().ok().flatten() {
                    Some(c) => words.push(c),
                    None => words.push_str(named().unwrap_or(" ")),
                }
            }
            Event::End(e) => {
                let name = e.name().as_ref().to_string();
                let Some(open) = at.iter().rposition(|n| *n == name) else { continue };
                at.truncate(open);
                let inside = at.last().map(String::as_str).unwrap_or_default();
                let said = clean(&words);
                words.clear();
                match (&name[..], inside, &mut item) {
                    ("title", "item", Some(item)) => item.title = said,
                    ("guid", "item", Some(item)) => item.guid = said,
                    ("pubDate", "item", Some(item)) => item.day = said,
                    ("link", "item", Some(item)) => item.page = address(&said).unwrap_or_default(),
                    ("link", "channel", _) => feed.page = address(&said).unwrap_or_default(),
                    ("title", "channel", _) => feed.title = said,
                    ("itunes:author", "channel", _) => feed.author = said,
                    ("rss" | "rdf:RDF", _, _) => complete = true,
                    ("item", _, _) => {
                        let Some(item) = item.take() else { continue };
                        let Some((url, kind)) = item.file else { continue };
                        let id = mark(if item.guid.is_empty() { &url } else { &item.guid });
                        if !ids.insert(id.clone()) {
                            continue;
                        }
                        let (since, day) = moment(&item.day).unzip();
                        let day = day.unwrap_or_default();
                        let title = Some(item.title).filter(|t| !t.is_empty());
                        let title = title.unwrap_or_else(|| feed.title.clone());
                        episodes
                            .push((since, Episode { id, title, day, page: item.page, url, kind }));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    newest_first(&mut episodes);
    feed.episodes = episodes.into_iter().map(|e| e.1).collect();
    complete.then_some(feed)
}

const DIRECTORY: &str = "https://itunes.apple.com";

/// Podcasts from the open list of Apple.
fn listed(text: &str) -> Vec<Found> {
    let answer: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    let all = answer["results"].as_array().cloned().unwrap_or_default();
    let mut seen = HashSet::new();
    all.iter()
        .filter_map(|p| {
            let said = |name: &str| p[name].as_str().unwrap_or_default().to_string();
            let feed = address(&said("feedUrl"))?;
            let id = format!("{FEED}{}", mark(&feed));
            Some(Found { id, title: said("collectionName"), author: said("artistName"), feed })
        })
        .filter(|f| !f.title.is_empty() && seen.insert(f.id.clone()))
        .collect()
}

/// The number of a podcast in a link of Apple Podcasts.
fn number_at_apple(url: &str) -> Option<String> {
    let url = reqwest::Url::parse(url).ok()?;
    let of_apple = ["podcasts.apple.com", "itunes.apple.com"].contains(&url.host_str()?);
    let last = url.path_segments()?.rev().find(|s| !s.is_empty())?.strip_prefix("id")?.to_string();
    (of_apple && !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit())).then_some(last)
}

/// An address that was typed without `https`, or as another app writes it. It can hold a key, so
/// it may never go out as words to search for.
fn typed(text: &str) -> Option<String> {
    let text = text.trim();
    let rest = match text.split_once("://") {
        Some((_, rest)) => rest,
        None if text.contains('.') && text.contains('/') && !text.contains(' ') => text,
        None => return None,
    };
    address(&format!("https://{rest}"))
}

/// Podcasts by name, or the one at an address: of its feed or of its page at Apple.
pub fn search(web: &dyn Fetch, text: &str, lang: &str) -> Result<Vec<Found>, Msg> {
    let ask = |url: &str| {
        let answer = web.text(url, &Seen::default(), &|| false)?;
        answer.map(|a| a.0).ok_or_else(|| Msg::new("podcast.offline"))
    };
    let url = address(text).or_else(|| typed(text));
    // Something like an address that cannot be one, such as with a typing error.
    let like = |w: &str| w.split_once('.').is_some_and(|(_, rest)| rest.contains('/'));
    if url.is_none() && (text.contains("://") || text.split_whitespace().any(like)) {
        return Err(Msg::new("podcast.no_feed"));
    }
    let Some(url) = url else {
        let country = if lang == "en" { "US" } else { "NL" };
        let about = [("media", "podcast"), ("limit", "25"), ("country", country), ("term", text)];
        let url = reqwest::Url::parse_with_params(&format!("{DIRECTORY}/search"), about);
        return Ok(listed(&ask(url.map_err(|_| Msg::new("podcast.offline"))?.as_str())?));
    };
    if let Some(number) = number_at_apple(&url) {
        return Ok(listed(&ask(&format!("{DIRECTORY}/lookup?id={number}"))?));
    }
    let feed = read(&ask(&url)?).ok_or_else(|| Msg::new("podcast.no_feed"))?;
    if feed.episodes.is_empty() {
        return Err(Msg::new("podcast.empty"));
    }
    let title = if feed.title.is_empty() { "Podcast".into() } else { feed.title };
    Ok(vec![Found { id: format!("{FEED}{}", mark(&url)), title, author: feed.author, feed: url }])
}

/// A feed, and when its server was last asked.
type Known = (Seen, Feed, Option<Instant>);

/// The feeds as last read, for as long as OffSync is open.
#[derive(Default)]
pub struct Feeds(Mutex<HashMap<String, Known>>);

impl Feeds {
    fn all(&self) -> MutexGuard<'_, HashMap<String, Known>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The next look asks every server, also those that are asked less often.
    pub fn ask_all(&self) {
        self.all().values_mut().for_each(|f| f.2 = None);
    }

    /// The page about an episode, by the name that OffSync shows. Without one, that of the podcast.
    pub fn page(&self, web: &dyn Fetch, url: &str, name: &str) -> Result<String, Msg> {
        let known = self.all().get(url).map(|f| f.1.clone());
        let feed = known.map_or_else(|| self.get(web, url, false, &|| false), Ok)?;
        let own = feed.episodes.iter().find(|e| e.name() == name).map(|e| e.page.clone());
        let page = own.filter(|p| !p.is_empty()).unwrap_or(feed.page);
        (!page.is_empty()).then_some(page).ok_or_else(|| Msg::new("podcast.no_page"))
    }

    fn get(
        &self,
        web: &dyn Fetch,
        url: &str,
        quiet: bool,
        stop: &dyn Fn() -> bool,
    ) -> Result<Feed, Msg> {
        let before = self.all().get(url).cloned();
        let (seen, feed, at) = match before {
            Some((seen, feed, at)) => (seen, Some(feed), at),
            None => (Seen::default(), None, None),
        };
        let can_ask = seen != Seen::default();
        if let (Some(feed), Some(at), true, false) = (&feed, at, quiet, can_ask) {
            if at.elapsed() < SELDOM {
                return Ok(feed.clone());
            }
        }
        let answer = web.text(url, &seen, stop)?;
        let (seen, feed) = match (answer, feed) {
            (None, Some(feed)) => (seen, feed),
            (None, None) => return Err(Msg::new("podcast.offline")),
            (Some((text, seen)), _) => {
                let feed = read(&text).ok_or_else(|| Msg::new("podcast.no_feed"))?;
                if feed.episodes.is_empty() {
                    return Err(Msg::new("podcast.empty"));
                }
                (seen, feed)
            }
        };
        self.all().insert(url.into(), (seen, feed.clone(), Some(Instant::now())));
        Ok(feed)
    }
}

/// Open a page in the browser of the user. Only a web address: it comes from a feed.
pub fn open(page: &str) -> Result<(), Msg> {
    let page = address(page).and_then(|p| reqwest::Url::parse(&p).ok());
    let page = page.ok_or_else(|| Msg::new("podcast.no_page"))?;
    let exe = if cfg!(target_os = "macos") { "/usr/bin/open" } else { "/usr/bin/xdg-open" };
    let mut command = Command::new(exe);
    command.arg(page.as_str()).process_group(0);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // It can become the browser itself, so it is not waited for.
    let mut child = command.spawn().map_err(|_| Msg::new("error.generic"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// What the downloads of one podcast share.
#[derive(Default)]
struct Work<'a> {
    index: Index,
    /// Episodes with the name that each file gets.
    waiting: VecDeque<(&'a Episode, String)>,
    busy: Vec<&'a Episode>,
    started: usize,
    fresh: usize,
    failed: usize,
    news: bool,
}

impl Work<'_> {
    fn show(&self, running: &Running) {
        let busy = self.busy.iter().map(|e| e.name()).collect();
        running.songs(busy, self.waiting.iter().map(|(e, _)| e.name()));
    }
}

pub struct Podcasts<'a> {
    pub env: &'a Env,
    pub state: &'a State,
    pub store: &'a Store,
    pub feeds: &'a Feeds,
    pub web: &'a dyn Fetch,
    /// Between two tries.
    pub pause: Duration,
    /// Started by OffSync itself: only say what changed, and leave episodes that failed just now.
    pub quiet: bool,
    /// This podcast only.
    pub only: Option<&'a str>,
}

impl Podcasts<'_> {
    fn rules(&self, cfg: &Config) -> Vec<Rule> {
        let mut seen = HashSet::new();
        let asked = |r: &&Rule| r.enabled && r.is_podcast() && self.only.is_none_or(|o| r.id == o);
        let all = cfg.playlists.iter().filter(asked);
        all.filter(|r| seen.insert(r.id.clone())).cloned().collect()
    }

    pub fn any(&self) -> bool {
        !self.rules(&self.store.load()).is_empty()
    }

    /// `None` when nothing was started; otherwise, is there something new for the devices?
    pub fn start(&self) -> Option<bool> {
        if !self.any() {
            return None;
        }
        let running = if self.quiet {
            self.state.start_automatic(Task::Podcast)?
        } else {
            self.state.start(Task::Podcast)?
        };
        if self.quiet && self.store.load().paused {
            return None;
        }
        let changed = self.run(&running);
        if running.cancelled() {
            self.state.note(Msg::new("rip.stopped"));
        }
        // As with songs: said before this download is over.
        if changed {
            self.state.something_new();
        }
        Some(changed)
    }

    /// Returns true when there is something new for the devices.
    pub fn run(&self, running: &Running) -> bool {
        let mut changed = false;
        let rules = self.rules(&self.store.load());
        for (at, rule) in rules.iter().enumerate() {
            running.turn(rule, rules[at + 1..].iter());
            let mut part = running.part(&download_part(rule));
            // Another rule is being removed, which does not take long.
            while part.is_none() && !running.cancelled() {
                std::thread::sleep(Duration::from_millis(50));
                part = running.part(&download_part(rule));
            }
            if running.cancelled() {
                break;
            }
            // As it is now: the user can have changed or removed it.
            let cfg = self.store.load();
            if let Some(rule) = self.rules(&cfg).into_iter().find(|r| r.id == rule.id) {
                let on_a_device = |r: &Rule| r.id == rule.id && !r.device.is_empty();
                if self.one(&cfg, &rule, running) && cfg.playlists.iter().any(on_a_device) {
                    changed = true;
                    self.state.came(&rule.id, Path::new(""));
                }
            }
        }
        changed
    }

    /// Get an episode, and look whether it is one that can be played.
    fn get(
        &self,
        episode: &Episode,
        dir: &Path,
        name: &str,
        running: &Running,
    ) -> Result<(), String> {
        // Hidden, so that no sync takes a half one.
        let part = dir.join(format!(".download-{}.{}", episode.id, episode.kind));
        let result = self.web.save(&episode.url, &part, &|| running.cancelled()).and_then(|()| {
            let plays =
                self.env.tool("ffmpeg").is_none() || rate_and_cover(self.env, &part).is_some();
            if !plays {
                return Err("not a sound file".into());
            }
            // Put there by somebody else while the episode came in.
            if dir.join(name).symlink_metadata().is_ok() {
                return Err("another file has this name".into());
            }
            fs::rename(&part, dir.join(name)).map_err(|e| e.to_string())
        });
        let _ = fs::remove_file(&part);
        if let (Err(why), false) = (&result, running.cancelled()) {
            self.state.write(&format!("download failed: {}: {why}", episode.name()));
        }
        result
    }

    /// Returns true when there are other episodes than before.
    fn one(&self, cfg: &Config, rule: &Rule, running: &Running) -> bool {
        let name = &rule.name;
        let stop = || running.cancelled();
        let feed = match self.feeds.get(self.web, &rule.feed, self.quiet, &stop) {
            Ok(feed) => {
                self.state.set_broken(&rule.id, "", None);
                feed
            }
            // Stopped by the user: that says nothing about the podcast.
            Err(_) if running.cancelled() => return false,
            Err(why) => {
                let said = why.text(&cfg.language);
                let news = self.state.set_broken(&rule.id, "", Some(why));
                if news || !self.quiet {
                    self.state.note(Msg::new("rip.skipped").with("name", name).with("why", said));
                }
                return false;
            }
        };
        let dir = cfg.rule_dir(rule, &self.env.home);
        let Some(dir) = dir.filter(|d| fs::create_dir_all(d).is_ok()) else {
            self.state.note(Msg::new("rip.bad_folder").with("name", name));
            return false;
        };
        let Some(_alone) = self.state.alone(&dir, &stop) else { return false };
        let index = Index::load(&dir);
        let here = |index: &Index, id: &str| {
            index.files.get(id).is_some_and(|name| dir.join(name).is_file())
        };
        let keep = rule.keep.max(1) as usize;
        let newest = &feed.episodes[..keep.min(feed.episodes.len())];
        let missing: Vec<&Episode> = newest.iter().filter(|e| !here(&index, &e.id)).collect();
        self.state.keep_missed(&rule.id, &|id| missing.iter().any(|e| e.id == id));
        // Another file can have this name, also one of the user.
        let mut taken: HashSet<String> = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| same_name_key(&e.file_name().to_string_lossy()))
            .collect();
        let mut waiting = VecDeque::new();
        for episode in &missing {
            if self.quiet && self.state.missed_lately(&rule.id, &episode.id) {
                continue;
            }
            let base = sanitize(&episode.name());
            let mut names = std::iter::once(format!("{base}.{}", episode.kind))
                .chain((2..).map(|n| format!("{base} ({n}).{}", episode.kind)));
            if let Some(file) = names.find(|n| taken.insert(same_name_key(n))) {
                waiting.push_back((*episode, file));
            }
        }
        let of = waiting.len();
        let have = newest.len() - missing.len();
        let work = Mutex::new(Work { index, waiting, ..Work::default() });
        let locked = || work.lock().unwrap_or_else(|e| e.into_inner());
        let next = || {
            let mut w = locked();
            let (episode, file) = w.waiting.pop_front().filter(|_| !running.cancelled())?;
            w.busy.push(episode);
            w.started += 1;
            w.show(running);
            running.progress(
                Msg::new("rip.progress")
                    .with("name", name)
                    .with("at", w.started)
                    .with("of", of)
                    .with("track", episode.name())
                    .with("id", &rule.id)
                    .with("have", have + w.fresh)
                    .with("all", newest.len()),
            );
            Some((episode, file))
        };
        std::thread::scope(|threads| {
            for _ in 0..AT_ONCE.min(of) {
                threads.spawn(|| {
                    while let Some((episode, file)) = next() {
                        let (mut came, mut gone) = (false, false);
                        for time in 0..TRIES {
                            if time > 0 && !running.cancelled() {
                                std::thread::sleep(self.pause);
                            }
                            if running.cancelled() {
                                break;
                            }
                            let got = self.get(episode, &dir, &file, running);
                            came = got.is_ok();
                            // Another try does not help then.
                            gone = got.is_err_and(|why| why == NO_FILE);
                            if came || gone {
                                break;
                            }
                        }
                        let mut w = locked();
                        w.busy.retain(|e| e.id != episode.id);
                        w.show(running);
                        if came {
                            w.fresh += 1;
                            w.index.files.insert(episode.id.clone(), file.clone());
                            w.index.made.insert(file);
                            let _ = w.index.save(&dir);
                            self.state.keep_missed(&rule.id, &|id| id != episode.id);
                        } else if !running.cancelled() {
                            w.failed += 1;
                            let name_of = episode.name();
                            let first = self.state.missed(&rule.id, &episode.id, &name_of, gone);
                            if first || !self.quiet {
                                let key = if gone { "rip.missed_no_file" } else { "rip.missed" };
                                let why = Msg::new(key).with("name", name);
                                self.state.note(why.with("track", name_of));
                            }
                            w.news |= first;
                        }
                    }
                });
            }
        });
        let Work { mut index, fresh, failed, news, .. } =
            work.into_inner().unwrap_or_else(|e| e.into_inner());
        // An episode makes room only for one that is here: until then the older one stays.
        let before = index.playlists.get(&rule.id).cloned().unwrap_or_default();
        let have = newest.iter().filter(|e| here(&index, &e.id)).count();
        let stays = if running.cancelled() { usize::MAX } else { keep - have };
        let track =
            |id: &str, title: String| Track { video_id: id.into(), title, artist: String::new() };
        let mut now: Vec<Track> = newest.iter().map(|e| track(&e.id, e.name())).collect();
        let older = before.iter().filter(|id| !newest.iter().any(|e| e.id == **id));
        now.extend(older.filter(|id| here(&index, id)).take(stays).map(|id| {
            track(id, index.names.get(id).cloned().unwrap_or_else(|| index.files[id].clone()))
        }));
        let mut removed = 0;
        for file in index.update(&rule.id, &now) {
            removed += usize::from(fs::remove_file(dir.join(&file)).is_ok());
            index.made.remove(&file);
        }
        if index.save(&dir).is_err() {
            self.state.note(Msg::new("rip.bad_folder").with("name", name));
            return false;
        }
        let changed = fresh + removed > 0 || index.playlists.get(&rule.id) != Some(&before);
        if fresh + removed > 0 || news || !self.quiet {
            self.state.note(
                Msg::new("podcast.done")
                    .with("name", name)
                    .with("new", fresh)
                    .with("removed", removed)
                    .with("failed", failed),
            );
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Device;

    fn item(n: usize) -> String {
        format!(
            "<item><title>Part {n}</title><guid>g{n}</guid><pubDate>Tue, {n:02} Jan 2030 10:00:00 GMT</pubDate>\
             <enclosure url=\"https://example.test/{n}?a=1&amp;b=2\" type=\"audio/mpeg\"/></item>"
        )
    }
    fn feed(items: &[usize]) -> String {
        let items: String = items.iter().map(|n| item(*n)).collect();
        format!("<?xml version=\"1.0\"?><rss><channel><title>Show</title>{items}</channel></rss>")
    }

    /// Answers with this feed; an episode that `fails` does not come in.
    #[derive(Default)]
    struct Made {
        feed: Mutex<Option<String>>,
        fails: Mutex<Vec<String>>,
        asked: Mutex<Vec<String>>,
    }
    impl Made {
        fn say(&self, text: Option<String>) {
            *self.feed.lock().unwrap() = text;
        }
        fn fail(&self, episodes: &[usize]) {
            *self.fails.lock().unwrap() = episodes.iter().map(|n| format!("/{n}?")).collect();
        }
    }
    impl Fetch for Made {
        fn text(
            &self,
            url: &str,
            _: &Seen,
            _: &dyn Fn() -> bool,
        ) -> Result<Option<(String, Seen)>, Msg> {
            self.asked.lock().unwrap().push(url.into());
            let text = self.feed.lock().unwrap().clone();
            text.map(|t| Some((t, Seen { etag: Some("x".into()), modified: None })))
                .ok_or_else(|| Msg::new("podcast.offline"))
        }
        fn save(&self, url: &str, to: &Path, _: &dyn Fn() -> bool) -> Result<(), String> {
            self.asked.lock().unwrap().push(url.into());
            if url.contains("lost") {
                return Err(NO_FILE.into());
            }
            if self.fails.lock().unwrap().iter().any(|f| url.contains(f)) {
                fs::write(to, "ha").unwrap();
                return Err("not complete".into());
            }
            fs::write(to, url).map_err(|e| e.to_string())
        }
    }

    struct World {
        dir: tempfile::TempDir,
        env: Env,
        state: State,
        store: Store,
        feeds: Feeds,
        web: Made,
    }
    impl World {
        fn new(keep: u32) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let at = dir.path();
            let env = Env { home: at.into(), data: at.join("data"), bins: vec![] };
            let store = Store { path: at.join("c.json"), older: at.join("d.json") };
            let rule = Rule {
                name: "Show".into(),
                id: "feed:1".into(),
                device: "mass:U-1".into(),
                rip_dir: "Show".into(),
                feed: "https://example.test/feed".into(),
                keep,
                ..Rule::default()
            };
            store.save(&Config { playlists: vec![rule], ..Config::default() }).unwrap();
            let state = State::new(at.join("x.log"));
            World { dir, env, state, store, feeds: Feeds::default(), web: Made::default() }
        }
        fn run(&self, quiet: bool) -> bool {
            let podcasts = Podcasts {
                env: &self.env,
                state: &self.state,
                store: &self.store,
                feeds: &self.feeds,
                web: &self.web,
                pause: Duration::ZERO,
                quiet,
                only: None,
            };
            podcasts.start().unwrap()
        }
        fn folder(&self) -> std::path::PathBuf {
            self.dir.path().join("Music/OffSync/Show")
        }
        fn here(&self) -> Vec<String> {
            let files = crate::files::audio_files(&self.folder());
            files.iter().map(|p| crate::files::file_name(p)).collect()
        }
    }
    fn names(parts: &[usize]) -> Vec<String> {
        parts.iter().map(|n| format!("2030-01-{n:02} Part {n}.mp3")).collect()
    }

    #[test]
    fn a_feed_gives_its_episodes_with_the_newest_first() {
        let text = "\u{feff}<?xml version='1.0'?><rss><channel><title>A &amp; B</title>\
            <image><title>Not this</title></image><itunes:author>Me</itunes:author>\
            <item><title><![CDATA[Old <b>]]></title><pubDate>Mon, 01 Jan 2029 10:00:00 +0100</pubDate>\
            <enclosure url='http://example.test/a.m4a?x' type=''/></item>\
            <item><title>Film</title><enclosure url='https://example.test/f.mp4' type='video/mp4'/></item>\
            <item><title>Text only</title></item>\
            <item><title>New &#233;n\n beter</title><guid>n</guid><pubDate>Fri, 4 Jan 2030 23:30:00 GMT</pubDate>\
            <enclosure url='https://example.test/n' type='audio/mpeg'/></item>\
            <item><title>Twice</title><guid>n</guid><enclosure url='https://example.test/2' type='audio/mpeg'/></item>\
            <item><title>Bad</title><enclosure url='file:///etc/passwd' type='audio/mpeg'/></item>\
            </channel></rss>";
        let feed = read(text).unwrap();
        assert_eq!((&feed.title[..], &feed.author[..]), ("A & B", "Me"));
        let all: Vec<_> = feed.episodes.iter().map(|e| (e.name(), e.kind)).collect();
        let want = [("2030-01-04 New én beter", "mp3"), ("2029-01-01 Old <b>", "m4a")];
        assert_eq!(all, want.map(|(n, k)| (n.to_string(), k)));
        // A part of a feed, or a page of a site, is no feed.
        assert_eq!(read(&text[..text.len() - 20]), None);
        assert_eq!(read("<html><body>Hello</body></html>"), None);
        assert_eq!(read("hello"), None);
    }

    #[test]
    fn a_feed_that_is_not_quite_right_loses_no_episode() {
        // An address with a bare `&`, and a picture before the sound.
        let bare = feed(&[3, 2]).replace("&amp;", "&");
        let bare = bare.replace(
            "<enclosure",
            "<enclosure url='https://example.test/p.jpg' type='image/jpeg'/><enclosure",
        );
        let urls: Vec<String> = read(&bare).unwrap().episodes.into_iter().map(|e| e.url).collect();
        assert_eq!(urls, ["https://example.test/3?a=1&b=2", "https://example.test/2?a=1&b=2"]);
        // The oldest first, with a day that says nothing.
        let days = |text: &str| -> Vec<String> {
            read(text).unwrap().episodes.into_iter().map(|e| e.title).collect()
        };
        let odd = feed(&[1, 2, 3, 4]).replace("Tue, 02 Jan 2030 10:00:00 GMT", "soon");
        assert_eq!(days(&odd), ["Part 4", "Part 3", "Part 2", "Part 1"]);
        let odd = feed(&[4, 3, 2, 1]).replace("Tue, 04 Jan 2030 10:00:00 GMT", "");
        assert_eq!(days(&odd), ["Part 4", "Part 3", "Part 2", "Part 1"]);
        // So deep is nothing that is a feed, and it takes no time to say so.
        let deep = format!("<rss>{}{}</rss>", "<a>".repeat(80_000), "</b>".repeat(80_000));
        assert_eq!(read(&deep), None);
    }

    #[test]
    fn a_day_is_read_however_it_is_written() {
        let nine = moment("Mon, 07 Jan 2030 09:00:00 GMT").unwrap();
        assert_eq!(nine, (1893834000 + 172800, "2030-01-07".into()));
        for same in [
            "Monday, 7 January 2030 9:00:00 +0000",
            "7 Jan 2030 10:00:00 +01:00",
            "Mon, 07 Jan 2030 04:00 EST",
            "2030-01-07T09:00:00Z",
            "2030-01-07 09:00:00",
        ] {
            assert_eq!(moment(same).map(|m| m.0), Some(nine.0), "{same}");
        }
        assert_eq!(moment("Sat, 7 Sept 2030 24:00:00 +0200").unwrap().1, "2030-09-07");
        for no in ["", "soon", "31 Feb 2030", "2030", "7 Jan 2030 x:y"] {
            assert_eq!(moment(no), None, "{no}");
        }
    }

    #[test]
    fn a_server_that_cannot_say_what_changed_is_asked_when_a_device_waits() {
        struct Plain(Mutex<usize>);
        impl Fetch for Plain {
            fn text(
                &self,
                _: &str,
                _: &Seen,
                _: &dyn Fn() -> bool,
            ) -> Result<Option<(String, Seen)>, Msg> {
                *self.0.lock().unwrap() += 1;
                Ok(Some((feed(&[1]), Seen::default())))
            }
            fn save(&self, _: &str, _: &Path, _: &dyn Fn() -> bool) -> Result<(), String> {
                Err("not used".into())
            }
        }
        let (web, feeds) = (Plain(Mutex::new(0)), Feeds::default());
        let look = || {
            feeds.get(&web, "https://example.test/f", true, &|| false).unwrap();
            *web.0.lock().unwrap()
        };
        assert_eq!((look(), look()), (1, 1));
        feeds.ask_all();
        assert_eq!((look(), look()), (2, 2));
    }

    #[test]
    fn only_the_newest_stay_and_a_file_of_the_user_too() {
        let w = World::new(2);
        w.web.say(Some(feed(&[3, 2, 1])));
        assert!(w.run(true));
        assert_eq!(w.here(), names(&[2, 3]));
        fs::write(w.folder().join("Mine.mp3"), "x").unwrap();
        assert!(!w.run(true));
        w.web.say(Some(feed(&[4, 3, 2, 1])));
        assert!(w.run(true));
        assert_eq!(w.here(), [names(&[3, 4]), vec!["Mine.mp3".into()]].concat());
        // Fewer: at once. More: the older one comes back.
        w.store.change(|c| c.playlists[0].keep = 1).unwrap();
        w.run(true);
        assert_eq!(w.here().len(), 2);
        w.store.change(|c| c.playlists[0].keep = 3).unwrap();
        w.run(true);
        assert_eq!(w.here().len(), 4);
    }

    #[test]
    fn without_a_good_feed_nothing_goes() {
        let w = World::new(1);
        w.web.say(Some(feed(&[1])));
        w.run(true);
        for bad in [None, Some(feed(&[])), Some("<html>".into()), Some(feed(&[2])[..150].into())] {
            w.web.say(bad);
            assert!(!w.run(true));
            assert_eq!(w.here(), names(&[1]));
            assert!(w.state.broken("feed:1", "").is_some());
        }
        w.web.say(Some(feed(&[2, 1])));
        w.run(true);
        assert_eq!((w.here(), w.state.broken("feed:1", "")), (names(&[2]), None));
    }

    #[test]
    fn the_older_episode_stays_until_the_new_one_is_here() {
        let w = World::new(1);
        w.web.say(Some(feed(&[1])));
        w.run(true);
        w.web.say(Some(feed(&[2, 1])));
        w.web.fail(&[2]);
        w.run(true);
        assert_eq!(w.here(), names(&[1]));
        assert_eq!(fs::read_dir(w.folder()).unwrap().count(), 2);
        assert!(w.state.missed_lately("feed:1", &mark("g2")));
        // Tried three times, and then left for a while.
        let tries = |w: &World| {
            w.web.asked.lock().unwrap().iter().filter(|u| u.contains("/2?a=1&b=2")).count()
        };
        w.run(true);
        assert_eq!(tries(&w), TRIES);
        w.web.fail(&[]);
        w.run(false);
        assert_eq!(w.here(), names(&[2]));
        assert!(!w.state.missed_lately("feed:1", &mark("g2")));
    }

    #[test]
    fn an_episode_that_the_server_lost_is_said_and_asked_once() {
        let w = World::new(3);
        let lost =
            feed(&[3, 2, 1]).replacen("https://example.test/2", "https://example.test/lost", 1);
        assert!(lost.contains("/lost"), "{lost}");
        w.web.say(Some(lost));
        w.run(true);
        assert_eq!(w.here(), names(&[1, 3]));
        let asked = || w.web.asked.lock().unwrap().iter().filter(|u| u.contains("lost")).count();
        assert_eq!(asked(), 1);
        let missed = w.state.view("en").missed;
        assert_eq!(missed[0].songs[0].why, "the file is missing on the server of the podcast");
        w.run(true);
        assert_eq!(asked(), 1);
    }

    #[test]
    fn an_episode_has_a_page_or_else_that_of_the_podcast() {
        let web = Made::default();
        let text = feed(&[3, 2, 1])
            .replace("<title>Show</title>", "<title>Show</title><link>https://example.test/</link>")
            .replace("<guid>g3", "<link>https://example.test/3?a=1&amp;b=2</link><guid>g3")
            .replace("<guid>g2", "<link>file:///etc/passwd</link><guid>g2");
        web.say(Some(text));
        let feeds = Feeds::default();
        let page = |n: &str| feeds.page(&web, "https://example.test/feed", n);
        assert_eq!(page("2030-01-03 Part 3").unwrap(), "https://example.test/3?a=1&b=2");
        for other in ["2030-01-02 Part 2", "2030-01-01 Part 1", "gone"] {
            assert_eq!(page(other).unwrap(), "https://example.test/");
        }
        assert_eq!(web.asked.lock().unwrap().len(), 1);
        web.say(Some(feed(&[1])));
        let none = Feeds::default().page(&web, "https://example.test/feed", "x");
        assert_eq!(none.unwrap_err().key, "podcast.no_page");
        assert_eq!(open("file:///etc/passwd").unwrap_err().key, "podcast.no_page");
    }

    #[test]
    fn a_podcast_is_found_by_name_by_address_and_by_its_page_at_apple() {
        let web = Made::default();
        web.say(Some(
            r#"{"results":[{"collectionName":"Show","artistName":"Me","feedUrl":"https://example.test/feed"},
            {"collectionName":"No feed"},{"collectionName":"Bad","feedUrl":"file:///x"}]}"#
                .into(),
        ));
        let found = search(&web, "my show & more", "nl").unwrap();
        assert_eq!(found.len(), 1);
        let page = "https://podcasts.apple.com/nl/podcast/show/id123?i=9";
        assert_eq!(search(&web, page, "nl").unwrap(), found);
        let asked = web.asked.lock().unwrap().clone();
        assert!(asked[0].ends_with("country=NL&term=my+show+%26+more"));
        assert_eq!(asked[1], "https://itunes.apple.com/lookup?id=123");
        web.say(Some(feed(&[1])));
        let one = search(&web, " feed://example.test/feed ", "nl").unwrap();
        assert_eq!((&one[0].id, &one[0].title), (&found[0].id, &found[0].title));
        // An address can hold a key: it never goes out as words to search for.
        for typed in ["example.test/feed?key=k", "itpc://example.test/feed?key=k"] {
            search(&web, typed, "nl").unwrap();
            let last = web.asked.lock().unwrap().last().cloned().unwrap();
            assert_eq!(last, "https://example.test/feed?key=k");
        }
        let before = web.asked.lock().unwrap().len();
        for wrong in [
            "itpc:example.test/feed?key=k",
            "https://example.test:99999/f?key=k",
            "my example.test/f?key=k",
        ] {
            if let Err(why) = search(&web, wrong, "nl") {
                assert_eq!(why.key, "podcast.no_feed");
            }
        }
        let asked = web.asked.lock().unwrap()[before..].to_vec();
        assert!(asked.iter().all(|a| !a.contains("apple")), "{asked:?}");
        // A name with a stroke is a name.
        web.say(Some("{}".into()));
        assert_eq!(search(&web, "This/That feat. Me", "nl"), Ok(vec![]));
        web.say(Some("<html></html>".into()));
        assert_eq!(
            search(&web, page.replace("apple", "x").as_str(), "nl").unwrap_err().key,
            "podcast.no_feed"
        );
    }

    #[test]
    fn a_device_shows_the_name_of_the_user_and_is_found_by_its_own() {
        let mut d = Device { name: "SWIM".into(), kind: "mass".into(), ..Device::default() };
        assert_eq!((d.shown(), &d.key()[..]), ("SWIM", "mass:SWIM"));
        d.alias = "  Red \n player ".into();
        let cfg = Config { devices: vec![d], ..Config::default() }.tidy();
        assert_eq!(cfg.devices[0].shown(), "Red player");
        assert_eq!(cfg.devices[0].key(), "mass:SWIM");
    }
}
