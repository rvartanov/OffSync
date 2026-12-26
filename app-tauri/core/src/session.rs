//! The sign-ins at YouTube and Apple Music. They live in one place in the keychain of the system, so that
//! it asks once. Of YouTube only its own cookies are kept, and of Apple Music only the one that lets
//! OffSync change playlists. What is of the one never goes to the other.

use crate::files::{private_dir, write_private};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Cookie {
    pub domain: String,
    pub path: String,
    pub name: String,
    pub value: String,
    pub secure: bool,
}

// By hand, so that a value can never reach a log through `{:?}`.
impl std::fmt::Debug for Cookie {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Cookie({} for {})", self.name, self.domain)
    }
}

/// The keychain of the system; a test uses memory.
pub trait SecretStore: Send + Sync {
    fn get(&self) -> Result<Option<String>, String>;
    fn set(&self, secret: &str) -> Result<(), String>;
    fn delete(&self) -> Result<(), String>;
}

fn is_youtube(domain: &str) -> bool {
    let d = domain.trim_start_matches('.').to_lowercase();
    d == "youtube.com" || d.ends_with(".youtube.com")
}

const APPLE: (&str, &str) = ("music.apple.com", "media-user-token");

/// The sign-in at Apple Music among these cookies.
pub fn apple_sign_in(cookies: &[Cookie]) -> Option<Cookie> {
    let of_apple = |c: &&Cookie| {
        let domain = c.domain.trim_start_matches('.').to_lowercase();
        // The window itself is at Apple Music; some systems leave the domain out.
        (domain == APPLE.0 || domain == "apple.com") && c.name == APPLE.1
    };
    let fine = |v: &str| (20..4000).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_graphic());
    cookies.iter().filter(of_apple).find(|c| fine(&c.value)).cloned()
}

/// Look in a sign-in window until it holds the sign-in, is `gone`, or was open too long. A busy
/// window does not always give its cookies: that look does not count, and the next one goes on.
/// Gives how often there was no answer, when it ended without a sign-in.
pub fn wait_for_sign_in(
    looks: usize,
    pause: Duration,
    gone: impl Fn() -> bool,
    mut look: impl FnMut() -> Option<bool>,
) -> Result<(), usize> {
    let mut unread = 0;
    for _ in 0..looks {
        std::thread::sleep(pause);
        if gone() {
            break;
        }
        match look() {
            Some(true) => return Ok(()),
            Some(false) => {}
            None => unread += 1,
        }
    }
    Err(unread)
}

fn keep(cookies: Vec<Cookie>) -> Vec<Cookie> {
    cookies
        .into_iter()
        .filter(|c| is_youtube(&c.domain) && !c.name.is_empty())
        .filter(|c| {
            [&c.domain, &c.path, &c.name, &c.value].iter().all(|t| !t.contains(['\t', '\n', '\r']))
        })
        .collect()
}

fn signing_id(cookies: &[Cookie]) -> Option<&str> {
    ["SAPISID", "__Secure-3PAPISID"]
        .iter()
        .find_map(|n| cookies.iter().find(|c| c.name == *n))
        .map(|c| c.value.as_str())
}

/// Is there a YouTube sign-in among these cookies?
pub fn holds_sign_in(cookies: &[Cookie]) -> bool {
    signing_id(&keep(cookies.to_vec())).is_some()
}

pub fn parse_cookie_file(text: &str) -> Vec<Cookie> {
    text.lines()
        .map(|l| l.strip_prefix("#HttpOnly_").unwrap_or(l))
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 7).then(|| Cookie {
                domain: f[0].into(),
                path: f[2].into(),
                secure: f[3] == "TRUE",
                name: f[5].into(),
                value: f[6].into(),
            })
        })
        .collect()
}

fn cookie_file(cookies: &[Cookie]) -> String {
    let mut out = String::from("# Netscape HTTP Cookie File\n");
    for c in cookies {
        let domain = format!(".{}", c.domain.trim_start_matches('.'));
        let secure = if c.secure { "TRUE" } else { "FALSE" };
        out.push_str(&format!(
            "{domain}\tTRUE\t{}\t{secure}\t4102444800\t{}\t{}\n",
            c.path, c.name, c.value
        ));
    }
    out
}

/// The sign-ins in memory. `None`: not known yet. What the user does in this session always wins over
/// what is read later.
#[derive(Default)]
struct Held {
    youtube: Option<Vec<Cookie>>,
    apple: Option<Option<Cookie>>,
    /// The keychain was read. Until then nothing is written there: something can be in it.
    read: bool,
    /// How often the keychain gave an error, and when.
    missed: (u8, Option<Instant>),
}

impl Held {
    fn take_in(&mut self, text: Option<String>) {
        let all: Vec<Cookie> = serde_json::from_str(&text.unwrap_or_default()).unwrap_or_default();
        self.apple.get_or_insert_with(|| apple_sign_in(&all));
        self.youtube.get_or_insert_with(|| keep(all));
        self.read = true;
    }
}

pub struct Session {
    store: Box<dyn SecretStore>,
    /// The keychain is asked once, because it can show a question.
    held: Mutex<Held>,
    wait: Duration,
    tmp: PathBuf,
}

impl Session {
    /// `data` is the private folder of the app. What a crash left behind there is removed.
    pub fn new(store: Box<dyn SecretStore>, data: &Path) -> Self {
        let tmp = data.join("private-tmp");
        let _ = fs::remove_dir_all(&tmp);
        let wait = Duration::from_secs(60);
        Session { store, held: Mutex::default(), wait, tmp }
    }

    fn lock(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What is known, after a look in the keychain if that is still to be done.
    fn look(&self) -> MutexGuard<'_, Held> {
        let mut held = self.lock();
        // Right after signing in to the computer the keychain may not be ready yet. A few times
        // only: each look can ask the user something.
        let (times, last) = held.missed;
        if held.read || times > 3 || last.is_some_and(|at| at.elapsed() < self.wait) {
            return held;
        }
        match self.store.get() {
            Ok(text) => held.take_in(text),
            Err(_) => held.missed = (times + 1, Some(Instant::now())),
        }
        held
    }

    /// Write both sign-ins, as they are now.
    fn save(&self, held: &mut Held) -> Result<(), String> {
        if !held.read {
            held.take_in(self.store.get()?);
        }
        let mut all = held.youtube.clone().unwrap_or_default();
        all.extend(held.apple.clone().flatten());
        if all.is_empty() {
            return self.store.delete();
        }
        self.store.set(&serde_json::to_string(&all).map_err(|e| e.to_string())?)
    }

    pub fn cookies(&self) -> Vec<Cookie> {
        self.look().youtube.clone().unwrap_or_default()
    }

    pub fn signed_in(&self) -> bool {
        signing_id(&self.cookies()).is_some()
    }

    /// Keep a new sign-in. `Ok(false)`: these cookies hold no sign-in, and the present one stays.
    /// `Err`: the keychain refused; the sign-in then works until the app closes.
    pub fn replace(&self, cookies: Vec<Cookie>) -> Result<bool, String> {
        let cookies = keep(cookies);
        if signing_id(&cookies).is_none() {
            return Ok(false);
        }
        let mut held = self.lock();
        held.youtube = Some(cookies);
        self.save(&mut held).map(|()| true)
    }

    /// What goes to Apple Music with a change of a playlist.
    pub fn apple(&self) -> Option<String> {
        self.look().apple.clone().flatten().map(|c| c.value)
    }

    /// Keep the sign-in at Apple Music, or forget it. An error as with `replace`.
    pub fn set_apple(&self, cookie: Option<Cookie>) -> Result<(), String> {
        let mut held = self.lock();
        held.apple = Some(cookie);
        self.save(&mut held)
    }

    pub fn sign_out(&self) -> Result<(), String> {
        let _ = fs::remove_dir_all(&self.tmp);
        let mut held = self.lock();
        held.youtube = Some(vec![]);
        self.save(&mut held)
    }

    /// An earlier version kept the sign-in in a plain file. Move it, and remove that file only when
    /// the keychain has it.
    pub fn take_over_file(&self, path: &Path) -> bool {
        let Ok(text) = fs::read_to_string(path) else {
            return false;
        };
        let cookies = parse_cookie_file(&text);
        let new = !self.signed_in() && holds_sign_in(&cookies);
        if new && self.replace(cookies).is_err() {
            return false;
        }
        fs::remove_file(path).is_ok()
    }

    pub fn header(&self) -> String {
        self.cookies()
            .iter()
            .filter(|c| c.path == "/")
            .map(|c| format!("{}={}", c.name, c.value))
            .collect::<Vec<_>>()
            .join("; ")
    }

    pub fn authorization(&self, now: u64) -> Option<String> {
        let cookies = self.cookies();
        let sid = signing_id(&cookies)?;
        let hash = Sha1::digest(format!("{now} {sid} https://music.youtube.com").as_bytes());
        let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
        Some(format!("SAPISIDHASH {now}_{hex}"))
    }

    /// The downloader reads cookies from a file only. It exists as long as the returned value.
    pub fn lend(&self) -> io::Result<LentCookies<'_>> {
        let file = self.private_file("cookies")?;
        write_private(&file, cookie_file(&self.cookies()).as_bytes())?;
        Ok(LentCookies { session: self, file, before: self.cookies(), copies: Mutex::default() })
    }

    /// Nothing that holds a sign-in stays behind, and a program that still runs cannot write it.
    pub fn remove_files(&self) {
        let _ = fs::remove_dir_all(&self.tmp);
    }

    pub fn private_file(&self, name: &str) -> io::Result<PathBuf> {
        private_dir(&self.tmp)?;
        Ok(self.tmp.join(name))
    }
}

/// Whether the system keeps this folder from OffSync. A folder that is not there is not kept from it.
pub fn kept_from(folder: &Path) -> bool {
    matches!(fs::read_dir(folder), Err(e) if e.kind() == io::ErrorKind::PermissionDenied)
}

pub struct LentCookies<'a> {
    session: &'a Session,
    pub file: PathBuf,
    before: Vec<Cookie>,
    copies: Mutex<Vec<PathBuf>>,
}

impl LentCookies<'_> {
    /// Its own file for each download that runs beside another, because the downloader writes in it.
    /// These go when the loan ends.
    pub fn copy(&self, number: usize) -> io::Result<PathBuf> {
        let file = self.session.private_file(&format!("cookies-{number}"))?;
        write_private(&file, &fs::read(&self.file)?)?;
        self.copies.lock().unwrap_or_else(|e| e.into_inner()).push(file.clone());
        Ok(file)
    }
}

impl Drop for LentCookies<'_> {
    fn drop(&mut self) {
        // YouTube renews cookies now and then, and the downloader writes them back: the last one counts.
        let mut files = std::mem::take(self.copies.get_mut().unwrap_or_else(|e| e.into_inner()));
        files.push(self.file.clone());
        files.sort_by_key(|f| fs::metadata(f).and_then(|m| m.modified()).ok());
        // Only new values of what was lent: the downloader also adds settings of its own.
        let place = |c: &Cookie| {
            let domain = c.domain.trim_start_matches('.').to_string();
            (domain, c.path.clone(), c.name.clone())
        };
        let mut renewed = self.before.clone();
        for file in files {
            let written = parse_cookie_file(&fs::read_to_string(&file).unwrap_or_default());
            let _ = fs::remove_file(&file);
            for (c, old) in renewed.iter_mut().zip(&self.before).filter(|(c, _)| c.name != "PREF") {
                if let Some(w) = written.iter().find(|w| place(w) == place(old)) {
                    if w.value != old.value {
                        c.value = w.value.clone();
                    }
                }
            }
        }
        // Signed out or signed in again meanwhile: that wins.
        if self.session.cookies() == self.before && renewed != self.before {
            let _ = self.session.replace(renewed);
        }
    }
}

#[derive(Default)]
pub struct MemoryStore(pub Mutex<Option<String>>);

impl SecretStore for std::sync::Arc<MemoryStore> {
    fn get(&self) -> Result<Option<String>, String> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn set(&self, secret: &str) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(secret.into());
        Ok(())
    }
    fn delete(&self) -> Result<(), String> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Arc;

    fn cookie(domain: &str, name: &str, value: &str) -> Cookie {
        Cookie {
            domain: domain.into(),
            path: "/".into(),
            name: name.into(),
            value: value.into(),
            secure: true,
        }
    }

    fn session(dir: &Path) -> (Session, Arc<MemoryStore>) {
        let store = Arc::new(MemoryStore::default());
        (Session::new(Box::new(store.clone()), dir), store)
    }

    #[test]
    fn a_folder_that_may_not_be_read_is_told_from_one_that_is_not_there() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let shut = dir.path().join("shut");
        fs::create_dir(&shut).unwrap();
        assert!(!kept_from(&shut));
        assert!(!kept_from(&dir.path().join("none")));
        fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).unwrap();
        assert!(kept_from(&shut));
        fs::set_permissions(&shut, fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn a_keychain_that_is_not_ready_is_asked_again_a_few_times() {
        struct Late(Mutex<u8>, u8);
        impl SecretStore for Arc<Late> {
            fn get(&self) -> Result<Option<String>, String> {
                let mut asked = self.0.lock().unwrap();
                *asked += 1;
                let secret = serde_json::to_string(&[cookie("youtube.com", "SAPISID", "x")]);
                (*asked > self.1).then(|| secret.ok()).ok_or("locked".into())
            }
            fn set(&self, _: &str) -> Result<(), String> {
                Ok(())
            }
            fn delete(&self) -> Result<(), String> {
                Ok(())
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let late = |errors| {
            let store = Arc::new(Late(Mutex::new(0), errors));
            (Session::new(Box::new(store.clone()), dir.path()), store)
        };
        let (mut s, store) = late(1);
        assert!(!s.signed_in() && !s.signed_in());
        assert_eq!(*store.0.lock().unwrap(), 1);
        s.wait = Duration::ZERO;
        assert!(s.signed_in());
        let (mut s, store) = late(99);
        s.wait = Duration::ZERO;
        (0..9).for_each(|_| assert!(!s.signed_in()));
        assert_eq!(*store.0.lock().unwrap(), 4);
    }

    #[test]
    fn a_window_that_gives_no_cookies_for_a_while_is_looked_at_again() {
        let wait = |answers: &[Option<bool>], open: usize| {
            let (mut n, looks) = (0, std::cell::Cell::new(0));
            let gone = || {
                looks.set(looks.get() + 1);
                looks.get() > open
            };
            let result = wait_for_sign_in(answers.len(), Duration::ZERO, gone, || {
                n += 1;
                answers[n - 1]
            });
            (result, n)
        };
        assert_eq!(wait(&[Some(false), None, None, Some(true), None], 9), (Ok(()), 4));
        assert_eq!(wait(&[None, Some(false), None], 9), (Err(2), 3));
        assert_eq!(wait(&[None, Some(false), Some(true)], 2), (Err(1), 2));
    }

    #[test]
    fn only_youtube_cookies_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let (s, store) = session(dir.path());
        let ok = s.replace(vec![
            cookie(".youtube.com", "SAPISID", "made-up"),
            cookie(".google.com", "SID", "mail-too"),
            cookie("notyoutube.com", "A", "other-site"),
        ]);
        assert_eq!(ok, Ok(true));
        let kept = store.0.lock().unwrap().clone().unwrap();
        assert!(kept.contains("made-up"));
        assert!(!kept.contains("mail-too") && !kept.contains("other-site"));
        assert_eq!(s.header(), "SAPISID=made-up");
    }

    #[test]
    fn a_failed_import_leaves_the_present_sign_in() {
        let dir = tempfile::tempdir().unwrap();
        let (s, _) = session(dir.path());
        s.replace(vec![cookie("youtube.com", "SAPISID", "one")]).unwrap();
        assert_eq!(s.replace(vec![]), Ok(false));
        assert_eq!(s.replace(vec![cookie(".google.com", "SAPISID", "two")]), Ok(false));
        assert_eq!(s.header(), "SAPISID=one");
    }

    #[test]
    fn the_file_for_the_downloader_is_private_and_gone_afterwards() {
        let dir = tempfile::tempdir().unwrap();
        let (s, store) = session(dir.path());
        s.replace(vec![cookie("youtube.com", "SAPISID", "one")]).unwrap();
        let lent = s.lend().unwrap();
        let file = lent.file.clone();
        let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let mut renewed = fs::read_to_string(&file).unwrap().replace("one", "renewed");
        renewed.push_str(".youtube.com\tTRUE\t/\tTRUE\t0\tEXTRA\tadded\n");
        fs::write(&file, renewed).unwrap();
        drop(lent);
        assert!(!file.exists());
        let kept = store.0.lock().unwrap().clone().unwrap();
        assert!(kept.contains("renewed") && !kept.contains("added"));
    }

    #[test]
    fn a_sign_in_that_is_renewed_in_a_copy_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let (s, store) = session(dir.path());
        s.replace(vec![cookie("youtube.com", "SAPISID", "one")]).unwrap();
        let lent = s.lend().unwrap();
        let (copy, other) = (lent.copy(1).unwrap(), lent.copy(2).unwrap());
        assert_eq!(fs::metadata(&copy).unwrap().permissions().mode() & 0o777, 0o600);
        fs::write(&copy, fs::read_to_string(&copy).unwrap().replace("one", "renewed")).unwrap();
        // Written later, but with nothing new.
        fs::write(&other, fs::read_to_string(&other).unwrap()).unwrap();
        drop(lent);
        assert!(!copy.exists() && !other.exists());
        assert!(store.0.lock().unwrap().clone().unwrap().contains("renewed"));
    }

    #[test]
    fn signing_out_during_a_download_stays_signed_out() {
        let dir = tempfile::tempdir().unwrap();
        let (s, store) = session(dir.path());
        s.replace(vec![cookie("youtube.com", "SAPISID", "one")]).unwrap();
        let lent = s.lend().unwrap();
        s.sign_out().unwrap();
        assert!(!lent.file.exists());
        fs::create_dir_all(lent.file.parent().unwrap()).unwrap();
        fs::write(&lent.file, ".youtube.com\tTRUE\t/\tTRUE\t0\tSAPISID\tback\n").unwrap();
        drop(lent);
        assert!(!s.signed_in());
        assert_eq!(*store.0.lock().unwrap(), None);
    }

    #[test]
    fn the_plain_file_of_an_earlier_version_moves_to_the_keychain() {
        let dir = tempfile::tempdir().unwrap();
        let (s, store) = session(dir.path());
        let old = dir.path().join("cookies.txt");
        fs::write(&old, "# x\n#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t0\tSAPISID\tmoved\n").unwrap();
        assert!(s.take_over_file(&old));
        assert!(!old.exists());
        assert!(store.0.lock().unwrap().clone().unwrap().contains("moved"));
        assert!(s.signed_in());
    }

    struct Refuses;
    impl SecretStore for Refuses {
        fn get(&self) -> Result<Option<String>, String> {
            Err("no keychain".into())
        }
        fn set(&self, _: &str) -> Result<(), String> {
            Err("no keychain".into())
        }
        fn delete(&self) -> Result<(), String> {
            Err("no keychain".into())
        }
    }

    #[test]
    fn without_a_keychain_the_old_file_stays() {
        let dir = tempfile::tempdir().unwrap();
        let s = Session::new(Box::new(Refuses), dir.path());
        let old = dir.path().join("cookies.txt");
        fs::write(&old, ".youtube.com\tTRUE\t/\tTRUE\t0\tSAPISID\tx\n").unwrap();
        assert!(!s.take_over_file(&old));
        assert!(old.exists());
    }

    #[test]
    fn a_cookie_value_never_shows_in_debug_output() {
        assert!(!format!("{:?}", cookie("youtube.com", "SAPISID", "hidden")).contains("hidden"));
    }

    #[test]
    fn a_crash_leaves_no_cookie_file_after_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let (s, _) = session(dir.path());
        let left = s.private_file("cookies").unwrap();
        fs::write(&left, "x").unwrap();
        let _ = session(dir.path());
        assert!(!left.exists());
    }

    #[test]
    fn the_two_sign_ins_share_the_keychain_and_nothing_else() {
        let made = |domain: &str, name: &str, value: &str| Cookie {
            domain: domain.into(),
            path: "/".into(),
            name: name.into(),
            value: value.into(),
            secure: true,
        };
        let token = "made-up-value-for-a-test";
        let youtube = vec![made(".youtube.com", "SAPISID", "one")];
        let apple = apple_sign_in(&[
            made(".example.test", "media-user-token", token),
            made(".music.apple.com", "other", token),
            made(".music.apple.com", "media-user-token", token),
        ]);
        assert_eq!(apple.as_ref().unwrap().domain, ".music.apple.com");
        assert!(apple_sign_in(&[made("music.apple.com", "media-user-token", "a\r\nb")]).is_none());
        // The same from the file with the cookies of Chrome.
        let file = format!(
            "# Netscape HTTP Cookie File\n.apple.com\tTRUE\t/\tTRUE\t0\tother\tx\n\
             #HttpOnly_.music.apple.com\tTRUE\t/\tTRUE\t0\tmedia-user-token\t{token}\n"
        );
        assert_eq!(apple_sign_in(&parse_cookie_file(&file)).unwrap().value, token);

        let dir = tempfile::tempdir().unwrap();
        let store = std::sync::Arc::new(MemoryStore::default());
        let open = || Session::new(Box::new(store.clone()), dir.path());
        let session = open();
        session.set_apple(apple).unwrap();
        assert!(!session.signed_in());
        assert!(session.replace(youtube).unwrap());
        // Nothing of Apple goes to YouTube or to the downloader.
        assert_eq!(session.header(), "SAPISID=one");
        assert!(!fs::read_to_string(&session.lend().unwrap().file).unwrap().contains(token));
        let session = open();
        assert_eq!(session.apple().as_deref(), Some(token));
        session.sign_out().unwrap();
        let session = open();
        assert!(!session.signed_in() && session.apple().is_some());
        session.set_apple(None).unwrap();
        assert_eq!(store.get(), Ok(None));
    }

    #[test]
    fn a_keychain_that_cannot_be_read_loses_no_sign_in() {
        /// Refuses as long as the switch is on.
        struct Flaky(Arc<MemoryStore>, Arc<Mutex<bool>>);
        impl Flaky {
            fn open(&self) -> Result<(), String> {
                (!*self.1.lock().unwrap()).then_some(()).ok_or("locked".into())
            }
        }
        impl SecretStore for Flaky {
            fn get(&self) -> Result<Option<String>, String> {
                self.open().and_then(|()| self.0.get())
            }
            fn set(&self, text: &str) -> Result<(), String> {
                self.open().and_then(|()| self.0.set(text))
            }
            fn delete(&self) -> Result<(), String> {
                self.open().and_then(|()| self.0.delete())
            }
        }
        let token = |v: &str| cookie("music.apple.com", "media-user-token", &v.repeat(20));
        let dir = tempfile::tempdir().unwrap();
        // Both ways, with a sign-in and with a sign-out; before it is given up and after that.
        for looks in [1, 6] {
            for what in 0..3 {
                let store = Arc::new(MemoryStore::default());
                let old = [cookie("youtube.com", "SAPISID", "old"), token("a")];
                store.set(&serde_json::to_string(&old).unwrap()).unwrap();
                let locked = Arc::new(Mutex::new(true));
                let flaky = Flaky(store.clone(), locked.clone());
                let mut s = Session::new(Box::new(flaky), dir.path());
                s.wait = Duration::ZERO;
                (0..looks).for_each(|_| assert!(!s.signed_in()));
                let work = || match what {
                    0 => s.set_apple(Some(token("b"))),
                    1 => s.replace(vec![cookie("youtube.com", "SAPISID", "new")]).map(|_| ()),
                    _ => s.sign_out(),
                };
                // Refused, but it holds in this session, also when the keychain opens later.
                assert!(work().is_err());
                *locked.lock().unwrap() = false;
                match what {
                    0 => assert_eq!(s.apple(), Some("b".repeat(20))),
                    1 => assert_eq!(s.header(), "SAPISID=new"),
                    _ => assert!(!s.signed_in()),
                }
                work().unwrap();
                let s = Session::new(Box::new(store), dir.path());
                assert_eq!(s.apple(), Some(if what == 0 { "b" } else { "a" }.repeat(20)));
                assert_eq!(s.header(), ["SAPISID=old", "SAPISID=new", ""][what]);
            }
        }
    }
}
