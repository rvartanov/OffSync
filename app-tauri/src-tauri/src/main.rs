#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};

// ---------- Config (zelfde bestand als script/interface) ----------

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
struct Rule {
    name: String,
    id: String,
    rip_dir: String,
    source_dir: String,
    dest_dir: String,
    garmin_dir: String,
    enabled: bool,
    to_shokz: bool,
    to_garmin: bool,
    bitrate: u32, // 0 = apparaat-standaard
}
impl Default for Rule {
    fn default() -> Self {
        Rule { name: String::new(), id: String::new(), rip_dir: String::new(),
               source_dir: String::new(), dest_dir: String::new(), garmin_dir: String::new(),
               enabled: true, to_shokz: true, to_garmin: false, bitrate: 0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
struct DeviceCfg {
    kind: String, // mass | mtp
    name: String,
    uuid: String,
    serial: String,
    #[serde(default = "default_true")]
    enabled: bool,
}
fn default_true() -> bool { true }

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
struct Config {
    volume_name: String,
    volume_uuid: String,
    rip_base: String,
    auto_eject: bool,
    paused: bool,
    prune_rip: bool,
    auth_file: String,
    language: String,
    daily_rip: bool,
    last_rip: String,
    devices: Vec<DeviceCfg>,
    playlists: Vec<Rule>,
    bitrate_shokz: u32,
    bitrate_garmin: u32,
}
impl Default for Config {
    fn default() -> Self {
        Config { volume_name: String::new(), volume_uuid: String::new(),
                 rip_base: "~/Music/OffSync".into(), auto_eject: true,
                 paused: false, prune_rip: false, auth_file: String::new(),
                 language: "nl".into(), daily_rip: true, last_rip: String::new(),
                 devices: vec![], playlists: vec![], bitrate_shokz: 256, bitrate_garmin: 192 }
    }
}
impl Config {
    fn migrate(&mut self) {
        if self.devices.is_empty() && !self.volume_name.is_empty() {
            self.devices.push(DeviceCfg { kind: "mass".into(), name: self.volume_name.clone(),
                uuid: self.volume_uuid.clone(), serial: String::new(), enabled: true });
        }
        for r in &mut self.playlists {
            if r.garmin_dir.is_empty() { r.garmin_dir = r.name.clone(); }
        }
    }
    fn rip_base_path(&self) -> PathBuf { expand_tilde(&self.rip_base) }
}

fn expand_tilde(p: &str) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() { return home.join(rest); }
    }
    PathBuf::from(p)
}
fn config_path() -> PathBuf {
    dirs::home_dir().unwrap_or_default().join(".config/shokz-sync/config.json")
}
fn app_support() -> PathBuf {
    #[cfg(target_os = "macos")]
    let base = dirs::home_dir().unwrap_or_default()
        .join("Library/Application Support/OffSync");
    #[cfg(not(target_os = "macos"))]
    let base = dirs::data_dir().unwrap_or_default().join("offsync");
    let _ = std::fs::create_dir_all(&base);
    base
}
fn cookies_path() -> PathBuf { app_support().join("cookies.txt") }
fn log_path() -> PathBuf {
    #[cfg(target_os = "macos")]
    { dirs::home_dir().unwrap_or_default().join("Library/Logs/offsync.log") }
    #[cfg(not(target_os = "macos"))]
    { app_support().join("offsync.log") }
}
fn load_config() -> Config {
    let mut cfg: Config = std::fs::read_to_string(config_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    cfg.migrate();
    cfg
}
fn save_config(cfg: &Config) {
    if let Some(parent) = config_path().parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(s) = serde_json::to_string_pretty(cfg) {
        let _ = std::fs::write(config_path(), s);
    }
}
fn log_line(msg: &str) {
    let ts = chrono_like_now();
    let line = format!("{ts} [app] {msg}\n");
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = f.write_all(line.as_bytes());
    }
}
fn chrono_like_now() -> String {
    // Zonder chrono-crate: seconden sinds epoch volstaat als tijdstempel-prefix
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    format!("[{secs}]")
}

// ---------- Tools (sidecars) ----------

fn arch_dir() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        _ => "x64",
    }
}
fn bundled_bin(app: &AppHandle) -> Option<PathBuf> {
    app.path().resource_dir().ok().map(|d| d.join("bin"))
}
fn tool(app: &AppHandle, name: &str) -> Option<PathBuf> {
    // 1. bijgewerkte kopie in app-support, 2. gebundeld per architectuur, 3. gebundeld plat
    let local = app_support().join("bin").join(name);
    if is_executable(&local) { return Some(local); }
    if let Some(bin) = bundled_bin(app) {
        let per_arch = bin.join(arch_dir()).join(name);
        if is_executable(&per_arch) { return Some(per_arch); }
        let flat = bin.join(name);
        if is_executable(&flat) { return Some(flat); }
    }
    // Ontwikkeling: bin/ naast de repo
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../bin").join(arch_dir()).join(name);
    if is_executable(&dev) { return Some(dev); }
    None
}
fn is_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    { p.is_file() }
}

struct ProcOut { rc: i32, out: String, err: String }
fn run(exe: &Path, args: &[&str]) -> ProcOut {
    match Command::new(exe).args(args).env("LANG", "en_US.UTF-8")
        .stdout(Stdio::piped()).stderr(Stdio::piped()).output() {
        Ok(o) => ProcOut { rc: o.status.code().unwrap_or(-1),
                           out: String::from_utf8_lossy(&o.stdout).into_owned(),
                           err: String::from_utf8_lossy(&o.stderr).into_owned() },
        Err(e) => ProcOut { rc: -1, out: String::new(), err: e.to_string() },
    }
}

// ---------- Cookies / login ----------

#[derive(Clone)]
struct CookiePair { name: String, value: String, domain: String }
fn read_cookies() -> Vec<CookiePair> {
    let text = std::fs::read_to_string(cookies_path()).unwrap_or_default();
    text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).filter_map(|l| {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() >= 7 {
            Some(CookiePair { domain: f[0].into(), name: f[5].into(), value: f[6].into() })
        } else { None }
    }).collect()
}
fn write_private(path: &Path, content: &str) {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let tmp = path.with_extension("tmp");
        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).create(true)
            .truncate(true).mode(0o600).open(&tmp) {
            let _ = f.write_all(content.as_bytes());
            let _ = std::fs::rename(&tmp, path);
        }
    }
    #[cfg(not(unix))]
    { let _ = std::fs::write(path, content); }
}
fn is_logged_in() -> bool {
    // SAPISID moet op youtube.com staan; alleen google.com-cookies
    // betekent dat de YouTube-sessie nog niet is opgebouwd.
    read_cookies().iter().any(|c| {
        (c.name == "SAPISID" || c.name == "__Secure-3PAPISID")
            && c.domain.contains("youtube.com")
    })
}
fn write_cookies(cookies: &[(String, String, String, String, bool, i64)]) {
    // (domain, path, name, value, secure, expiry)
    let mut lines = vec!["# Netscape HTTP Cookie File".to_string(),
                         "# Gegenereerd door OffSync, niet delen.".to_string()];
    for (domain, path, name, value, secure, expiry) in cookies {
        let d = if domain.starts_with('.') { domain.clone() } else { format!(".{domain}") };
        lines.push(format!("{d}\tTRUE\t{path}\t{}\t{expiry}\t{name}\t{value}",
                           if *secure { "TRUE" } else { "FALSE" }));
    }
    write_private(&cookies_path(), &lines.join("\n"));
}

// ---------- YouTube InnerTube ----------

#[derive(Serialize, Clone)]
struct RemotePlaylist { id: String, title: String, count: Option<u32> }
#[derive(Clone)]
struct Track { video_id: String, title: String, artist: String }
impl Track {
    fn display(&self) -> String { format!("{} - {}", self.artist, self.title) }
    fn stem(&self) -> String { sanitize(&self.display()) }
}

struct Ytm { api_key: Option<String>, client_version: String }
impl Ytm {
    fn new() -> Self { Ytm { api_key: None, client_version: "1.20241201.01.00".into() } }
    fn cookie_header(&self) -> String {
        // Dubbele namen (google.com én youtube.com) breken de sessie:
        // de server pakt dan mogelijk de google-variant terwijl de
        // SAPISIDHASH met de youtube-variant is berekend. Youtube wint.
        let mut by_name: HashMap<String, (bool, String)> = HashMap::new();
        for c in read_cookies() {
            let yt = c.domain.contains("youtube.com");
            if !yt && !c.domain.contains("google.com") { continue; }
            let entry = by_name.entry(c.name.clone()).or_insert((yt, c.value.clone()));
            if yt && !entry.0 { *entry = (true, c.value.clone()); }
        }
        by_name.iter().map(|(n, (_, v))| format!("{n}={v}"))
            .collect::<Vec<_>>().join("; ")
    }
    fn auth_header(&self) -> Option<String> {
        let cs = read_cookies();
        let sid = cs.iter().find(|c| c.name == "SAPISID" && c.domain.contains("youtube.com"))
            .or_else(|| cs.iter().find(|c| c.name == "SAPISID"))
            .or_else(|| cs.iter().find(|c| c.name == "__Secure-3PAPISID"
                                          && c.domain.contains("youtube.com")))
            .or_else(|| cs.iter().find(|c| c.name == "__Secure-3PAPISID"))?;
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let mut h = Sha1::new();
        h.update(format!("{ts} {} https://music.youtube.com", sid.value).as_bytes());
        let hash: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
        Some(format!("SAPISIDHASH {ts}_{hash}"))
    }
    fn bootstrap(&mut self) -> Result<(), String> {
        if self.api_key.is_some() { return Ok(()); }
        let client = reqwest::blocking::Client::new();
        let html = client.get("https://music.youtube.com/")
            .header("Cookie", self.cookie_header())
            .header("User-Agent", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15")
            .send().map_err(|e| e.to_string())?
            .text().map_err(|e| e.to_string())?;
        let grab = |key: &str| -> Option<String> {
            let pat = format!("\"{key}\":\"");
            html.find(&pat).and_then(|i| {
                let rest = &html[i + pat.len()..];
                rest.find('"').map(|j| rest[..j].to_string())
            })
        };
        self.api_key = grab("INNERTUBE_API_KEY")
            .or_else(|| Some("AIzaSyC9XL3ZjWddXya6X74dJoCTL-WEYFDNX30".into()));
        if let Some(v) = grab("INNERTUBE_CLIENT_VERSION") { self.client_version = v; }
        Ok(())
    }
    fn browse(&mut self, mut body: serde_json::Value) -> Result<serde_json::Value, String> {
        if !is_logged_in() { return Err("Niet ingelogd op YouTube".into()); }
        self.bootstrap()?;
        body["context"] = serde_json::json!({"client": {
            "clientName": "WEB_REMIX", "clientVersion": self.client_version,
            "hl": "nl", "gl": "NL"}});
        let url = format!("https://music.youtube.com/youtubei/v1/browse?key={}&prettyPrint=false",
                          self.api_key.clone().unwrap());
        let client = reqwest::blocking::Client::new();
        let mut req = client.post(&url).json(&body)
            .header("Cookie", self.cookie_header())
            .header("X-Origin", "https://music.youtube.com")
            .header("Origin", "https://music.youtube.com")
            .header("X-Goog-AuthUser", "0");
        if let Some(a) = self.auth_header() { req = req.header("Authorization", a); }
        let resp = req.send().map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("YouTube antwoordde met HTTP {}", resp.status()));
        }
        resp.json().map_err(|e| e.to_string())
    }
    fn library_playlists(&mut self) -> Result<Vec<RemotePlaylist>, String> {
        let root = self.browse(serde_json::json!({"browseId": "FEmusic_liked_playlists"}))?;
        let mut found: HashMap<String, RemotePlaylist> = HashMap::new();
        walk(&root, &mut |node| {
            let item = node.get("musicTwoColumnItemRenderer")
                .or_else(|| node.get("musicTwoRowItemRenderer"))
                .or_else(|| node.get("musicResponsiveListItemRenderer"));
            let Some(item) = item else { return };
            let mut browse_id = String::new();
            walk(item, &mut |d| {
                if let Some(bid) = d.get("browseEndpoint")
                    .and_then(|e| e.get("browseId")).and_then(|v| v.as_str()) {
                    if let Some(rest) = bid.strip_prefix("VL") { browse_id = rest.to_string(); }
                }
            });
            if browse_id.is_empty() { return; }
            let mut title = runs_text(item.get("title"));
            if title.is_empty() {
                if let Some(cols) = item.get("flexColumns").and_then(|c| c.as_array()) {
                    if let Some(first) = cols.first() {
                        title = runs_text(first
                            .get("musicResponsiveListItemFlexColumnRenderer")
                            .and_then(|r| r.get("text")));
                    }
                }
            }
            if !title.is_empty() {
                // Aantal nummers staat meestal in de ondertitel ("123 nummers")
                let mut count: Option<u32> = None;
                let mut texts = vec![runs_text(item.get("subtitle"))];
                if let Some(cols) = item.get("flexColumns").and_then(|c| c.as_array()) {
                    for col in cols.iter().skip(1) {
                        texts.push(runs_text(col
                            .get("musicResponsiveListItemFlexColumnRenderer")
                            .and_then(|r| r.get("text"))));
                    }
                }
                for text in texts {
                    // Aantal kan vooraan staan ("123 nummers") of na de
                    // eigenaar ("Naam • 44 tracks"); pak het getal dat
                    // direct voor nummers/tracks/songs staat.
                    let lower = text.to_lowercase();
                    for marker in [" nummers", " tracks", " songs", " nummer"] {
                        if let Some(pos) = lower.find(marker) {
                            let digits: String = lower[..pos].chars().rev()
                                .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
                                .collect::<String>().chars().rev().collect();
                            if let Ok(n) = digits.replace(['.', ','], "").parse::<u32>() {
                                if n > 0 { count = Some(n); }
                            }
                        }
                    }
                    if count.is_some() { break; }
                }
                found.insert(browse_id.clone(),
                             RemotePlaylist { id: browse_id, title, count });
            }
        });
        let mut v: Vec<_> = found.into_values().collect();
        v.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        Ok(v)
    }
    fn playlist_tracks(&mut self, playlist_id: &str) -> Result<Vec<Track>, String> {
        let mut tracks = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut body = serde_json::json!({"browseId": format!("VL{playlist_id}")});
        for _ in 0..40 {
            let root = self.browse(body)?;
            let mut continuation: Option<String> = None;
            walk(&root, &mut |node| {
                if let Some(tok) = node.get("continuationEndpoint")
                    .and_then(|e| e.get("continuationCommand"))
                    .and_then(|c| c.get("token")).and_then(|t| t.as_str()) {
                    continuation = Some(tok.to_string());
                }
                let Some(item) = node.get("musicResponsiveListItemRenderer") else { return };
                let Some(vid) = item.get("playlistItemData")
                    .and_then(|d| d.get("videoId")).and_then(|v| v.as_str()) else { return };
                if !seen.insert(vid.to_string()) { return; }
                let mut texts: Vec<String> = Vec::new();
                if let Some(cols) = item.get("flexColumns").and_then(|c| c.as_array()) {
                    for col in cols {
                        texts.push(runs_text(col
                            .get("musicResponsiveListItemFlexColumnRenderer")
                            .and_then(|r| r.get("text"))));
                    }
                }
                let title = texts.first().cloned().unwrap_or_default();
                let artist = texts.get(1).map(|s| {
                    s.split(" • ").next().unwrap_or(s).to_string()
                }).unwrap_or_default();
                if !title.is_empty() {
                    tracks.push(Track { video_id: vid.to_string(), title, artist });
                }
            });
            match continuation {
                Some(tok) => body = serde_json::json!({"continuation": tok}),
                None => break,
            }
        }
        Ok(tracks)
    }
}
fn walk(node: &serde_json::Value, visit: &mut dyn FnMut(&serde_json::Value)) {
    match node {
        serde_json::Value::Object(map) => {
            visit(node);
            for v in map.values() { walk(v, visit); }
        }
        serde_json::Value::Array(arr) => for v in arr { walk(v, visit); },
        _ => {}
    }
}
fn runs_text(node: Option<&serde_json::Value>) -> String {
    let Some(node) = node else { return String::new() };
    node.get("runs").and_then(|r| r.as_array()).map(|runs| {
        runs.iter().filter_map(|r| r.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>().join("")
    }).unwrap_or_default()
}

// ---------- Normalisatie / bestanden ----------

fn normalize(s: &str) -> String {
    let mut t = s.to_lowercase();
    for junk in ["(official video)", "(official audio)", "[official video]",
                 "(official music video)", "(lyrics)", "(audio)", "(visualizer)"] {
        t = t.replace(junk, "");
    }
    t = t.replace("feat.", "ft");
    // Accenten vouwen (basis-Latijn)
    let folded: String = t.chars().map(|c| match c {
        'à'|'á'|'â'|'ä'|'ã'|'å' => 'a', 'è'|'é'|'ê'|'ë' => 'e',
        'ì'|'í'|'î'|'ï' => 'i', 'ò'|'ó'|'ô'|'ö'|'õ' => 'o',
        'ù'|'ú'|'û'|'ü' => 'u', 'ý'|'ÿ' => 'y', 'ñ' => 'n', 'ç' => 'c',
        _ => c,
    }).collect();
    folded.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}
fn sanitize(s: &str) -> String {
    let mut t: String = s.chars().map(|c| match c {
        '/' | ':' | '\\' | '\0' | '*' | '?' | '"' | '<' | '>' | '|' => '-', _ => c,
    }).collect();
    t = t.trim_end_matches(['.', ' ']).to_string();
    t = t.trim().to_string();
    if t.chars().count() > 180 { t = t.chars().take(180).collect(); }
    if t.is_empty() { "onbekend".into() } else { t }
}
const AUDIO_EXTS: [&str; 7] = ["m4a", "mp3", "aac", "ogg", "opus", "flac", "wav"];
fn audio_files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| {
        p.extension().and_then(|e| e.to_str())
            .map(|e| AUDIO_EXTS.contains(&e.to_lowercase().as_str())).unwrap_or(false)
            && !p.file_name().and_then(|n| n.to_str())
                .map(|n| n.starts_with("._")).unwrap_or(false)
    }).collect()).unwrap_or_default()
}
fn rule_dir(cfg: &Config, rule: &Rule) -> PathBuf {
    if rule.source_dir.is_empty() { cfg.rip_base_path().join(&rule.rip_dir) }
    else { expand_tilde(&rule.source_dir) }
}
fn load_index(dir: &Path) -> HashMap<String, String> {
    std::fs::read_to_string(dir.join(".shokz-sync-index.json")).ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.get("files").cloned())
        .and_then(|f| serde_json::from_value(f).ok())
        .unwrap_or_default()
}
fn save_index(dir: &Path, index: &HashMap<String, String>) {
    let v = serde_json::json!({"files": index});
    let _ = std::fs::write(dir.join(".shokz-sync-index.json"), v.to_string());
}
fn match_existing(tracks: &[Track], dir: &Path,
                  index: &HashMap<String, String>) -> HashMap<String, PathBuf> {
    let mut by_norm: HashMap<String, PathBuf> = HashMap::new();
    for f in audio_files(dir) {
        if let Some(stem) = f.file_stem().and_then(|s| s.to_str()) {
            by_norm.insert(normalize(stem), f);
        }
    }
    let mut out = HashMap::new();
    for t in tracks {
        if let Some(name) = index.get(&t.video_id) {
            let u = dir.join(name);
            if u.exists() { out.insert(t.video_id.clone(), u); continue; }
        }
        if let Some(u) = by_norm.get(&normalize(&t.display())) {
            out.insert(t.video_id.clone(), u.clone()); continue;
        }
        let title_norm = normalize(&t.title);
        let cands: Vec<_> = by_norm.iter()
            .filter(|(k, _)| k.ends_with(&format!(" {title_norm}")) || **k == title_norm)
            .collect();
        if cands.len() == 1 {
            out.insert(t.video_id.clone(), cands[0].1.clone());
        }
    }
    out
}

// ---------- App-state ----------

#[derive(Default)]
struct Shared {
    busy: String,
    rip_running: bool,
    sync_running: bool,
    cancel_rip: bool,
    rip_progress: String,
    sync_progress: String,
    progress: String,
    log: Vec<String>,
}
struct AppState {
    shared: Mutex<Shared>,
}
impl AppState {
    fn note(&self, msg: &str) {
        log_line(msg);
        let mut s = self.shared.lock().unwrap();
        s.progress = msg.to_string();
        s.log.push(msg.to_string());
        if s.log.len() > 200 { s.log.drain(0..50); }
    }
    fn set_busy(&self, msg: &str) { self.shared.lock().unwrap().busy = msg.into(); }
    fn try_start_rip(&self) -> bool {
        let mut s = self.shared.lock().unwrap();
        if s.rip_running { return false; }
        s.rip_running = true; s.cancel_rip = false; s.busy = "Rippen…".into(); true
    }
    fn try_start_sync(&self) -> bool {
        let mut s = self.shared.lock().unwrap();
        if s.sync_running { return false; }
        s.sync_running = true; true
    }
    fn finish_rip(&self) {
        let mut s = self.shared.lock().unwrap();
        s.rip_running = false;
        if !s.sync_running { s.busy = String::new(); }
    }
    fn finish_sync(&self) {
        let mut s = self.shared.lock().unwrap();
        s.sync_running = false;
        if !s.rip_running { s.busy = String::new(); }
    }
    fn cancel_requested(&self) -> bool { self.shared.lock().unwrap().cancel_rip }
    fn note_rip(&self, msg: &str) {
        self.shared.lock().unwrap().rip_progress = msg.into();
        self.note(msg);
    }
    fn note_sync(&self, msg: &str) {
        self.shared.lock().unwrap().sync_progress = msg.into();
        self.note(msg);
    }
}

// ---------- Rip ----------

fn download_track(app: &AppHandle, track: &Track, dir: &Path) -> Option<PathBuf> {
    let ytdlp = tool(app, "yt-dlp")?;
    let stem = track.stem();
    let tmp_stem = format!(".download-{}", track.video_id);
    let mut args: Vec<String> = vec![
        "--no-playlist".into(), "--no-warnings".into(),
        "-f".into(), "bestaudio[ext=m4a]/bestaudio".into(),
        "--extract-audio".into(), "--audio-format".into(), "m4a".into(),
        "--audio-quality".into(), "256K".into(), "--embed-metadata".into(),
        "-o".into(), dir.join(format!("{tmp_stem}.%(ext)s")).to_string_lossy().into_owned(),
    ];
    if let Some(deno) = tool(app, "deno") {
        args.push("--js-runtimes".into());
        args.push(format!("deno:{}", deno.display()));
    }
    if let Some(ffmpeg) = tool(app, "ffmpeg") {
        args.push("--ffmpeg-location".into());
        args.push(ffmpeg.parent().unwrap().to_string_lossy().into_owned());
    }
    if cookies_path().exists() {
        args.push("--cookies".into());
        args.push(cookies_path().to_string_lossy().into_owned());
    }
    args.push(format!("https://music.youtube.com/watch?v={}", track.video_id));
    let arg_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let r = run(&ytdlp, &arg_refs);
    let dest = dir.join(format!("{stem}.m4a"));
    if r.rc == 0 {
        for f in audio_files(dir) {
            if f.file_stem().and_then(|s| s.to_str()) == Some(tmp_stem.as_str()) {
                let final_path = dir.join(format!("{stem}.{}", f.extension()
                    .and_then(|e| e.to_str()).unwrap_or("m4a")));
                if std::fs::rename(&f, &final_path).is_ok() { return Some(final_path); }
            }
        }
        if dest.exists() { return Some(dest); }
    }
    // Mislukt: tijdelijke resten opruimen, hervatbaar bij volgende rip
    for f in audio_files(dir) {
        if f.file_stem().and_then(|s| s.to_str()) == Some(tmp_stem.as_str()) {
            let _ = std::fs::remove_file(&f);
        }
    }
    log_line(&format!("Download mislukt {}: {}", track.display(),
                      r.err.chars().rev().take(200).collect::<String>()
                          .chars().rev().collect::<String>()));
    None
}

fn rip_all(app: &AppHandle, state: &AppState) {
    if !is_logged_in() {
        state.note("Eerst inloggen op YouTube");
        return;
    }
    if !state.try_start_rip() { state.note("Er loopt al een rip"); return; }
    let mut cfg = load_config();
    let mut ytm = Ytm::new();
    for rule in cfg.playlists.clone().iter().filter(|r| r.enabled) {
        let tracks = match ytm.playlist_tracks(&rule.id) {
            Ok(t) => t,
            Err(e) => { state.note(&format!("{}: {e}", rule.name)); continue; }
        };
        let dir = rule_dir(&cfg, rule);
        let _ = std::fs::create_dir_all(&dir);
        let mut index = load_index(&dir);
        let existing = match_existing(&tracks, &dir, &index);
        for (vid, url) in &existing {
            if let Some(n) = url.file_name().and_then(|n| n.to_str()) {
                index.insert(vid.clone(), n.to_string());
            }
        }
        let missing: Vec<_> = tracks.iter()
            .filter(|t| !existing.contains_key(&t.video_id)).collect();
        state.note(&format!("{}: {} nummers, {} aanwezig, {} te downloaden",
                            rule.name, tracks.len(), existing.len(), missing.len()));
        let (mut downloaded, mut failed) = (0, 0);
        for (i, track) in missing.iter().enumerate() {
            if state.cancel_requested() {
                state.note_rip("Rip geannuleerd; hervatbaar bij volgende verversing");
                break;
            }
            state.note_rip(&format!("{} {}/{}: {}", rule.name, i + 1, missing.len(),
                                track.display()));
            match download_track(app, track, &dir) {
                Some(url) => {
                    if let Some(n) = url.file_name().and_then(|n| n.to_str()) {
                        index.insert(track.video_id.clone(), n.to_string());
                    }
                    downloaded += 1;
                    save_index(&dir, &index);
                }
                None => failed += 1,
            }
            std::thread::sleep(std::time::Duration::from_millis(1200));
        }
        let current: HashSet<&str> = tracks.iter().map(|t| t.video_id.as_str()).collect();
        let mut removed = 0;
        let stale: Vec<String> = index.keys()
            .filter(|vid| !current.contains(vid.as_str())).cloned().collect();
        let in_use: HashSet<String> = index.iter()
            .filter(|(vid, _)| current.contains(vid.as_str()))
            .map(|(_, name)| name.clone()).collect();
        for vid in stale {
            if cfg.prune_rip && !index.get(&vid).map(|n| in_use.contains(n)).unwrap_or(false) {
                if let Some(name) = index.get(&vid) {
                    if std::fs::remove_file(dir.join(name)).is_ok() {
                        removed += 1;
                        state.note(&format!("Verwijderd uit syncfolder: {name}"));
                    }
                }
            }
            index.remove(&vid);
        }
        save_index(&dir, &index);
        state.note(&format!("{}: {downloaded} nieuw, {} aanwezig, {removed} verwijderd, {failed} mislukt",
                            rule.name, existing.len()));
    }
    cfg.last_rip = format!("{}", std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
    // Config opnieuw laden: UI-wijzigingen tijdens de rip niet overschrijven
    let mut fresh = load_config();
    fresh.last_rip = cfg.last_rip.clone();
    save_config(&fresh);
    state.finish_rip();
}

// ---------- Apparaten ----------

#[derive(Serialize, Clone)]
struct Volume { name: String, uuid: String, path: String, free_gb: f64 }
#[derive(Serialize, Clone)]
struct MtpDevice { manufacturer: String, model: String, serial: String, label: String }

fn detect_volumes() -> Vec<Volume> {
    let mut out = Vec::new();
    #[cfg(target_os = "macos")]
    {
        if let Ok(rd) = std::fs::read_dir("/Volumes") {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name == "Macintosh HD" || name == "Recovery" { continue; }
                let path = e.path().to_string_lossy().into_owned();
                let r = run(Path::new("/usr/sbin/diskutil"), &["info", &path]);
                let mut uuid = String::new();
                let mut free = 0.0;
                for line in r.out.lines() {
                    if line.contains("Volume UUID:") {
                        uuid = line.split(':').last().unwrap_or("").trim().to_string();
                    }
                    if line.contains("Volume Free Space:") {
                        if let Some(pos) = line.find(" Bytes") {
                            let before = &line[..pos];
                            if let Some(open) = before.rfind('(') {
                                if let Ok(bytes) = before[open + 1..].trim().parse::<f64>() {
                                    free = bytes / 1e9;
                                }
                            }
                        }
                    }
                }
                out.push(Volume { name, uuid, path, free_gb: free });
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        // /media/<user>/* en /run/media/<user>/*
        for base in ["/media", "/run/media"] {
            if let Ok(users) = std::fs::read_dir(base) {
                for u in users.flatten() {
                    if let Ok(rd) = std::fs::read_dir(u.path()) {
                        for e in rd.flatten() {
                            let name = e.file_name().to_string_lossy().into_owned();
                            let path = e.path().to_string_lossy().into_owned();
                            let r = run(Path::new("findmnt"),
                                        &["-no", "UUID", &path]);
                            out.push(Volume { name, uuid: r.out.trim().to_string(),
                                              path, free_gb: 0.0 });
                        }
                    }
                }
            }
        }
    }
    out
}

fn detect_mtp(app: &AppHandle) -> Vec<MtpDevice> {
    let Some(tool) = tool(app, "mtp-detect") else { return vec![] };
    let r = run(&tool, &[]);
    let mut devices = Vec::new();
    let mut cur: Option<MtpDevice> = None;
    for raw in r.out.lines().chain(r.err.lines()) {
        let line = raw.trim();
        if line.starts_with("Device ") && line.contains("(VID=") {
            if let Some(d) = cur.take() { devices.push(d); }
            cur = Some(MtpDevice { manufacturer: String::new(), model: String::new(),
                                   serial: String::new(), label: String::new() });
        } else if let Some(d) = cur.as_mut() {
            if let Some(v) = line.strip_prefix("Manufacturer:") {
                d.manufacturer = v.trim().into();
            } else if let Some(v) = line.strip_prefix("Model:") {
                d.model = v.trim().into();
            } else if let Some(v) = line.strip_prefix("Serial number:") {
                d.serial = v.trim().into();
            }
        }
    }
    if let Some(mut d) = cur {
        if !d.model.is_empty() || !d.serial.is_empty() {
            d.label = [d.manufacturer.clone(), d.model.clone()]
                .into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
            devices.push(d);
        }
    }
    for d in &mut devices {
        if d.label.is_empty() {
            d.label = [d.manufacturer.clone(), d.model.clone()]
                .into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
        }
    }
    devices
}

// ---------- Bitrate / ruimte ----------

fn effective_bitrate(cfg: &Config, rule: &Rule, garmin: bool) -> u32 {
    if rule.bitrate > 0 { return rule.bitrate; }
    if garmin { cfg.bitrate_garmin } else { cfg.bitrate_shokz }
}
/// Geschatte grootte bij doelbitrate; rip is 256 kbps AAC als referentie.
fn estimated_size(file: &Path, bitrate: u32) -> u64 {
    let size = std::fs::metadata(file).map(|m| m.len()).unwrap_or(0);
    if bitrate >= 256 { size } else { size * bitrate as u64 / 256 }
}
fn estimated_total(files: &[PathBuf], bitrate: u32) -> u64 {
    files.iter().map(|f| estimated_size(f, bitrate)).sum()
}
/// Transcodeer naar lagere bitrate in cache; origineel in syncfolder blijft.
fn transcoded(app: &AppHandle, file: &Path, bitrate: u32) -> PathBuf {
    if bitrate >= 256 { return file.to_path_buf(); }
    let cache = app_support().join("transcode").join(bitrate.to_string());
    let _ = std::fs::create_dir_all(&cache);
    let name = file.file_name().unwrap().to_string_lossy().into_owned();
    let dest = cache.join(&name);
    let src_size = std::fs::metadata(file).map(|m| m.len()).unwrap_or(0);
    let dst_size = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
    if dst_size > 0 && dst_size <= estimated_size(file, bitrate) * 11 / 10 {
        return dest;
    }
    let Some(ffmpeg) = tool(app, "ffmpeg") else { return file.to_path_buf() };
    let tmp = cache.join(format!(".{name}.tmp.m4a"));
    let r = run(&ffmpeg, &["-y", "-i", &file.to_string_lossy(),
                           "-vn", "-c:a", "aac", "-b:a", &format!("{bitrate}k"),
                           &tmp.to_string_lossy()]);
    if r.rc == 0 && tmp.exists() {
        let _ = std::fs::rename(&tmp, &dest);
        let _ = src_size;
        dest
    } else {
        file.to_path_buf()
    }
}
fn prepare_files(app: &AppHandle, files: &[PathBuf], bitrate: u32) -> Vec<PathBuf> {
    files.iter().map(|f| transcoded(app, f, bitrate)).collect()
}

// ---------- Sync ----------

fn wanted_files(cfg: &Config, rule: &Rule, tracks: &[Track]) -> Vec<PathBuf> {
    let dir = rule_dir(cfg, rule);
    if tracks.is_empty() { return audio_files(&dir); }
    let index = load_index(&dir);
    let matched = match_existing(tracks, &dir, &index);
    tracks.iter().filter_map(|t| matched.get(&t.video_id).cloned()).collect()
}

fn sync_mass(state: &AppState, rule: &Rule, files: &[PathBuf],
             volume_path: &str, free_gb: f64, bitrate: u32, dry_run: bool) {
    if files.is_empty() {
        state.note(&format!("{}: geen bestanden in bronmap, sync afgebroken (niets verwijderd)", rule.name));
        return;
    }
    if rule.dest_dir.is_empty() || rule.dest_dir.starts_with('/')
        || rule.dest_dir.split('/').any(|p| p == "..") {
        state.note(&format!("{}: ongeldige doelmap '{}', sync afgebroken", rule.name, rule.dest_dir));
        return;
    }
    let dest = Path::new(volume_path).join(&rule.dest_dir);
    // Ruimtecheck vóór sync: nooit half syncen
    let needed = estimated_total(files, bitrate);
    let current: u64 = audio_files(&dest).iter()
        .map(|f| std::fs::metadata(f).map(|m| m.len()).unwrap_or(0)).sum();
    let free_bytes = (free_gb * 1e9) as u64 + current;
    state.note(&format!("{}: geschat {:.2} GB bij {} kbps, vrij {:.2} GB",
                        rule.name, needed as f64 / 1e9, bitrate,
                        free_bytes as f64 / 1e9));
    if needed > free_bytes {
        state.note(&format!(
            "{} past niet op het apparaat ({:.2} GB nodig, {:.2} GB vrij).              Opties: lagere bitrate kiezen, een playlist uitvinken, of              oudste nummers overslaan. Niets gesynct.",
            rule.name, needed as f64 / 1e9, free_bytes as f64 / 1e9));
        return;
    }
    if !dry_run { let _ = std::fs::create_dir_all(&dest); }
    let wanted: HashSet<String> = files.iter()
        .filter_map(|f| f.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
    let (mut added, mut removed, mut skipped) = (0, 0, 0);
    for f in files {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        let target = dest.join(&name);
        let src = std::fs::metadata(f).map(|m| m.len()).unwrap_or(0);
        let dst = std::fs::metadata(&target).map(|m| m.len()).unwrap_or(u64::MAX);
        if src == dst { skipped += 1; continue; }
        if dry_run { added += 1; continue; }
        // Alleen bytes kopiëren: geen xattrs, dus geen ._-sidecars op FAT32
        let tmp = dest.join(format!(".{name}.tmp"));
        match std::fs::read(f).and_then(|data| std::fs::write(&tmp, data))
            .and_then(|_| std::fs::rename(&tmp, &target)) {
            Ok(_) => added += 1,
            Err(e) => state.note(&format!("Kopiëren mislukt: {name} ({e})")),
        }
    }
    for f in audio_files(&dest) {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        if !wanted.contains(&name) {
            if dry_run { removed += 1; }
            else if std::fs::remove_file(&f).is_ok() { removed += 1; }
        }
    }
    if !dry_run {
        if let Ok(rd) = std::fs::read_dir(&dest) {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().starts_with("._") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }
    state.note(&format!("{}: +{added} -{removed} ={skipped}{}",
                        rule.dest_dir, if dry_run { " (voorbeeld)" } else { "" }));
}

struct MtpFile { id: i64, name: String, parent: i64 }
fn mtp_files(app: &AppHandle) -> Vec<MtpFile> {
    let Some(tool) = tool(app, "mtp-files") else { return vec![] };
    let r = run(&tool, &[]);
    let mut files = Vec::new();
    let mut cur: Option<MtpFile> = None;
    for raw in r.out.lines() {
        let line = raw.trim();
        if let Some(v) = line.strip_prefix("File ID:") {
            if let Some(c) = cur.take() { files.push(c); }
            cur = Some(MtpFile { id: v.trim().parse().unwrap_or(-1),
                                 name: String::new(), parent: 0 });
        } else if let Some(c) = cur.as_mut() {
            if let Some(v) = line.strip_prefix("Filename:") { c.name = v.trim().into(); }
            if let Some(v) = line.strip_prefix("Parent ID:") {
                c.parent = v.trim().parse().unwrap_or(0);
            }
        }
    }
    if let Some(c) = cur { files.push(c); }
    files
}
fn mtp_folders(app: &AppHandle) -> Vec<(i64, String)> {
    let Some(tool) = tool(app, "mtp-folders") else { return vec![] };
    let r = run(&tool, &[]);
    r.out.lines().filter_map(|raw| {
        let t = raw.trim();
        let mut parts = t.splitn(2, ' ');
        let id: i64 = parts.next()?.parse().ok()?;
        Some((id, parts.next()?.trim().to_string()))
    }).collect()
}

fn sync_garmin(app: &AppHandle, state: &AppState, rule: &Rule,
               files: &[PathBuf], dry_run: bool) {
    let (Some(send), Some(del), Some(new_folder)) =
        (tool(app, "mtp-sendfile"), tool(app, "mtp-delfile"), tool(app, "mtp-newfolder"))
    else {
        state.note("MTP-tools ontbreken in de app");
        return;
    };
    if files.is_empty() {
        state.note(&format!("{}: geen bestanden in bronmap, Garmin-sync afgebroken", rule.name));
        return;
    }
    let folder_name = sanitize(if rule.garmin_dir.is_empty() { &rule.name }
                               else { &rule.garmin_dir });
    let remote_dir = format!("GARMIN/Music/{folder_name}");
    let folders = mtp_folders(app);
    let existing = mtp_files(app);
    if !folders.iter().any(|(_, n)| n == &folder_name) && !dry_run {
        match folders.iter().find(|(_, n)| n == "Music") {
            Some((music_id, _)) => {
                run(&new_folder, &[&folder_name, &music_id.to_string(), "0"]);
                state.note(&format!("Map {remote_dir} aangemaakt op horloge"));
            }
            None => {
                state.note("Map GARMIN/Music niet gevonden op horloge; sync overgeslagen");
                return;
            }
        }
    }
    let wanted: HashSet<String> = files.iter()
        .filter_map(|f| f.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
    let folder_id = folders.iter().find(|(_, n)| n == &folder_name).map(|(id, _)| *id);
    let on_device: HashSet<&str> = existing.iter()
        .filter(|f| folder_id.map(|id| f.parent == id).unwrap_or(false))
        .map(|f| f.name.as_str()).collect();
    let (mut added, mut removed, mut skipped) = (0, 0, 0);
    for f in files {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        if on_device.contains(name.as_str()) { skipped += 1; continue; }
        if dry_run { added += 1; continue; }
        state.note(&format!("Naar horloge: {name}"));
        let r = run(&send, &[&f.to_string_lossy(), &format!("{remote_dir}/")]);
        if r.rc == 0 { added += 1; }
        else { state.note(&format!("Versturen mislukt: {name}")); }
    }
    if let Some((folder_id, _)) = folders.iter().find(|(_, n)| n == &folder_name) {
        for f in &existing {
            let ext = Path::new(&f.name).extension().and_then(|e| e.to_str())
                .unwrap_or("").to_lowercase();
            if f.parent == *folder_id && AUDIO_EXTS.contains(&ext.as_str())
                && !wanted.contains(&f.name) {
                if dry_run { removed += 1; }
                else if run(&del, &["-n", &f.id.to_string()]).rc == 0 { removed += 1; }
            }
        }
    }
    if !dry_run {
        let m3u = format!("#EXTM3U\n{}\n", files.iter()
            .map(|f| format!("{folder_name}/{}",
                             f.file_name().unwrap().to_string_lossy()))
            .collect::<Vec<_>>().join("\n"));
        let tmp = std::env::temp_dir().join(format!("{folder_name}.m3u8"));
        let _ = std::fs::write(&tmp, m3u);
        if let Some(old) = existing.iter().find(|f| f.name == format!("{folder_name}.m3u8")) {
            run(&del, &["-n", &old.id.to_string()]);
        }
        run(&send, &[&tmp.to_string_lossy(), "GARMIN/Music/"]);
    }
    state.note(&format!("Garmin {folder_name}: +{added} -{removed} ={skipped}{}",
                        if dry_run { " (voorbeeld)" } else { "" }));
}

fn eject(path: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        run(Path::new("/bin/sync"), &[]);
        run(Path::new("/usr/sbin/diskutil"), &["eject", path]).rc == 0
    }
    #[cfg(target_os = "linux")]
    {
        run(Path::new("sync"), &[]);
        run(Path::new("udisksctl"), &["unmount", "-p", path]).rc == 0
            || run(Path::new("umount"), &[path]).rc == 0
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    { let _ = path; false }
}

fn sync_all(app: &AppHandle, state: &AppState, dry_run: bool) {
    if !state.try_start_sync() {
        state.note("Er loopt al een sync"); return;
    }
    // Sync tijdens rip is prima: alleen complete, geïndexeerde bestanden
    // gaan mee; de rest volgt bij de volgende aansluiting.
    if state.shared.lock().unwrap().rip_running {
        state.note_sync("Rip loopt nog: sync neemt wat klaar is, rest bij volgende aansluiting");
    }
    let cfg = load_config();
    let volumes = detect_volumes();
    let mtps = detect_mtp(app);
    let mass = cfg.devices.iter().find(|d| d.kind == "mass" && d.enabled);
    let mtp = cfg.devices.iter().find(|d| d.kind == "mtp" && d.enabled);
    let mut ytm = Ytm::new();
    let mut synced_volume: Option<Volume> = None;
    for rule in cfg.playlists.iter().filter(|r| r.enabled) {
        let tracks = if is_logged_in() {
            ytm.playlist_tracks(&rule.id).unwrap_or_default()
        } else { vec![] };
        let files = wanted_files(&cfg, rule, &tracks);
        if rule.to_shokz {
            if let Some(dev) = mass {
                match volumes.iter().find(|v| {
                    if dev.uuid.is_empty() { v.name == dev.name } else { v.uuid == dev.uuid }
                }) {
                    Some(vol) => {
                        let br = effective_bitrate(&cfg, rule, false);
                        let prepared = prepare_files(app, &files, br);
                        sync_mass(state, rule, &prepared, &vol.path, vol.free_gb, br, dry_run);
                        synced_volume = Some(vol.clone());
                    }
                    None => state.note(&format!("{} niet aangesloten", dev.name)),
                }
            }
        }
        if rule.to_garmin {
            if let Some(dev) = mtp {
                if mtps.iter().any(|d| {
                    (!dev.serial.is_empty() && d.serial == dev.serial) || d.label == dev.name
                }) {
                    let br = effective_bitrate(&cfg, rule, true);
                    state.note(&format!("{}: geschat {:.2} GB bij {} kbps voor Garmin",
                                        rule.name,
                                        estimated_total(&files, br) as f64 / 1e9, br));
                    let prepared = prepare_files(app, &files, br);
                    sync_garmin(app, state, rule, &prepared, dry_run);
                } else {
                    state.note("Garmin niet aangesloten");
                }
            }
        }
    }
    if !dry_run && cfg.auto_eject {
        if let Some(vol) = synced_volume {
            if eject(&vol.path) {
                state.note(&format!("{} ontkoppeld, kan van de draad", vol.name));
            }
        }
    }
    state.finish_sync();
}

// ---------- Commands ----------

#[derive(Serialize)]
struct Status {
    logged_in: bool,
    busy: String,
    rip_running: bool,
    sync_running: bool,
    rip_progress: String,
    sync_progress: String,
    progress: String,
    log: Vec<String>,
    volumes: Vec<Volume>,
    mtp: Vec<MtpDevice>,
    version: String,
}

#[derive(Serialize)]
struct FolderEntry { name: String, path: String, audio_count: u32, size_mb: f64 }

fn folder_stats(dir: &std::path::Path) -> (u32, f64) {
    let mut count = 0u32;
    let mut bytes = 0u64;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                let (c, b) = folder_stats(&p);
                count += c; bytes += b as u64;
            } else if p.extension().map(|x| {
                ["m4a", "mp3", "aac", "flac", "ogg", "opus", "wav"]
                    .contains(&x.to_string_lossy().to_lowercase().as_str())
            }).unwrap_or(false) {
                count += 1;
                bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    (count, bytes as f64 / 1e6)
}

/// Submappen van `path` (standaard: de syncfolder), met aantallen muziekbestanden.
#[tauri::command]
fn list_folders(path: String) -> Vec<FolderEntry> {
    let base = if path.is_empty() { load_config().rip_base_path() }
               else { expand_tilde(&path) };
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&base) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() && !e.file_name().to_string_lossy().starts_with('.') {
                let (audio_count, size_mb) = folder_stats(&p);
                out.push(FolderEntry {
                    name: e.file_name().to_string_lossy().into_owned(),
                    path: p.to_string_lossy().into_owned(),
                    audio_count, size_mb,
                });
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// Native mapkiezer (macOS: Finder-dialoog via osascript, Linux: zenity/kdialog).
#[tauri::command]
fn pick_folder(start: String) -> Option<String> {
    let start_path = if start.is_empty() { load_config().rip_base_path() }
                     else { expand_tilde(&start) };
    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "POSIX path of (choose folder with prompt \"OffSync\" default location \
             POSIX file \"{}\")",
            start_path.to_string_lossy().replace('"', "\\\""));
        let out = std::process::Command::new("osascript")
            .args(["-e", &script]).output().ok()?;
        if !out.status.success() { return None; }
        let picked = String::from_utf8_lossy(&out.stdout).trim()
            .trim_end_matches('/').to_string();
        if picked.is_empty() { None } else { Some(picked) }
    }
    #[cfg(not(target_os = "macos"))]
    {
        for (cmd, args) in [
            ("zenity", vec!["--file-selection", "--directory",
                            "--filename", &*start_path.to_string_lossy()]),
            ("kdialog", vec!["--getexistingdirectory",
                             &*start_path.to_string_lossy()]),
        ] {
            if let Ok(out) = std::process::Command::new(cmd).args(&args).output() {
                if out.status.success() {
                    let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !picked.is_empty() { return Some(picked); }
                }
                return None;
            }
        }
        None
    }
}

#[tauri::command]
fn get_config() -> Config { load_config() }

#[tauri::command]
fn set_config(cfg: Config) { save_config(&cfg); }

#[tauri::command]
fn get_status(app: AppHandle, state: State<AppState>) -> Status {
    let (busy, progress, log, rip_running, sync_running, rip_progress, sync_progress) = {
        let s = state.shared.lock().unwrap();
        (s.busy.clone(), s.progress.clone(), s.log.clone(),
         s.rip_running, s.sync_running, s.rip_progress.clone(), s.sync_progress.clone())
    };
    Status { logged_in: is_logged_in(), busy, rip_running, sync_running,
             rip_progress, sync_progress, progress, log,
             volumes: detect_volumes(), mtp: detect_mtp(&app),
             version: env!("CARGO_PKG_VERSION").into() }
}

#[tauri::command]
fn fetch_playlists() -> Result<Vec<RemotePlaylist>, String> {
    match Ytm::new().library_playlists() {
        Ok(list) => {
            log_line(&format!("Playlists opgehaald: {}", list.len()));
            if list.is_empty() {
                return Err("Ingelogd, maar YouTube gaf 0 playlists terug. \
                            Probeer opnieuw ophalen of log opnieuw in.".into());
            }
            Ok(list)
        }
        Err(e) => {
            log_line(&format!("Playlists ophalen mislukt: {e}"));
            Err(e)
        }
    }
}

#[tauri::command]
fn start_rip(app: AppHandle) {
    // Lange taak op eigen thread; voortgang via get_status
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        rip_all(&app, &state);
    });
}

#[tauri::command]
fn cancel_rip(state: State<AppState>) {
    state.shared.lock().unwrap().cancel_rip = true;
    state.note("Rip annuleren aangevraagd");
}

#[tauri::command]
fn start_sync(app: AppHandle, dry_run: bool) {
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        sync_all(&app, &state, dry_run);
    });
}

#[tauri::command]
async fn open_login(app: AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("login") {
        let _ = w.show();
        let _ = w.set_focus();
        return Ok(());
    }
    let url: tauri::Url = "https://music.youtube.com/".parse().unwrap();
    WebviewWindowBuilder::new(&app, "login", WebviewUrl::External(url))
        .title("Inloggen op YouTube")
        .inner_size(900.0, 680.0)
        .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.4 Safari/605.1.15")
        .build()
        .map_err(|e| e.to_string())?;
    // Poll cookies tot SAPISID er is, schrijf ze dan weg en sluit het venster
    let app2 = app.clone();
    std::thread::spawn(move || {
        for _ in 0..600 {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let Some(w) = app2.get_webview_window("login") else { return };
            if let Ok(cookies) = w.cookies() {
                let relevant: Vec<_> = cookies.iter().filter(|c| {
                    c.domain().map(|d| d.contains("youtube.com")
                        || d.contains("google.com")).unwrap_or(false)
                }).collect();
                if relevant.iter().any(|c| {
                    (c.name() == "SAPISID" || c.name() == "__Secure-3PAPISID")
                        && c.domain().map(|d| d.contains("youtube.com")).unwrap_or(false)
                }) {
                    let tuples: Vec<_> = relevant.iter().map(|c| (
                        c.domain().unwrap_or("").to_string(),
                        c.path().unwrap_or("/").to_string(),
                        c.name().to_string(), c.value().to_string(),
                        c.secure().unwrap_or(false),
                        4102444800,
                    )).collect();
                    write_cookies(&tuples);
                    log_line("Ingelogd op YouTube via app-venster");
                    let _ = w.close();
                    return;
                }
            }
        }
    });
    Ok(())
}

#[tauri::command]
fn import_chrome_session(app: AppHandle, state: State<AppState>) -> bool {
    let Some(ytdlp) = tool(&app, "yt-dlp") else { return false };
    let tmp = app_support().join("cookies-import.tmp");
    let tmp_s = tmp.to_string_lossy().into_owned();
    let r = run(&ytdlp, &["--cookies-from-browser", "chrome", "--cookies", &tmp_s,
                          "--skip-download", "--no-warnings",
                          "https://music.youtube.com/"]);
    // Alleen youtube/google-cookies bewaren, rest van de jar weggooien
    let raw = std::fs::read_to_string(&tmp).unwrap_or_default();
    let filtered: Vec<&str> = raw.lines().filter(|l| {
        l.starts_with('#') || l.contains("youtube.com") || l.contains("google.com")
    }).collect();
    write_private(&cookies_path(), &filtered.join("\n"));
    let _ = std::fs::remove_file(&tmp);
    let ok = is_logged_in();
    state.note(if ok { "Sessie uit Chrome geïmporteerd" }
               else { "Import mislukt; log eerst in in Chrome" });
    let _ = r;
    ok
}

#[tauri::command]
fn logout(app: AppHandle, state: State<AppState>) {
    let _ = std::fs::remove_file(cookies_path());
    if let Some(w) = app.get_webview_window("login") {
        let _ = w.clear_all_browsing_data();
        let _ = w.close();
    }
    state.note("Uitgelogd");
}

#[derive(Serialize)]
struct DepVersion { name: String, version: String }
#[tauri::command]
fn dep_versions(app: AppHandle) -> Vec<DepVersion> {
    let mut out = Vec::new();
    if let Some(t) = tool(&app, "yt-dlp") {
        out.push(DepVersion { name: "yt-dlp".into(),
                              version: run(&t, &["--version"]).out.trim().into() });
    }
    if let Some(t) = tool(&app, "deno") {
        out.push(DepVersion { name: "deno".into(),
            version: run(&t, &["--version"]).out.lines().next().unwrap_or("").into() });
    }
    if let Some(t) = tool(&app, "ffmpeg") {
        out.push(DepVersion { name: "ffmpeg".into(),
            version: run(&t, &["-version"]).out.lines().next().unwrap_or("").into() });
    }
    if tool(&app, "mtp-detect").is_some() {
        out.push(DepVersion { name: "libmtp".into(), version: "1.1.22 (gebundeld)".into() });
    }
    out
}

#[tauri::command]
fn check_updates(app: AppHandle, state: State<AppState>) -> String {
    let mut notes = Vec::new();
    // App-versie tegen GitHub-repo
    let client = reqwest::blocking::Client::new();
    let tag = client.get("https://api.github.com/repos/rvartanov/offsync/releases/latest")
        .header("User-Agent", "OffSync").send().ok()
        .filter(|r| r.status().is_success())
        .and_then(|r| r.json::<serde_json::Value>().ok())
        .and_then(|v| v.get("tag_name").and_then(|t| t.as_str()).map(String::from));
    match tag {
        Some(t) if t.contains(env!("CARGO_PKG_VERSION")) =>
            notes.push(format!("App is actueel ({})", env!("CARGO_PKG_VERSION"))),
        Some(t) => notes.push(format!("Nieuwe app-versie beschikbaar: {t}")),
        None => notes.push("App-updatecontrole: repo nog niet bereikbaar".into()),
    }
    // yt-dlp zelf bijwerken in app-support
    if let Some(bundled) = bundled_bin(&app)
        .map(|b| b.join(arch_dir()).join("yt-dlp"))
        .filter(|p| is_executable(p))
        .or_else(|| bundled_bin(&app).map(|b| b.join("yt-dlp"))) {
        let local_dir = app_support().join("bin");
        let _ = std::fs::create_dir_all(&local_dir);
        let local = local_dir.join("yt-dlp");
        if !local.exists() { let _ = std::fs::copy(&bundled, &local); }
        let r = run(&local, &["--update-to", "stable"]);
        let last = r.out.lines().last().unwrap_or("").to_string();
        if !last.is_empty() { notes.push(last); }
        state.note("yt-dlp updatecontrole klaar");
    }
    notes.join(" · ")
}

fn main() {
    // CLI-modus voor tests
    let args: Vec<String> = std::env::args().collect();
    if args.len() > 1 && args[1].starts_with("--") {
        // Minimale AppHandle-loze paden: tools zoeken naast executable/repo
        match args[1].as_str() {
            "--detect" => {
                for v in detect_volumes() { println!("VOLUME {} {} {}", v.name, v.uuid, v.path); }
                println!("MTP-detectie vereist de app-bundel");
            }
            "--estimate" if args.len() > 3 => {
                let dir = Path::new(&args[2]);
                let br: u32 = args[3].parse().unwrap_or(256);
                let files = audio_files(dir);
                println!("{} bestanden, geschat {} bytes bij {} kbps",
                         files.len(), estimated_total(&files, br), br);
            }
            "--sync-test" if args.len() > 3 => {
                // --sync-test <bronmap> <doelvolume>: sync alleen complete
                // bestanden (geen .download-*/.part), zoals tijdens een rip.
                let src = Path::new(&args[2]);
                let mut rule = Rule::default();
                rule.name = "test".into();
                rule.dest_dir = "test".into();
                let files: Vec<PathBuf> = audio_files(src).into_iter()
                    .filter(|f| !f.file_name().unwrap().to_string_lossy()
                        .starts_with(".download-"))
                    .collect();
                let state = AppState { shared: Mutex::new(Shared::default()) };
                sync_mass(&state, &rule, &files, &args[3], 100.0, 256, false);
                for line in state.shared.lock().unwrap().log.clone() { println!("{line}"); }
            }
            "--config" => {
                println!("{}", serde_json::to_string_pretty(&load_config()).unwrap());
            }
            "--playlists" => {
                println!("ingelogd: {}", is_logged_in());
                let mut ytm = Ytm::new();
                match ytm.library_playlists() {
                    Ok(list) => {
                        println!("{} playlists", list.len());
                        for pl in list.iter().take(10) {
                            println!("- {} ({:?})", pl.title, pl.count);
                        }
                    }
                    Err(e) => println!("fout: {e}"),
                }
            }
            "--debug-browse" if args.len() > 2 => {
                let mut ytm = Ytm::new();
                match ytm.browse(serde_json::json!({"browseId": args[2]})) {
                    Ok(root) => {
                        let mut counts: HashMap<String, usize> = HashMap::new();
                        walk(&root, &mut |node| {
                            if let Some(map) = node.as_object() {
                                for k in map.keys() {
                                    if k.ends_with("Renderer") {
                                        *counts.entry(k.clone()).or_default() += 1;
                                    }
                                }
                            }
                        });
                        let mut v: Vec<_> = counts.into_iter().collect();
                        v.sort_by(|a, b| b.1.cmp(&a.1));
                        for (k, n) in v.iter().take(15) { println!("{n} {k}"); }
                        walk(&root, &mut |node| {
                            if let Some(m) = node.get("messageRenderer") {
                                println!("message: {} {}",
                                    runs_text(m.get("text")),
                                    runs_text(m.get("subtext")));
                            }
                        });
                        if let Some(err) = root.get("error") {
                            println!("error: {}", err.get("message")
                                .and_then(|m| m.as_str()).unwrap_or("?"));
                        }
                    }
                    Err(e) => println!("fout: {e}"),
                }
            }
            "--tracks" if args.len() > 2 => {
                let mut ytm = Ytm::new();
                match ytm.playlist_tracks(&args[2]) {
                    Ok(tracks) => {
                        println!("{} nummers", tracks.len());
                        for t in tracks.iter().take(5) { println!("- {}", t.display()); }
                    }
                    Err(e) => println!("fout: {e}"),
                }
            }
            _ => println!("onbekende optie"),
        }
        return;
    }
    log_line(&format!("OffSync {} gestart", env!("CARGO_PKG_VERSION")));
    let app = tauri::Builder::default()
        .manage(AppState { shared: Mutex::new(Shared::default()) })
        .setup(|app| {
            // Aansluiten van gekoppeld volume -> sync (poll, werkt op Mac en Linux)
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let mut known: HashSet<String> = detect_volumes().iter()
                    .map(|v| if v.uuid.is_empty() { v.path.clone() } else { v.uuid.clone() })
                    .collect();
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    let cfg = load_config();
                    let volumes = detect_volumes();
                    let present: HashSet<String> = volumes.iter()
                        .map(|v| if v.uuid.is_empty() { v.path.clone() } else { v.uuid.clone() })
                        .collect();
                    let new_mount = volumes.iter().any(|v| {
                        let key = if v.uuid.is_empty() { v.path.clone() } else { v.uuid.clone() };
                        !known.contains(&key) && cfg.devices.iter().any(|d| {
                            d.kind == "mass" && d.enabled
                                && (if d.uuid.is_empty() { d.name == v.name } else { d.uuid == v.uuid })
                        })
                    });
                    known = present;
                    if new_mount {
                        let state = handle.state::<AppState>();
                        if cfg.paused {
                            state.note("Auto-sync gepauzeerd, volume blijft aangekoppeld");
                        } else if state.shared.lock().unwrap().busy.is_empty() {
                            sync_all(&handle, &state, false);
                        }
                    }
                }
            });
            // Dagelijkse rip-controle
            let handle2 = app.handle().clone();
            std::thread::spawn(move || loop {
                let cfg = load_config();
                if cfg.daily_rip && is_logged_in() {
                    let last: u64 = cfg.last_rip.parse().unwrap_or(0);
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs()).unwrap_or(0);
                    if now.saturating_sub(last) > 24 * 3600 {
                        let state = handle2.state::<AppState>();
                        if state.shared.lock().unwrap().busy.is_empty() {
                            rip_all(&handle2, &state);
                        }
                    }
                }
                std::thread::sleep(std::time::Duration::from_secs(3600));
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config, set_config, get_status, fetch_playlists,
            list_folders, pick_folder,
            start_rip, start_sync, cancel_rip, open_login, import_chrome_session,
            logout, dep_versions, check_updates
        ])
        .build(tauri::generate_context!())
        .expect("fout bij starten van OffSync");
    app.run(|_app, event| {
        if let tauri::RunEvent::Exit = event {
            log_line("OffSync afgesloten");
        }
    });
}
