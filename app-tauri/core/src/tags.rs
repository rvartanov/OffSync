//! What YouTube Music knows for certain about a song goes into a new download: the album, who made
//! it, the year, the number on it and the square cover. What it does not say stays empty.

use crate::files::{file_name, normalize};
use crate::i18n::Msg;
use crate::proc::run_until;
use crate::tools::Env;
use crate::ytm::{columns, runs, walk, Browse, Track};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::Duration;

#[derive(Default, Clone, PartialEq, Debug)]
pub struct About {
    pub album: String,
    pub album_artist: String,
    pub year: String,
    pub track: String,
    /// The address of the cover.
    pub cover: String,
}

/// What was asked in this run: songs of one album ask only once.
#[derive(Default)]
pub struct Albums(HashMap<String, Value>);

fn first<'v>(root: &'v Value, name: &str) -> Option<&'v Value> {
    let mut found = None;
    walk(root, &mut |node| found = found.or_else(|| node.get(name)));
    found
}

/// Only a year is a year.
fn year(text: &str) -> Option<String> {
    let mut words = text.split(" • ").map(str::trim);
    let is_year = |w: &&str| w.len() == 4 && w.bytes().all(|b| b.is_ascii_digit());
    words.find(is_year).map(String::from)
}

/// The largest square picture. A clip has a wide one, and that is no cover.
fn cover(song: &Value) -> Option<String> {
    let all = song.pointer("/thumbnail/thumbnails")?.as_array()?;
    let side = |t: &Value, name: &str| t.get(name).and_then(Value::as_u64).unwrap_or(0);
    let square = |t: &&Value| side(t, "width") > 0 && side(t, "width") == side(t, "height");
    let best = all.iter().filter(square).max_by_key(|t| side(t, "width"))?;
    Some(best.get("url")?.as_str()?.to_string())
}

/// `Err` when there was no answer, `None` when YouTube Music has no album with this song.
pub fn about(
    web: &mut dyn Browse,
    albums: &mut Albums,
    track: &Track,
) -> Result<Option<About>, Msg> {
    let id = &track.video_id;
    let answer = web.ask("next", json!({"videoId": id, "isAudioOnly": true}))?;
    let Some((mut about, album_id)) = of_song(&answer, id) else { return Ok(None) };
    if !albums.0.contains_key(&album_id) {
        let page = web.browse(json!({ "browseId": album_id }))?;
        albums.0.insert(album_id.clone(), page);
    }
    of_album(&albums.0[&album_id], track, &mut about);
    Ok(Some(about))
}

/// What the answer says of the song itself, and the id of its album.
fn of_song(answer: &Value, id: &str) -> Option<(About, String)> {
    let mut song = None;
    walk(answer, &mut |node| {
        let this = node.get("playlistPanelVideoRenderer");
        let same = |s: &&Value| s.get("videoId").and_then(Value::as_str) == Some(id);
        song = song.or_else(|| this.filter(same));
    });
    let song = song?;
    let line = song.get("longBylineText");
    let (mut album, mut album_id) = (String::new(), String::new());
    for run in line?.get("runs")?.as_array()? {
        let to = run.pointer("/navigationEndpoint/browseEndpoint/browseId").and_then(Value::as_str);
        if let Some(to) = to.filter(|to| to.starts_with("MPRE")) {
            album_id = to.into();
            album = run.get("text")?.as_str()?.into();
        }
    }
    if album.is_empty() {
        return None;
    }
    let about = About {
        album,
        year: year(&runs(line)).unwrap_or_default(),
        cover: cover(song).unwrap_or_default(),
        ..About::default()
    };
    Some((about, album_id))
}

fn of_album(page: &Value, track: &Track, about: &mut About) {
    if let Some(head) = first(page, "musicResponsiveHeaderRenderer") {
        about.album_artist = runs(head.get("straplineTextOne"));
        if about.year.is_empty() {
            about.year = year(&runs(head.get("subtitle"))).unwrap_or_default();
        }
    }
    // The album can hold another recording under the same title, so only one song may fit.
    let mut fits = vec![];
    walk(page, &mut |node| {
        let Some(row) = node.get("musicResponsiveListItemRenderer") else { return };
        let same_id = row.pointer("/playlistItemData/videoId").and_then(Value::as_str)
            == Some(&track.video_id);
        let title = columns(row).into_iter().next().unwrap_or_default();
        if same_id || normalize(&title) == normalize(&track.title) {
            fits.push(runs(row.get("index")));
        }
    });
    if let [number] = &fits[..] {
        if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) {
            about.track.clone_from(number);
        }
    }
}

/// Put it into the song. The sound stays as it is; when anything fails, so does the file.
/// `work` is the start of the names to work under, beside the song. `ready` hears the new size just
/// before the new file takes its place, and can still stop that.
pub fn write(
    env: &Env,
    (file, work): (&Path, &Path),
    about: &About,
    picture: Option<&[u8]>,
    ready: &mut dyn FnMut(u64) -> bool,
    cancelled: &dyn Fn() -> bool,
) -> bool {
    let Some(ffmpeg) = env.tool("ffmpeg") else { return false };
    let state = |p: &Path| fs::metadata(p).ok().map(|m| (m.len(), m.modified().ok(), m.ino()));
    let before = state(file);
    let beside = |end: &str| work.with_file_name(format!("{}.{end}", file_name(work)));
    let (image, made) = (beside("jpg"), beside("tagged.m4a"));
    let with_picture = picture.is_some_and(|p| fs::write(&image, p).is_ok());
    let text = |p: &Path| p.to_string_lossy().into_owned();
    let mut args: Vec<String> =
        ["-hide_banner", "-nostdin", "-loglevel", "error", "-y", "-i"].map(String::from).to_vec();
    args.push(text(file));
    if with_picture {
        args.extend(["-f", "jpeg_pipe", "-i"].map(String::from));
        args.push(text(&image));
    }
    args.extend(["-map", "0:a:0"].map(String::from));
    if with_picture {
        args.extend(["-map", "1:v:0", "-disposition:v:0", "attached_pic"].map(String::from));
    }
    args.extend(["-map_metadata", "0", "-c", "copy"].map(String::from));
    for (name, value) in [
        ("album", &about.album),
        ("album_artist", &about.album_artist),
        ("date", &about.year),
        ("track", &about.track),
    ] {
        let value: String = value.chars().filter(|c| !c.is_control()).collect();
        if !value.is_empty() {
            args.extend(["-metadata".into(), format!("{name}={value}")]);
        }
    }
    args.extend(["-f".into(), "ipod".into(), text(&made)]);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let r = run_until(&ffmpeg, &args, Duration::from_secs(120), cancelled);
    let size = |p: &Path| fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    // Never a song that lost a part of itself.
    let whole = size(&made) > 0 && size(&made) >= size(file) / 100 * 98;
    // On the disk before it takes the place of the old one.
    let kept = || fs::File::open(&made).and_then(|f| f.sync_all()).is_ok();
    // The user can have put another file there meanwhile.
    let same = || state(file).is_some_and(|now| Some(now) == before);
    let done =
        r.ok && whole && kept() && same() && ready(size(&made)) && fs::rename(&made, file).is_ok();
    let _ = fs::remove_file(&made);
    let _ = fs::remove_file(&image);
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers by what is asked, and counts.
    struct Music(Value, Value, Vec<String>);
    impl Browse for Music {
        fn ask(&mut self, what: &str, _: Value) -> Result<Value, Msg> {
            self.2.push(what.into());
            Ok(if what == "next" { self.0.clone() } else { self.1.clone() })
        }
    }

    fn song(id: &str, line: Value, sizes: &[(u32, u32)]) -> Value {
        let pictures: Vec<Value> = sizes
            .iter()
            .map(|(w, h)| json!({"url": format!("https://example.test/{w}"), "width": w, "height": h}))
            .collect();
        json!({"contents": [{"playlistPanelVideoRenderer": {"videoId": id,
            "longBylineText": {"runs": line}, "thumbnail": {"thumbnails": pictures}}}]})
    }
    fn album(rows: &[(&str, &str, &str)]) -> Value {
        let rows: Vec<Value> = rows
            .iter()
            .map(|(number, id, title)| {
                json!({"musicResponsiveListItemRenderer": {
                    "index": {"runs": [{"text": number}]}, "playlistItemData": {"videoId": id},
                    "flexColumns": [{"musicResponsiveListItemFlexColumnRenderer":
                        {"text": {"runs": [{"text": title}]}}}]}})
            })
            .collect();
        json!({"head": {"musicResponsiveHeaderRenderer": {
            "straplineTextOne": {"runs": [{"text": "Various"}]},
            "subtitle": {"runs": [{"text": "Album"}, {"text": " • "}, {"text": "1999"}]}}}, "rows": rows})
    }
    fn on_album() -> Value {
        json!([{"text": "Band"}, {"text": " • "}, {"text": "Blue",
            "navigationEndpoint": {"browseEndpoint": {"browseId": "MPREb_x"}}}, {"text": " • "}, {"text": "1998"}])
    }
    fn track(id: &str, title: &str) -> Track {
        Track { video_id: id.into(), title: title.into(), artist: "Band".into() }
    }

    #[test]
    fn a_song_of_an_album_gets_its_details_and_the_square_cover() {
        let next = song("v-2", on_album(), &[(60, 60), (544, 544), (1280, 720)]);
        let page = album(&[("1", "other", "One"), ("2", "clip", "Two")]);
        let mut web = Music(next, page, vec![]);
        let mut albums = Albums::default();
        let want = About {
            album: "Blue".into(),
            album_artist: "Various".into(),
            year: "1998".into(),
            track: "2".into(),
            cover: "https://example.test/544".into(),
        };
        assert_eq!(about(&mut web, &mut albums, &track("v-2", "Two")).unwrap(), Some(want));
        // The album is asked for once.
        about(&mut web, &mut albums, &track("v-2", "Two")).unwrap();
        assert_eq!(web.2, ["next", "browse", "next"]);
    }

    #[test]
    fn what_is_not_certain_stays_empty() {
        // The same title twice on the album: which one it is cannot be told.
        let page = album(&[("1", "a", "Two"), ("2", "b", "Two")]);
        let mut web = Music(song("v-2", on_album(), &[(1280, 720)]), page, vec![]);
        let got = about(&mut web, &mut Albums::default(), &track("v-2", "Two")).unwrap().unwrap();
        assert_eq!((got.track.as_str(), got.cover.as_str()), ("", ""));
        // A clip has no album, and views are no year.
        let clip = json!([{"text": "Band"}, {"text": " • "}, {"text": "1998 views"}]);
        let mut web = Music(song("v-2", clip, &[(853, 479)]), json!({}), vec![]);
        assert_eq!(about(&mut web, &mut Albums::default(), &track("v-2", "Two")).unwrap(), None);
        // An answer about another song.
        let mut web = Music(song("v-9", on_album(), &[(544, 544)]), json!({}), vec![]);
        assert_eq!(about(&mut web, &mut Albums::default(), &track("v-2", "Two")).unwrap(), None);
    }
}
