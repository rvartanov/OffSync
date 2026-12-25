//! Keep a playlist of one music service the same on another. One direction: the source decides, the
//! target follows. This goes by itself; a song that has no good match is left for the user. It takes out of the target only what it put there itself, and only when the user wants that.

use crate::config::{Link, Store};
use crate::files::write_private;
use crate::i18n::Msg;
use crate::songs::{offers, plain, same_name, Offer, Song, Sure};
use crate::state::{Running, State, Task};
use crate::ytm;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Playlist {
    pub id: String,
    pub title: String,
    /// Can songs be added? Not to a list that fills itself.
    pub writable: bool,
}

/// A song in a playlist. `handle`: how the service names this place in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub handle: String,
    pub song: Song,
}

#[derive(Clone, Debug, Default)]
pub struct Listing {
    pub items: Vec<Item>,
    /// Still in the playlist, but without a number now.
    pub unplayable: Vec<Song>,
}

/// What came of adding songs. With an error, a part can still have been added.
#[derive(Debug, Default)]
pub struct Added {
    pub done: Vec<String>,
    /// No longer at the service.
    pub gone: Vec<String>,
    /// The service does not take these; the others are fine.
    pub refused: Vec<String>,
    /// Not added, because they are in the playlist already.
    pub there: Vec<String>,
    /// There was no clear answer: these can be in the playlist, or come there.
    pub unsure: Vec<String>,
    /// Nothing was added, because of one of them. Ask for each alone.
    pub one_by_one: bool,
    pub error: Option<Msg>,
}

/// What OffSync needs of a music service.
pub trait Service {
    fn playlists(&mut self) -> Result<Vec<Playlist>, Msg>;
    /// All of it, or an error. Never a part.
    fn songs(&mut self, playlist: &str) -> Result<Listing, Msg>;
    /// Songs of the service that can be this one.
    fn like(&mut self, song: &Song) -> Result<Vec<Song>, Msg>;
    fn search(&mut self, text: &str) -> Result<Vec<Song>, Msg>;
    fn create(&mut self, name: &str) -> Result<String, Msg>;
    fn add(&mut self, playlist: &str, songs: &[String]) -> Result<Added, Msg>;
    fn remove(&mut self, playlist: &str, items: &[Item]) -> Result<(), Msg>;
    /// When to look again for a song that was not found.
    fn look_again_after(&self) -> Duration;
    /// As `like`, but only what costs nothing to look in.
    fn near(&mut self, _song: &Song) -> Result<Vec<Song>, Msg> {
        Ok(vec![])
    }
    /// Another number when the service can look in more places than before.
    fn reach(&self) -> u32 {
        0
    }
    /// A song that comes into the playlist only later, and with another number.
    fn comes_later(&self, _id: &str) -> bool {
        false
    }
}

pub struct YouTube<'a> {
    pub web: &'a mut dyn ytm::Browse,
    /// Between two searches.
    pub pause: Duration,
}

impl Service for YouTube<'_> {
    fn playlists(&mut self) -> Result<Vec<Playlist>, Msg> {
        let list = ytm::library(self.web)?;
        // The other kinds are lists that YouTube makes.
        let own = |id: &str| id.starts_with("PL");
        Ok(list
            .into_iter()
            .map(|p| Playlist { writable: own(&p.id), id: p.id, title: p.title })
            .collect())
    }
    fn songs(&mut self, playlist: &str) -> Result<Listing, Msg> {
        ytm::listing(self.web, playlist)
    }
    fn like(&mut self, song: &Song) -> Result<Vec<Song>, Msg> {
        // One way of asking often misses a song that is there. Go on until a good one is found.
        let (artist, title) = plain(song);
        let ways = [
            (format!("{} {}", song.artist, song.title), ytm::SONGS),
            (format!("{artist} {title}"), ytm::SONGS),
            // For an artist that YouTube calls otherwise.
            (title.clone(), ytm::SONGS),
            (format!("{artist} {title}"), ytm::VIDEOS),
        ];
        let mut asked = HashSet::new();
        let mut found = Vec::new();
        for (text, kind) in ways {
            let text = text.trim().to_string();
            if text.is_empty() || !asked.insert((text.clone(), kind)) {
                continue;
            }
            std::thread::sleep(self.pause);
            found.extend(ytm::search(self.web, &text, kind)?);
            if best(song, found.clone()).is_some() {
                break;
            }
        }
        Ok(found)
    }
    fn search(&mut self, text: &str) -> Result<Vec<Song>, Msg> {
        ytm::search(self.web, text, ytm::SONGS)
    }
    fn create(&mut self, name: &str) -> Result<String, Msg> {
        ytm::create(self.web, name)
    }
    fn add(&mut self, playlist: &str, songs: &[String]) -> Result<Added, Msg> {
        ytm::add(self.web, playlist, songs)?;
        Ok(Added { done: songs.to_vec(), ..Added::default() })
    }
    fn remove(&mut self, playlist: &str, items: &[Item]) -> Result<(), Msg> {
        ytm::remove(self.web, playlist, items)
    }
    fn look_again_after(&self) -> Duration {
        Duration::from_secs(7 * 24 * 3600)
    }
}

/// What is known of one song of the source.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Match {
    pub song: Song,
    /// Its place in the source.
    pub at: usize,
    /// The same song at the target.
    pub pick: Option<Song>,
    /// The user does not want this one.
    pub skip: bool,
    /// The user chose it, so OffSync does not change it.
    chosen: bool,
    /// The pick is another recording of the song. OffSync found nothing better.
    pub other: bool,
    /// What it can be, when that is not certain. For the user to choose.
    pub offers: Vec<Offer>,
    /// How often the target would not take it.
    pub refused: u32,
    /// When OffSync looked for it, in seconds.
    looked: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
struct Kept {
    source: String,
    /// By the number of the song at the source.
    songs: BTreeMap<String, Match>,
    /// What OffSync put in the target. Only these are ever taken out.
    added: BTreeSet<String>,
    /// Put there by OffSync, after which the user chose another song.
    wrong: BTreeSet<String>,
    /// Added by OffSync and taken out by the user. They stay out, and are not OffSync's any more.
    taken_out: BTreeSet<String>,
    /// OffSync made the target playlist.
    made: bool,
    /// And began to fill it, so that it has to be read from then on.
    tried: bool,
    /// Added by OffSync, but not seen in the target yet. There they get another number.
    sent: BTreeMap<String, Song>,
    /// Being added, since when in seconds. After a clear answer they are no longer here.
    trying: BTreeMap<String, u64>,
    /// Which way of comparing found nothing for the songs without a match.
    way: u32,
}

impl Kept {
    /// Songs that OffSync added get the number that they have in the target. When two there look the
    /// same, one of them can be the user's: then neither is OffSync's.
    fn arrive(&mut self, there: &[Item]) {
        for (id, song) in std::mem::take(&mut self.sent) {
            let found = twins(there, &song);
            let Some(first) = found.first() else {
                self.sent.insert(id, song);
                continue;
            };
            let new = &first.song.id;
            for set in [&mut self.added, &mut self.wrong] {
                if set.remove(&id) && found.len() == 1 {
                    set.insert(new.clone());
                }
            }
            self.renumber(&id, &first.song);
        }
    }

    /// Songs that are in the target already by the user's own hand, or after an unclear answer.
    fn own(&mut self, there: &[Item], comes_later: impl Fn(&str) -> bool) {
        let picks = self.songs.values().filter_map(|m| m.pick.clone());
        let picks: Vec<Song> = picks.filter(|p| comes_later(&p.id)).collect();
        for pick in picks {
            if self.sent.contains_key(&pick.id) {
                continue;
            }
            if let Some(first) = twins(there, &pick).first() {
                self.taken_out.remove(&pick.id);
                self.trying.remove(&pick.id);
                self.renumber(&pick.id, &first.song);
            }
        }
    }

    fn renumber(&mut self, old: &str, new: &Song) {
        for m in self.songs.values_mut().filter(|m| m.pick.as_ref().is_some_and(|p| p.id == old)) {
            m.pick = Some(new.clone());
        }
    }

    fn wanted(&self) -> BTreeSet<String> {
        self.songs.values().filter_map(|m| Some(m.pick.as_ref()?.id.clone())).collect()
    }
}

#[derive(Serialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Count {
    pub found: usize,
    /// Of those, the ones that are another recording.
    pub other: usize,
    /// Waiting for a choice of the user.
    pub open: usize,
    pub missing: usize,
    pub skipped: usize,
}

type Links = BTreeMap<String, Kept>;

/// The matches of all rules, in the app's own folder. Losing it only means looking again.
pub struct Memory {
    path: PathBuf,
    data: Mutex<Links>,
}

impl Memory {
    pub fn load(path: PathBuf) -> Self {
        let text = fs::read_to_string(&path).unwrap_or_default();
        Memory { path, data: Mutex::new(serde_json::from_str(&text).unwrap_or_default()) }
    }

    fn lock(&self) -> MutexGuard<'_, Links> {
        self.data.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn get(&self, link: &str) -> Kept {
        self.lock().get(link).cloned().unwrap_or_default()
    }

    /// On disk first, so that what is known here is also known after a crash.
    fn put(&self, link: &str, kept: &Kept) -> io::Result<()> {
        let mut data = self.lock();
        if data.get(link) == Some(kept) {
            return Ok(());
        }
        let mut next = data.clone();
        next.insert(link.into(), kept.clone());
        let text = serde_json::to_string(&next).map_err(io::Error::other)?;
        write_private(&self.path, text.as_bytes())?;
        *data = next;
        Ok(())
    }

    /// Forget the rules that are gone. Then their songs in the target are no longer OffSync's.
    fn keep_only(&self, links: &[Link]) {
        let mut data = self.lock();
        let before = data.len();
        data.retain(|id, _| links.iter().any(|l| l.id == *id));
        if data.len() != before {
            if let Ok(text) = serde_json::to_string(&*data) {
                let _ = write_private(&self.path, text.as_bytes());
            }
        }
    }

    pub fn count(&self, link: &str) -> Count {
        let mut n = Count::default();
        if let Some(kept) = self.lock().get(link) {
            for m in kept.songs.values() {
                n.other += usize::from(m.other && m.pick.is_some() && !m.skip && m.refused == 0);
                *(match m {
                    Match { skip: true, .. } => &mut n.skipped,
                    Match { pick: Some(_), refused: 0, .. } => &mut n.found,
                    Match { pick: Some(_), .. } => &mut n.missing,
                    Match { offers, .. } if offers.is_empty() => &mut n.missing,
                    _ => &mut n.open,
                }) += 1;
            }
        }
        n
    }

    /// In the order of the source.
    pub fn matches(&self, link: &str) -> Vec<Match> {
        let mut list: Vec<Match> =
            self.lock().get(link).map(|k| k.songs.values().cloned().collect()).unwrap_or_default();
        list.sort_by_key(|m| m.at);
        list
    }

    /// The user's own choice for one song; `None`: do not bring this one over. A wrong song that
    /// OffSync put in the target goes out with the next update.
    pub fn choose(
        &self,
        state: &State,
        link: &str,
        song: &str,
        pick: Option<Song>,
    ) -> Result<(), Msg> {
        let _alone = state.start(Task::Link).ok_or_else(|| Msg::new("link.busy"))?;
        let mut kept = self.get(link);
        let m = kept.songs.get_mut(song).ok_or_else(|| Msg::new("link.song_gone"))?;
        let before = std::mem::replace(&mut m.pick, pick.clone());
        m.skip = pick.is_none();
        (m.refused, m.chosen, m.other) = (0, true, false);
        let wanted = kept.wanted();
        kept.wrong.extend(before.map(|s| s.id).filter(|id| kept.added.contains(id)));
        kept.wrong.retain(|id| !wanted.contains(id));
        self.put(link, &kept).map_err(|_| Msg::new("save.failed"))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Start {
    /// The user asks for it.
    Now,
    /// By OffSync itself.
    Automatic,
}

pub struct Runner<'a> {
    pub state: &'a State,
    pub store: &'a Store,
    pub memory: &'a Memory,
}

/// One run of a rule.
struct Pass<'a> {
    link: &'a Link,
    start: Start,
    running: &'a Running<'a>,
    /// What went wrong at the web of the service.
    late: Option<Msg>,
}

/// Goes up when OffSync gets better at finding songs. Then it looks again for what is missing.
const WAY: u32 = 3;

/// How many songs go to a service at once.
const BATCH: usize = 25;

fn unsaved(_: io::Error) -> Msg {
    Msg::new("save.failed")
}

/// The same song, if it is there.
pub(crate) fn best(song: &Song, found: Vec<Song>) -> Option<Song> {
    let first = offers(song, found).into_iter().next()?;
    (first.sure <= Sure::Probable).then_some(first.song)
}

/// The same release of the same song, by what the service itself says of it.
fn same_song(a: &Song, b: &Song) -> bool {
    let text = |s: &Song| [&s.title, &s.artist, &s.album].map(|t| crate::files::normalize(t));
    let near = |a: u32, b: u32| a.abs_diff(b) <= 2;
    text(a) == text(b) && a.seconds.zip(b.seconds).is_some_and(|(a, b)| near(a, b))
}

fn twins<'a>(there: &'a [Item], song: &Song) -> Vec<&'a Item> {
    there.iter().filter(|i| same_song(&i.song, song)).collect()
}

fn seconds_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Something is wrong with the web of a service, while the rest of it can go on.
fn is_web(why: &Msg) -> bool {
    why.key.starts_with("apple.web")
}

/// After an unclear answer OffSync waits this long, in seconds, before it adds the song again.
const UNSURE: u64 = 3600;

/// A playlist that was just made takes a while to get to the web: how often to look, and how long between.
const LOOKS: (u32, Duration) = (6, Duration::from_secs(5));

/// What came of looking for the songs.
enum Looked {
    Stopped,
    /// With what went wrong at a part of the service, while the rest can go on.
    Done(Option<Msg>),
}

impl Runner<'_> {
    pub fn run(&self, id: &str, start: Start, source: &mut dyn Service, target: &mut dyn Service) {
        let running = match start {
            Start::Automatic => self.state.start_automatic(Task::Link),
            _ => self.state.start(Task::Link),
        };
        let Some(running) = running else { return };
        let cfg = self.store.load();
        self.memory.keep_only(&cfg.links);
        let Some(link) = cfg.links.iter().find(|l| l.id == id) else { return };
        if start == Start::Automatic && (cfg.paused || !link.enabled) {
            return;
        }
        let name = link.source.name.clone();
        match self.work(link, start, &running, source, target) {
            Ok(None) => self.state.note(Msg::new("link.stopped").with("name", name)),
            Ok(Some((added, removed))) => {
                self.state.set_broken(id, "", None);
                if start != Start::Automatic || added + removed > 0 {
                    let n = self.memory.count(id);
                    self.state.note(
                        Msg::new("link.done")
                            .with("name", name)
                            .with("added", added)
                            .with("removed", removed)
                            .with("failed", n.open + n.missing),
                    );
                }
            }
            Err(why) => {
                let text = why.text(&cfg.language);
                if self.state.set_broken(id, "", Some(why)) || start != Start::Automatic {
                    self.state.note(Msg::new("link.broken").with("name", name).with("why", text));
                }
            }
        }
    }

    /// `None` when the rule is gone or the settings cannot be saved.
    fn change(&self, id: &str, work: impl FnOnce(&mut Link)) -> Option<Link> {
        let cfg = self
            .store
            .change(|c| {
                if let Some(l) = c.links.iter_mut().find(|l| l.id == id) {
                    work(l);
                }
            })
            .ok()?;
        cfg.links.into_iter().find(|l| l.id == id)
    }

    /// Returns how many songs were added and taken out; `None` when it was stopped.
    fn work(
        &self,
        link: &Link,
        start: Start,
        running: &Running,
        source: &mut dyn Service,
        target: &mut dyn Service,
    ) -> Result<Option<(usize, usize)>, Msg> {
        running.progress(Msg::new("link.reading").with("name", &link.source.name));
        let list = source.songs(&link.source.id)?;
        if list.items.is_empty() {
            return Err(Msg::new("link.empty"));
        }
        let mut kept = self.memory.get(&link.id);
        if kept.source != link.source.id {
            kept = Kept { source: link.source.id.clone(), ..Kept::default() };
        }
        // A list that OffSync made a moment ago and that is still empty cannot always be read.
        let blank = link.target.id.is_empty() || kept.made && !kept.tried;
        let there = if blank { vec![] } else { target.songs(&link.target.id)?.items };
        let way = WAY + 100 * target.reach();
        if start == Start::Now || kept.way != way {
            kept.songs.values_mut().filter(|m| m.pick.is_none()).for_each(|m| m.looked = 0);
            kept.way = way;
        }
        kept.arrive(&there);
        kept.own(&there, |id| target.comes_later(id));
        let late = match self.look_up(link, &list, &there, &mut kept, running, target)? {
            Looked::Stopped => return Ok(None),
            Looked::Done(late) => late,
        };
        // Also for what was found just now.
        kept.own(&there, |id| target.comes_later(id));
        let pass = Pass { link, start, running, late };
        self.write(pass, &list, &there, &mut kept, target)
    }

    /// Find each song at the target.
    fn look_up(
        &self,
        link: &Link,
        list: &Listing,
        there: &[Item],
        kept: &mut Kept,
        running: &Running,
        target: &mut dyn Service,
    ) -> Result<Looked, Msg> {
        let mut late = None;
        let now = seconds_now();
        let again = target.look_again_after().as_secs();
        for (at, item) in list.items.iter().enumerate() {
            let song = &item.song;
            let m = kept.songs.entry(song.id.clone()).or_default();
            (m.song, m.at) = (song.clone(), at);
            if m.skip {
                continue;
            }
            if let Some(pick) = &m.pick {
                // Not brought over yet: the user can have the same song there by now.
                let known =
                    m.chosen || kept.added.contains(&pick.id) || kept.taken_out.contains(&pick.id);
                let known =
                    known || kept.sent.contains_key(&pick.id) || kept.trying.contains_key(&pick.id);
                if known || there.iter().any(|i| i.song.id == pick.id) {
                    continue;
                }
                if let Some(same) = best(song, there.iter().map(|i| i.song.clone()).collect()) {
                    (m.pick, m.other) = (Some(same), false);
                    m.offers.clear();
                } else if target.comes_later(&pick.id) {
                    // What needs no web is better; and without the web this one cannot be added.
                    if let Some(near) = best(song, target.near(song)?) {
                        (m.pick, m.other) = (Some(near), false);
                        m.offers.clear();
                    } else if target.reach() == 0 {
                        (m.pick, m.other, m.looked) = (None, false, 0);
                    }
                }
                if m.pick.is_some() {
                    continue;
                }
            }
            // In the target already, put there by the user. Then it is never added a second time.
            if let Some(same) = best(song, there.iter().map(|i| i.song.clone()).collect()) {
                m.pick = Some(same);
                m.offers.clear();
                continue;
            }
            if m.looked > 0 && now.saturating_sub(m.looked) < again {
                if let Some(near) = best(song, target.near(song)?) {
                    m.pick = Some(near);
                    m.offers.clear();
                }
                continue;
            }
            running.progress(
                Msg::new("link.looking").with("n", at + 1).with("total", list.items.len()),
            );
            let found = target.like(song);
            let mut found = match found {
                Ok(f) => offers(song, f),
                Err(why) if is_web(&why) => {
                    late.get_or_insert(why);
                    continue;
                }
                Err(why) => {
                    // What was found so far does not have to be looked up again.
                    self.memory.put(&link.id, kept).map_err(unsaved)?;
                    return Err(why);
                }
            };
            m.looked = now;
            found.truncate(5);
            m.other = false;
            if let Some(first) = found.first().filter(|o| o.sure != Sure::Doubtful) {
                m.pick = Some(first.song.clone());
                m.other = first.sure == Sure::Recording;
            }
            if m.pick.is_some() && !m.other {
                found.clear();
            }
            m.offers = found;
            if at % 20 == 19 {
                self.memory.put(&link.id, kept).map_err(unsaved)?;
            }
            if running.cancelled() {
                self.memory.put(&link.id, kept).map_err(unsaved)?;
                return Ok(Looked::Stopped);
            }
        }
        self.memory.put(&link.id, kept).map_err(unsaved)?;
        Ok(if running.cancelled() { Looked::Stopped } else { Looked::Done(late) })
    }

    /// Look before each change: the user can stop, switch off or remove the rule at any moment.
    fn may_go_on(&self, link: &Link, start: Start, running: &Running) -> bool {
        let cfg = self.store.load();
        let now = cfg.links.iter().find(|l| l.id == link.id);
        !running.cancelled()
            && now.is_some_and(|l| {
                l.remove == link.remove && (start != Start::Automatic || l.enabled && !cfg.paused)
            })
    }

    fn write(
        &self,
        Pass { link, start, running, mut late }: Pass,
        list: &Listing,
        there: &[Item],
        kept: &mut Kept,
        target: &mut dyn Service,
    ) -> Result<Option<(usize, usize)>, Msg> {
        let save = |kept: &Kept| self.memory.put(&link.id, kept).map_err(unsaved);
        // The source was read completely, so what is not in it left. A song that only lost its
        // number is still there.
        let now: HashSet<&str> = list.items.iter().map(|i| i.song.id.as_str()).collect();
        kept.songs.retain(|id, m| {
            now.contains(id.as_str()) || list.unplayable.iter().any(|u| same_name(u, &m.song))
        });
        let wanted = kept.wanted();
        kept.wrong.retain(|id| !wanted.contains(id));
        for m in kept.songs.values_mut() {
            if m.pick.as_ref().is_some_and(|p| there.iter().any(|i| i.song.id == p.id)) {
                m.refused = 0;
            }
        }
        // What OffSync added before and is not there now was taken out by the user.
        let here: HashSet<&str> = there.iter().map(|i| i.song.id.as_str()).collect();
        let taken: Vec<String> =
            kept.added.iter().filter(|id| !here.contains(id.as_str())).cloned().collect();
        let taken = taken.into_iter().filter(|id| !kept.sent.contains_key(id));
        let taken: Vec<String> = taken.collect();
        for id in taken {
            kept.added.remove(&id);
            kept.wrong.remove(&id);
            kept.taken_out.insert(id);
        }
        kept.taken_out.retain(|id| wanted.contains(id));
        let left: BTreeSet<String> = kept.added.difference(&wanted).cloned().collect();
        if !link.remove {
            // They stay in the target, also when the user wants removal later.
            kept.added.retain(|id| !left.contains(id) || kept.wrong.contains(id));
        }
        let out = left.intersection(&kept.added).filter(|id| here.contains(id.as_str()));
        let out: BTreeSet<String> = out.cloned().collect();
        let ours = kept.added.iter().filter(|id| here.contains(id.as_str())).count();
        // A source that is still being filled looks like this. Then the user says whether it is right.
        if start == Start::Automatic && out.len() >= 5 && out.len() * 2 > ours {
            return Err(Msg::new("link.many").with("count", out.len()));
        }

        let mut seen: HashSet<&str> = there.iter().map(|i| i.song.id.as_str()).collect();
        let mut matches: Vec<&Match> = kept.songs.values().collect();
        // A song that the target would not take before never holds up the others.
        // And what the Music app itself can add goes first.
        let later = |m: &Match| m.pick.as_ref().is_some_and(|p| target.comes_later(&p.id));
        matches.sort_by_key(|m| (later(m), m.refused, m.at));
        let new: Vec<String> = matches
            .iter()
            .filter_map(|m| m.pick.as_ref())
            .filter(|s| !kept.sent.contains_key(&s.id))
            .filter(|s| kept.trying.get(&s.id).is_none_or(|at| at.abs_diff(seconds_now()) > UNSURE))
            .filter(|s| !kept.taken_out.contains(&s.id) && seen.insert(s.id.as_str()))
            .map(|s| s.id.clone())
            .collect();
        save(kept)?;

        let mut playlist = link.target.id.clone();
        if playlist.is_empty() && !new.is_empty() {
            if !self.may_go_on(link, start, running) {
                return Ok(None);
            }
            playlist = target.create(&link.target.name)?;
            let made = playlist.clone();
            // Without this the next update would make another one.
            self.change(&link.id, |l| l.target.id = made).ok_or_else(|| Msg::new("save.failed"))?;
            kept.made = true;
            save(kept)?;
        }
        let mut added = 0;
        let (web, app): (Vec<String>, Vec<String>) =
            new.iter().cloned().partition(|id| target.comes_later(id));
        let mut looks = LOOKS.0;
        let parts = app.chunks(BATCH).chain(web.chunks(BATCH));
        let mut parts: VecDeque<Vec<String>> = parts.map(<[String]>::to_vec).collect();
        while let Some(part) = parts.pop_front() {
            let on_web = part.iter().any(|id| target.comes_later(id));
            if !self.may_go_on(link, start, running) {
                return Ok(None);
            }
            running.progress(Msg::new("link.adding").with("n", added).with("total", new.len()));
            if !kept.tried {
                kept.tried = true;
                save(kept)?;
            }
            if on_web {
                // Known also after a crash, so that nothing is added twice.
                kept.trying.extend(part.iter().map(|id| (id.clone(), seconds_now())));
                save(kept)?;
            }
            let answer = target.add(&playlist, &part);
            if on_web {
                let unsure = |id: &String| answer.as_ref().is_ok_and(|got| got.unsure.contains(id));
                kept.trying.retain(|id, _| !part.contains(id) || unsure(id));
                save(kept)?;
            }
            let got = match answer {
                Ok(got) if got.one_by_one && part.len() > 1 => {
                    part.into_iter().rev().for_each(|id| parts.push_front(vec![id]));
                    continue;
                }
                Ok(got) => got,
                // What the Music app just did takes a while to get there.
                Err(why)
                    if looks > 0
                        && (why.key == "apple.web_not_there"
                            || why.key == "apple.web_other" && added > 0) =>
                {
                    looks -= 1;
                    std::thread::sleep(if cfg!(test) { Duration::ZERO } else { LOOKS.1 });
                    parts.push_front(part);
                    continue;
                }
                // The Music app can still take songs out.
                Err(why) if on_web => {
                    late = Some(why);
                    break;
                }
                Err(why) => {
                    // A refusal: the list is certainly still as it was.
                    let refused = ["yt.not_changed", "yt.signed_out", "yt.expired"];
                    if kept.made && kept.added.is_empty() && refused.contains(&why.key) {
                        kept.tried = false;
                        save(kept)?;
                    }
                    return Err(why);
                }
            };
            added += got.done.len();
            for pick in kept.songs.values().filter_map(|m| m.pick.as_ref()) {
                if got.done.contains(&pick.id) && target.comes_later(&pick.id) {
                    kept.sent.insert(pick.id.clone(), pick.clone());
                }
            }
            kept.added.extend(got.done);
            // The user's own, still on their way to this computer.
            kept.taken_out.extend(got.there.iter().cloned());
            // The songs go one by one, so the first that is missing is the one that went wrong.
            let refused = |id: &String| {
                ![&got.gone, &got.refused, &got.there, &got.unsure].iter().any(|l| l.contains(id))
                    && !kept.added.contains(id)
            };
            let refused = got.error.as_ref().and_then(|_| part.iter().find(|id| refused(id)));
            for m in kept.songs.values_mut() {
                if let Some(id) = m.pick.as_ref().map(|p| &p.id) {
                    if refused == Some(id) || got.refused.contains(id) {
                        m.refused += 1;
                    } else if kept.added.contains(id) {
                        m.refused = 0;
                    }
                }
                // Look for it again next time.
                if m.pick.as_ref().is_some_and(|p| got.gone.contains(&p.id)) {
                    (m.pick, m.looked) = (None, 0);
                }
            }
            save(kept)?;
            match got.error {
                Some(why) if on_web => {
                    late = Some(why);
                    break;
                }
                Some(why) => return Err(why),
                None => {}
            }
        }
        let mut removed = 0;
        let mut once = HashSet::new();
        let gone: Vec<Item> = there
            .iter()
            .filter(|i| out.contains(&i.song.id) && once.insert(i.song.id.as_str()))
            .cloned()
            .collect();
        for part in gone.chunks(BATCH) {
            if !self.may_go_on(link, start, running) {
                return Ok(None);
            }
            target.remove(&playlist, part)?;
            removed += part.len();
            for i in part {
                kept.added.remove(&i.song.id);
                kept.wrong.remove(&i.song.id);
            }
            save(kept)?;
        }
        if let Some(why) = late {
            return Err(why);
        }
        Ok(Some((added, removed)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, End};
    use crate::songs::tests::song;

    /// A made-up music service.
    #[derive(Default)]
    struct Made {
        list: Vec<Song>,
        unplayable: Vec<Song>,
        shop: Vec<Song>,
        fail: Option<&'static str>,
        fail_write: bool,
        asked: usize,
        created: Vec<String>,
        writes: usize,
        stop: Option<std::sync::Arc<State>>,
        /// Breaks off after this many songs.
        breaks: Option<usize>,
        refuses: Option<&'static str>,
        /// Not this one, and it goes on with the others.
        dislikes: Option<&'static str>,
        /// Offered, but gone when it is added.
        empty: Option<&'static str>,
        /// Added songs with "c." are on their way: they are not in the list yet.
        far: Vec<String>,
        /// The web of the service says no.
        web: Option<&'static str>,
        /// Adding over the web gives no clear answer, though it works.
        unclear: bool,
        /// The user's own library.
        own: Vec<Song>,
    }
    impl Service for Made {
        fn playlists(&mut self) -> Result<Vec<Playlist>, Msg> {
            Ok(vec![])
        }
        fn songs(&mut self, _: &str) -> Result<Listing, Msg> {
            if let Some(key) = self.fail {
                return Err(Msg::new(key));
            }
            let items = self.list.iter();
            let items = items.map(|s| Item { handle: format!("h-{}", s.id), song: s.clone() });
            Ok(Listing { items: items.collect(), unplayable: self.unplayable.clone() })
        }
        fn like(&mut self, song: &Song) -> Result<Vec<Song>, Msg> {
            if let Some(key) = self.web {
                let own = self.near(song)?;
                return best(song, own.clone()).map(|_| own).ok_or_else(|| Msg::new(key));
            }
            self.asked += 1;
            if let Some(state) = &self.stop {
                state.pause();
            }
            Ok(self.shop.clone())
        }
        fn search(&mut self, _: &str) -> Result<Vec<Song>, Msg> {
            Ok(self.shop.clone())
        }
        fn create(&mut self, name: &str) -> Result<String, Msg> {
            self.created.push(name.into());
            Ok("PL-new".into())
        }
        fn add(&mut self, _: &str, songs: &[String]) -> Result<Added, Msg> {
            if self.fail_write {
                return Err(Msg::new("yt.not_changed"));
            }
            self.writes += 1;
            let mut got = Added::default();
            for id in songs {
                if self.dislikes == Some(id) {
                    got.refused.push(id.clone());
                    continue;
                }
                if id.starts_with("c.") {
                    if let Some(key) = self.web {
                        return Err(Msg::new(key));
                    }
                    if self.unclear {
                        self.far.push(id.clone());
                        got.unsure.push(id.clone());
                        got.error = Some(Msg::new("apple.web_offline"));
                        continue;
                    }
                    if self.far.contains(id) {
                        got.there.push(id.clone());
                    } else {
                        self.far.push(id.clone());
                        got.done.push(id.clone());
                    }
                    continue;
                }
                if self.breaks == Some(got.done.len()) || self.refuses == Some(id) {
                    got.error = Some(Msg::new("apple.failed"));
                    break;
                }
                match self
                    .shop
                    .iter()
                    .chain(&self.own)
                    .find(|s| s.id == *id && self.empty != Some(id))
                {
                    Some(s) => {
                        self.list.push(s.clone());
                        got.done.push(id.clone());
                    }
                    None => got.gone.push(id.clone()),
                }
            }
            Ok(got)
        }
        fn remove(&mut self, _: &str, items: &[Item]) -> Result<(), Msg> {
            self.writes += 1;
            for i in items {
                let at = self.list.iter().position(|s| format!("h-{}", s.id) == i.handle);
                self.list.remove(at.unwrap());
            }
            Ok(())
        }
        fn look_again_after(&self) -> Duration {
            Duration::from_secs(1000)
        }
        fn near(&mut self, song: &Song) -> Result<Vec<Song>, Msg> {
            Ok(self
                .own
                .iter()
                .filter(|s| best(song, vec![(*s).clone()]).is_some())
                .cloned()
                .collect())
        }
        fn reach(&self) -> u32 {
            1
        }
        fn comes_later(&self, id: &str) -> bool {
            id.starts_with("c.")
        }
    }

    struct World {
        _dir: tempfile::TempDir,
        state: std::sync::Arc<State>,
        store: Store,
        memory: Memory,
        from: Made,
        to: Made,
    }
    impl World {
        fn new(remove: bool, target: &str) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let at = |name: &str| dir.path().join(name);
            let store = Store { path: at("config.json"), older: at("none.json") };
            let end = |service: &str, id: &str| End {
                service: service.into(),
                id: id.into(),
                name: "Calm".into(),
            };
            let link = Link {
                id: "l1".into(),
                source: end("apple", "S"),
                target: end("youtube", target),
                remove,
                ..Link::default()
            };
            store.save(&Config { links: vec![link], ..Config::default() }).unwrap();
            let from = Made {
                list: vec![
                    song("a1", "One", "Band", 100),
                    song("a2", "Two", "Band", 100),
                    song("a3", "Three", "Band", 100),
                ],
                ..Made::default()
            };
            let to = Made {
                shop: vec![
                    song("y1", "One", "Band", 101),
                    song("y2", "Two (Karaoke)", "Band", 100),
                    song("y2b", "Two", "Somebody", 180),
                ],
                ..Made::default()
            };
            let state = std::sync::Arc::new(State::new(at("x.log")));
            World { state, store, memory: Memory::load(at("links.json")), from, to, _dir: dir }
        }
        fn run(&mut self, start: Start) {
            let r = Runner { state: &self.state, store: &self.store, memory: &self.memory };
            r.run("l1", start, &mut self.from, &mut self.to);
        }
        fn ids(&self) -> Vec<&str> {
            self.to.list.iter().map(|s| s.id.as_str()).collect()
        }
        fn change(&self, work: impl FnOnce(&mut Config)) {
            self.store.change(work).unwrap();
        }
    }

    #[test]
    fn a_new_rule_goes_by_itself_and_leaves_only_the_doubts() {
        let mut w = World::new(false, "");
        w.run(Start::Automatic);
        let n = w.memory.count("l1");
        assert_eq!((n.found, n.open, n.missing), (1, 1, 1));
        assert_eq!((w.ids(), &w.to.created[..]), (vec!["y1"], &["Calm".to_string()][..]));
        assert_eq!(w.store.load().links[0].target.id, "PL-new");
        // From now on without searching for the same songs again.
        let asked = w.to.asked;
        w.to.shop.push(song("y4", "Four", "Band", 100));
        w.from.list.push(song("a4", "Four", "Band", 100));
        w.run(Start::Automatic);
        assert_eq!((w.ids(), w.to.asked, w.to.created.len()), (vec!["y1", "y4"], asked + 1, 1));
        // The user asks: then OffSync looks again for what is missing.
        w.to.shop.push(song("y3", "Three", "Band", 100));
        w.run(Start::Automatic);
        assert_eq!(w.ids().len(), 2);
        w.run(Start::Now);
        assert_eq!(w.ids(), ["y1", "y4", "y3"]);
    }

    #[test]
    fn a_song_that_is_there_in_another_release_is_not_added_again() {
        let mut w = World::new(true, "T");
        w.to.list = vec![song("own", "One (Radio Edit)", "Band", 90)];
        w.run(Start::Automatic);
        assert_eq!((w.ids(), w.memory.count("l1").found), (vec!["own"], 1));
        // It was not OffSync's, so it stays when it leaves the source.
        w.from.list.retain(|s| s.id != "a1");
        w.run(Start::Automatic);
        assert_eq!(w.ids(), ["own"]);
    }

    #[test]
    fn another_recording_goes_too_and_can_be_changed_afterwards() {
        let mut w = World::new(false, "T");
        w.to.shop.push(song("y3", "Three (Live)", "Band", 150));
        w.run(Start::Automatic);
        assert_eq!(w.ids(), ["y1", "y3"]);
        let n = w.memory.count("l1");
        assert_eq!((n.found, n.other), (2, 1));
        // It is a choice of OffSync until the user makes one: then the first one goes out again.
        let better = song("y9", "Three", "Band", 100);
        w.memory.choose(&w.state, "l1", "a3", Some(better.clone())).unwrap();
        w.to.shop.push(better);
        w.run(Start::Automatic);
        assert_eq!((w.ids(), w.memory.count("l1").other), (vec!["y1", "y9"], 0));
    }

    #[test]
    fn a_song_that_was_found_but_not_added_yet_is_not_added_next_to_the_same_song() {
        let mut w = World::new(true, "T");
        w.to.fail_write = true;
        w.run(Start::Now);
        w.to.fail_write = false;
        w.to.list = vec![song("own", "One (Radio Edit)", "Band", 90)];
        w.run(Start::Automatic);
        assert_eq!(w.ids(), ["own"]);
        // But the choice of the user is added.
        w.memory.choose(&w.state, "l1", "a1", Some(w.to.shop[0].clone())).unwrap();
        w.run(Start::Automatic);
        assert_eq!(w.ids(), ["own", "y1"]);
    }

    #[test]
    fn after_an_update_offsync_looks_again_for_what_was_missing() {
        let mut w = World::new(false, "T");
        w.run(Start::Automatic);
        w.to.shop.push(song("y3", "Three", "Band", 100));
        let mut kept = w.memory.get("l1");
        kept.way = 0;
        w.memory.put("l1", &kept).unwrap();
        w.run(Start::Automatic);
        assert_eq!(w.ids(), ["y1", "y3"]);
    }

    #[test]
    fn a_rule_works_when_the_service_does_not_take_one_song() {
        let mut w = World::new(false, "T");
        w.to.shop.push(song("y3", "Three", "Band", 100));
        w.to.dislikes = Some("y1");
        for _ in 0..2 {
            w.run(Start::Automatic);
            assert_eq!((w.ids(), w.state.broken("l1", "")), (vec!["y3"], None));
            assert_eq!(w.memory.count("l1").missing, 1);
        }
        w.to.dislikes = None;
        w.run(Start::Automatic);
        assert_eq!((w.ids(), w.memory.count("l1").missing), (vec!["y3", "y1"], 0));
    }

    #[test]
    fn a_song_that_is_refused_does_not_hold_up_the_others() {
        let mut w = World::new(false, "T");
        w.to.shop.push(song("y3", "Three", "Band", 100));
        w.to.refuses = Some("y1");
        w.run(Start::Automatic);
        assert_eq!((w.ids().len(), w.memory.count("l1").missing), (0, 1));
        w.run(Start::Automatic);
        assert_eq!((w.ids(), w.state.broken("l1", "")), (vec!["y3"], Some("apple.failed")));
        let log = w.state.view("nl").log.join("\n");
        assert!(log.contains("kan nu niet worden bijgewerkt. De Muziek-app gaf een fout"), "{log}");
        w.to.refuses = None;
        w.run(Start::Automatic);
        assert_eq!((w.ids(), w.state.broken("l1", "")), (vec!["y3", "y1"], None));
        assert_eq!(w.memory.count("l1").missing, 0);
    }

    #[test]
    fn the_user_decides_about_a_doubt_and_can_correct_it() {
        let mut w = World::new(false, "T");
        w.run(Start::Now);
        let choose = |w: &World, pick: Option<Song>| {
            w.memory.choose(&w.state, "l1", "a2", pick).unwrap();
        };
        choose(&w, Some(w.to.shop[1].clone()));
        w.run(Start::Now);
        assert_eq!(w.ids(), ["y1", "y2"]);
        choose(&w, Some(w.to.shop[2].clone()));
        w.run(Start::Now);
        assert_eq!(w.ids(), ["y1", "y2b"]);
        choose(&w, None);
        w.run(Start::Now);
        assert_eq!((w.ids(), w.memory.count("l1").skipped), (vec!["y1"], 1));
    }

    #[test]
    fn a_song_that_left_goes_only_when_the_user_wants_and_offsync_put_it_there() {
        for remove in [false, true] {
            let mut w = World::new(remove, "T");
            w.to.shop.push(song("y3", "Three", "Band", 100));
            w.to.list = vec![w.to.shop[3].clone(), song("own", "Mine", "Me", 1)];
            w.run(Start::Now);
            assert_eq!(w.ids(), ["y3", "own", "y1"]);
            // Both leave the source; the target had "Three" of its own.
            w.from.list.retain(|s| s.id == "a2");
            w.run(Start::Automatic);
            let expected = if remove { vec!["y3", "own"] } else { vec!["y3", "own", "y1"] };
            assert_eq!(w.ids(), expected);
            // Switched on later: what stayed then still stays.
            w.change(|c| c.links[0].remove = true);
            w.run(Start::Automatic);
            assert_eq!(w.ids(), expected);
        }
    }

    #[test]
    fn a_source_that_cannot_be_read_changes_nothing_and_says_why() {
        let mut w = World::new(true, "T");
        w.run(Start::Now);
        let list = std::mem::take(&mut w.from.list);
        w.run(Start::Automatic);
        assert_eq!((w.ids(), w.state.broken("l1", "")), (vec!["y1"], Some("link.empty")));
        for key in ["yt.signed_out", "apple.incomplete", "apple.gone"] {
            w.from.fail = Some(key);
            w.run(Start::Automatic);
            assert_eq!((w.ids(), w.state.broken("l1", "")), (vec!["y1"], Some(key)));
        }
        // One song lost its number only.
        w.from.fail = None;
        w.from.list = list;
        let mut lost = w.from.list.remove(0);
        lost.id.clear();
        w.from.unplayable = vec![lost];
        w.run(Start::Automatic);
        assert_eq!((w.ids(), w.state.broken("l1", "")), (vec!["y1"], None));
    }

    #[test]
    fn what_the_user_took_out_of_the_target_stays_out() {
        let mut w = World::new(true, "T");
        w.run(Start::Now);
        let mine = std::mem::take(&mut w.to.list);
        w.run(Start::Automatic);
        assert!(w.ids().is_empty());
        // Put back by hand it is the user's own, also when it leaves the source.
        w.to.list = mine;
        w.run(Start::Automatic);
        w.from.list.retain(|s| s.id != "a1");
        w.run(Start::Automatic);
        assert_eq!(w.ids(), ["y1"]);
    }

    #[test]
    fn paused_means_that_nothing_happens_by_itself() {
        let mut w = World::new(false, "T");
        w.change(|c| c.paused = true);
        w.run(Start::Automatic);
        assert_eq!(w.to.writes, 0);
        // And a pause during the work stops it before it writes.
        w.change(|c| c.paused = false);
        w.from.list.push(song("a9", "Nine", "Band", 100));
        w.to.stop = Some(w.state.clone());
        w.run(Start::Automatic);
        assert_eq!(w.to.writes, 0);
        w.to.stop = None;
        w.run(Start::Now);
        assert_eq!(w.ids(), ["y1"]);
    }

    #[test]
    fn a_new_playlist_that_was_half_filled_is_not_filled_twice() {
        let mut w = World::new(false, "");
        w.to.shop.push(song("y3", "Three", "Band", 100));
        w.to.breaks = Some(1);
        w.run(Start::Now);
        assert_eq!((w.ids(), w.state.broken("l1", "")), (vec!["y1"], Some("apple.failed")));
        w.to.breaks = None;
        w.run(Start::Automatic);
        assert_eq!((w.ids(), w.to.created.len()), (vec!["y1", "y3"], 1));
    }

    #[test]
    fn a_song_that_is_gone_from_the_target_service_does_not_stop_the_others() {
        let mut w = World::new(false, "");
        w.to.shop.push(song("y3", "Three", "Band", 100));
        w.to.empty = Some("y1");
        w.run(Start::Now);
        assert_eq!((w.ids(), w.memory.count("l1").found), (vec!["y3"], 1));
    }

    #[test]
    fn many_songs_at_once_do_not_go_by_themselves() {
        let mut w = World::new(true, "T");
        for i in 0..6 {
            w.from.list.push(song(&format!("b{i}"), &format!("Song {i}"), "Band", 100));
            w.to.shop.push(song(&format!("z{i}"), &format!("Song {i}"), "Band", 100));
        }
        w.run(Start::Now);
        assert_eq!(w.ids().len(), 7);
        w.from.list.truncate(3);
        w.run(Start::Automatic);
        assert_eq!((w.ids().len(), w.state.broken("l1", "")), (7, Some("link.many")));
        w.run(Start::Now);
        assert_eq!(w.ids(), ["y1"]);
    }

    #[test]
    fn a_rule_that_is_switched_off_or_gone_stops_before_the_next_change() {
        let w = World::new(false, "T");
        let r = Runner { state: &w.state, store: &w.store, memory: &w.memory };
        let link = w.store.load().links[0].clone();
        let running = w.state.start(Task::Link).unwrap();
        assert!(r.may_go_on(&link, Start::Automatic, &running));
        w.change(|c| c.links[0].enabled = false);
        assert!(!r.may_go_on(&link, Start::Automatic, &running));
        assert!(r.may_go_on(&link, Start::Now, &running));
        w.change(|c| c.links.clear());
        assert!(!r.may_go_on(&link, Start::Now, &running));
    }

    #[test]
    fn a_failed_write_is_not_taken_for_ours() {
        let mut w = World::new(true, "T");
        w.to.fail_write = true;
        w.run(Start::Now);
        assert_eq!(w.state.broken("l1", ""), Some("yt.not_changed"));
        // It did arrive after all, or the user put it there.
        w.to.list = vec![w.to.shop[0].clone()];
        w.to.fail_write = false;
        w.from.list.retain(|s| s.id != "a1");
        w.run(Start::Now);
        assert_eq!(w.ids(), ["y1"]);
    }

    #[test]
    fn a_new_rule_does_not_inherit_what_an_old_one_added() {
        let mut w = World::new(true, "T");
        w.run(Start::Now);
        w.change(|c| c.links[0].id = "l2".into());
        w.run(Start::Now);
        assert!(w.memory.matches("l1").is_empty());
        assert_eq!(w.ids(), ["y1"]);
    }

    /// A target where song One comes from the shop: added over the web, seen later.
    fn with_shop(remove: bool) -> World {
        let mut w = World::new(remove, "T");
        w.from.list.truncate(1);
        w.to.shop = vec![song("c.1", "One", "Band", 100)];
        w
    }

    #[test]
    fn a_song_from_the_shop_is_added_once_and_goes_out_again_with_its_new_number() {
        let mut w = with_shop(true);
        w.run(Start::Automatic);
        assert_eq!(w.to.far, ["c.1"]);
        // Not in the Music app yet: no second time, and not taken for removed by the user.
        w.run(Start::Now);
        assert_eq!((w.to.writes, w.memory.count("l1").found), (1, 1));
        w.to.list.push(song("AA", "One", "Band", 101));
        w.run(Start::Automatic);
        assert_eq!(w.memory.matches("l1")[0].pick.as_ref().unwrap().id, "AA");
        assert_eq!(w.to.writes, 1);
        // It left the source, so OffSync takes out what it added.
        w.from.list = vec![song("a9", "Nine", "Band", 100)];
        w.run(Start::Automatic);
        assert!(w.to.list.is_empty());
    }

    #[test]
    fn a_song_of_the_shop_that_can_be_the_users_own_is_never_taken_out() {
        // In the playlist already, but not on this computer yet; and added by the user meanwhile.
        for (before, arrives) in [(true, 1), (false, 2)] {
            let mut w = with_shop(true);
            w.to.far.extend(before.then(|| "c.1".to_string()));
            w.run(Start::Automatic);
            assert_eq!(w.to.far.len(), 1);
            for n in 0..arrives {
                w.to.list.push(song(&format!("AA{n}"), "One", "Band", 100));
            }
            w.run(Start::Automatic);
            w.from.list = vec![song("a9", "Nine", "Band", 100)];
            w.run(Start::Automatic);
            assert_eq!(w.to.list.len(), arrives, "{before}");
        }
    }

    #[test]
    fn without_the_shop_the_rest_goes_on() {
        let mut w = World::new(false, "T");
        w.to.list = vec![song("y1", "One", "Band", 101)];
        w.to.web = Some("apple.web_changed");
        w.run(Start::Automatic);
        let n = w.memory.count("l1");
        assert_eq!((n.found, n.missing), (1, 2));
        assert_eq!(w.state.view("en").broken.len(), 1);
        // Not found is not the same as not looked for.
        w.to.web = None;
        w.run(Start::Automatic);
        assert!(w.memory.count("l1").open > 0);
    }

    #[test]
    fn the_library_goes_on_and_songs_go_out_while_the_web_fails() {
        let mut w = World::new(true, "T");
        w.to.own = vec![song("y2", "Two", "Band", 100), song("y3", "Three", "Band", 100)];
        w.to.shop = vec![song("c.1", "One", "Band", 100)];
        w.to.web = Some("apple.web_expired");
        w.run(Start::Automatic);
        assert_eq!(w.ids(), ["y2", "y3"]);
        // Found, but the web fails when it is added.
        w.to.web = None;
        w.to.fail_write = true;
        w.run(Start::Now);
        (w.to.fail_write, w.to.web) = (false, Some("apple.web_expired"));
        w.from.list.pop();
        w.run(Start::Automatic);
        assert_eq!((w.ids(), w.state.view("en").broken.len()), (vec!["y2"], 1));
        // The user puts it in the library after all.
        w.to.own.push(song("y1", "One", "Band", 100));
        w.run(Start::Automatic);
        assert_eq!(w.ids(), ["y2", "y1"]);
        assert!(w.to.far.is_empty() && w.state.view("en").broken.is_empty());
    }

    #[test]
    fn after_an_unclear_answer_a_song_does_not_go_twice() {
        let mut w = with_shop(true);
        w.to.unclear = true;
        w.run(Start::Automatic);
        w.to.unclear = false;
        // As if Apple's own list is behind: it would take the song again.
        w.to.far.clear();
        w.run(Start::Now);
        assert!(w.to.far.is_empty());
        w.to.list.push(song("AA", "One", "Band", 100));
        w.run(Start::Automatic);
        w.from.list = vec![song("a9", "Nine", "Band", 100)];
        w.run(Start::Automatic);
        // It can be the user's own, so it stays.
        assert_eq!(w.ids(), ["AA"]);
    }

    #[test]
    fn songs_on_their_way_do_not_block_a_rule() {
        let mut w = World::new(true, "T");
        let names = ["Alpha", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot"];
        let list = |id: &str| -> Vec<Song> {
            let each = names.iter().enumerate();
            each.map(|(i, t)| song(&format!("{id}{i}"), t, "Band", 100)).collect()
        };
        (w.from.list, w.to.shop) = (list("a"), list("c."));
        w.run(Start::Automatic);
        assert_eq!(w.to.far.len(), 6);
        w.from.list = vec![song("a9", "Nine", "Band", 100)];
        w.run(Start::Automatic);
        assert!(w.state.view("en").broken.is_empty());
    }

    #[test]
    fn a_take_of_the_user_that_looks_the_same_is_used_and_never_claimed() {
        let mut w = World::new(true, "T");
        w.from.list = vec![song("a1", "One", "Band", 201)];
        w.to.list = vec![song("AA", "One (Live)", "Band", 200)];
        w.to.shop = vec![song("c.1", "One (Live)", "Band", 201)];
        w.run(Start::Automatic);
        assert!(w.to.far.is_empty());
        w.from.list = vec![song("a9", "Nine", "Band", 100)];
        w.run(Start::Automatic);
        assert_eq!(w.ids(), ["AA"]);
    }

    #[test]
    fn a_song_that_comes_back_while_it_is_on_its_way_does_not_go_twice() {
        let mut w = with_shop(false);
        w.run(Start::Automatic);
        let one = std::mem::replace(&mut w.from.list, vec![song("a9", "Nine", "Band", 100)]);
        w.run(Start::Automatic);
        // Apple put it in the library already, and the playlist follows later.
        w.from.list = one;
        w.to.own = vec![song("AA", "One", "Band", 100)];
        w.run(Start::Now);
        assert_eq!((w.to.far.len(), w.to.list.len()), (1, 0));
    }

    #[test]
    fn the_right_song_in_place_of_another_recording_is_no_longer_marked() {
        let mut w = with_shop(false);
        w.to.shop = vec![song("c.1", "One (Live)", "Band", 100)];
        w.to.fail_write = true;
        w.run(Start::Automatic);
        w.to.fail_write = false;
        w.to.own = vec![song("y1", "One", "Band", 100)];
        w.run(Start::Automatic);
        let m = &w.memory.matches("l1")[0];
        assert_eq!(
            (m.pick.as_ref().unwrap().id.as_str(), m.other, m.offers.len()),
            ("y1", false, 0)
        );
    }
}
