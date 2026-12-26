//! Names and folders: what may become a path, and how two names are compared.

use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

pub const AUDIO_EXTS: [&str; 7] = ["m4a", "mp3", "aac", "ogg", "opus", "flac", "wav"];

pub fn extension(name: &str) -> String {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn is_audio_name(name: &str) -> bool {
    !name.starts_with('.') && AUDIO_EXTS.contains(&extension(name).as_str())
}

/// Complete music files directly in a folder. Hidden files are unfinished downloads or system files.
pub fn audio_files(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
                .filter(|e| is_audio_name(&e.file_name().to_string_lossy()))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}

pub fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Two names are the same file on a player when these are equal: a FAT disk ignores capitals, and
/// macOS can write an accent as a separate character.
pub fn same_name_key(name: &str) -> String {
    name.nfc().collect::<String>().to_lowercase()
}

/// The same without the extension: a converted copy can have another one.
pub fn same_stem_key(name: &str) -> String {
    same_name_key(&Path::new(name).file_stem().unwrap_or_default().to_string_lossy())
}

/// A title as compared between YouTube and a file on disk.
pub fn normalize(s: &str) -> String {
    let mut t = s.to_lowercase();
    for junk in [
        "(official video)",
        "(official audio)",
        "[official video]",
        "(official music video)",
        "(lyrics)",
        "(audio)",
        "(visualizer)",
    ] {
        t = t.replace(junk, "");
    }
    t = t.replace("feat.", "ft");
    let folded: String = t.nfkd().filter(|c| !is_combining_mark(*c)).collect();
    folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A name that is safe on every disk, FAT included. Never empty, hidden or a path.
pub fn sanitize(s: &str) -> String {
    let replaced: String = s
        .nfc()
        .map(|c| match c {
            '/' | ':' | '\\' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    // 180 bytes, not characters: with a prefix and an extension it stays under the limit of 255.
    let mut end = replaced.len().min(180);
    while !replaced.is_char_boundary(end) {
        end -= 1;
    }
    let trimmed = replaced[..end].trim_start_matches(['.', ' ']).trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        "unknown".into()
    } else {
        trimmed.into()
    }
}

/// A folder below a chosen base, or nothing when it would leave that base.
pub fn relative_folder(text: &str) -> Option<PathBuf> {
    let path = Path::new(text.trim());
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::Normal(name) => out.push(sanitize(&name.to_string_lossy())),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Remove this folder when nothing is left in it. What the Finder keeps there about its own window does not
/// count.
pub fn remove_empty(dir: &Path) {
    const FINDER: &str = ".DS_Store";
    let Ok(mut left) = fs::read_dir(dir) else { return };
    // Something that cannot be read counts as well.
    if left.all(|e| e.is_ok_and(|e| e.file_name() == FINDER)) {
        let _ = fs::remove_file(dir.join(FINDER));
        let _ = fs::remove_dir(dir);
    }
}

/// A plain file name: what a list on disk may point to.
pub fn is_plain_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', '\0'])
}

/// Write a file so that a crash leaves the old one or the new one, readable by this user only.
pub fn write_private(path: &Path, content: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    // Two writers would share the temporary name.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = path.with_file_name(format!(".{}.new", file_name(path)));
    let _ = fs::remove_file(&tmp);
    let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(content)?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, path)
}

pub fn private_dir(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_never_leaves_its_base() {
        for bad in ["", "  ", "/abs", "..", "a/../../b", "../x"] {
            assert_eq!(relative_folder(bad), None, "{bad:?}");
        }
        assert_eq!(relative_folder("a/b: c").unwrap(), PathBuf::from("a").join("b- c"));
    }

    #[test]
    fn sanitized_names_are_plain_and_short_enough() {
        assert_eq!(sanitize("../a/b"), "-a-b");
        assert_eq!(sanitize("..."), "unknown");
        assert_eq!(sanitize("a\nb"), "a-b");
        assert!(sanitize(&"é".repeat(400)).len() <= 180);
        assert!(is_plain_name(&sanitize(".hidden")));
    }

    #[test]
    fn accents_compare_equal_however_they_are_written() {
        assert_eq!(normalize("Beyonce\u{301} – Halo (Official Video)"), "beyonce halo");
        assert_eq!(normalize("Beyoncé - Halo"), "beyonce halo");
        assert_eq!(same_name_key("E\u{301}tude.m4a"), same_name_key("étude.M4A"));
    }

    #[test]
    fn unfinished_downloads_are_no_music() {
        let dir = tempfile::tempdir().unwrap();
        for name in [".download-abc.m4a", "._x.m4a", "a.m4a", "note.txt"] {
            fs::write(dir.path().join(name), "x").unwrap();
        }
        assert_eq!(audio_files(dir.path()), vec![dir.path().join("a.m4a")]);
    }
}
