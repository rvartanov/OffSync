//! Which disks are connected.

use crate::config::Device;
use crate::mtp::Watch;
use crate::proc::run;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Volume {
    pub name: String,
    pub uuid: String,
    pub path: PathBuf,
    pub free: u64,
    pub total: u64,
}

const SHORT: Duration = Duration::from_secs(20);

/// The folders where disks appear. Cheap, so it can be asked every few seconds.
pub fn mount_points() -> Vec<PathBuf> {
    let children = |dir: &Path| -> Vec<PathBuf> {
        fs::read_dir(dir)
            .map(|entries| {
                entries
                    .flatten()
                    // The start disk of a Mac is a link here, not a folder.
                    .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                    .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                    .map(|e| e.path())
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut found = if cfg!(target_os = "macos") {
        children(Path::new("/Volumes"))
    } else {
        ["/media", "/run/media"]
            .iter()
            .flat_map(|base| children(Path::new(base)))
            .flat_map(|user| children(&user))
            .collect()
    };
    found.sort();
    found
}

fn volume_id(path: &Path) -> Option<String> {
    let p = path.to_string_lossy();
    if cfg!(target_os = "macos") {
        let r = run(Path::new("/usr/sbin/diskutil"), &["info", &p], SHORT);
        let uuid = r
            .out
            .lines()
            .find_map(|l| l.trim().strip_prefix("Volume UUID:"))
            .map(|v| v.trim().to_string());
        r.ok.then(|| uuid.unwrap_or_default())
    } else {
        // Without an answer it is an ordinary folder and no disk.
        let r = run(Path::new("/usr/bin/findmnt"), &["-no", "UUID", "-M", &p], SHORT);
        r.ok.then(|| r.out.trim().to_string())
    }
}

pub fn volumes() -> Vec<Volume> {
    mount_points()
        .into_iter()
        .filter_map(|path| {
            let uuid = volume_id(&path)?;
            let (free, total) = rustix::fs::statvfs(&path)
                .map(|s| (s.f_bavail * s.f_frsize, s.f_blocks * s.f_frsize))
                .unwrap_or_default();
            Some(Volume { name: crate::files::file_name(&path), uuid, path, free, total })
        })
        .collect()
}

/// The disk that was paired. A disk has a number; the name decides only when it was paired without
/// one, and then only when a single disk has that name.
pub fn find_volume<'a>(device: &Device, volumes: &'a [Volume]) -> Option<&'a Volume> {
    if !device.uuid.is_empty() {
        return volumes.iter().find(|v| v.uuid == device.uuid);
    }
    let mut named = volumes.iter().filter(|v| v.name == device.name);
    match (named.next(), named.next()) {
        (Some(v), None) => Some(v),
        _ => None,
    }
}

/// Is a Garmin on the USB bus? Asking the watch itself would take it from other programs.
pub fn watch_on_usb() -> bool {
    if cfg!(target_os = "macos") {
        let r = run(Path::new("/usr/sbin/ioreg"), &["-p", "IOUSB", "-l", "-w", "0"], SHORT);
        return garmin_in(&r.out);
    }
    let vendor = |e: fs::DirEntry| fs::read_to_string(e.path().join("idVendor")).ok();
    fs::read_dir("/sys/bus/usb/devices")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(vendor)
        .any(|v| v.trim() == "091e")
}

/// 2334 is the number of Garmin, 091e, as `ioreg` writes it.
fn garmin_in(ioreg: &str) -> bool {
    ioreg
        .lines()
        .any(|l| l.split_once("\"idVendor\" = ").is_some_and(|(_, number)| number.trim() == "2334"))
}

pub fn is_paired_watch(device: &Device, watch: &Watch) -> bool {
    if device.serial.is_empty() {
        !device.name.is_empty() && device.name == watch.label
    } else {
        device.serial == watch.serial
    }
}

pub fn eject(path: &Path) -> bool {
    let p = path.to_string_lossy();
    let limit = Duration::from_secs(120);
    if cfg!(target_os = "macos") {
        return run(Path::new("/usr/sbin/diskutil"), &["eject", &p], limit).ok;
    }
    let source = run(Path::new("/usr/bin/findmnt"), &["-no", "SOURCE", "-M", &p], SHORT);
    let source = source.out.trim();
    !source.is_empty() && run(Path::new("/usr/bin/udisksctl"), &["unmount", "-b", source], limit).ok
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(name: &str, uuid: &str) -> Volume {
        Volume {
            name: name.into(),
            uuid: uuid.into(),
            path: PathBuf::from("/x"),
            free: 0,
            total: 0,
        }
    }

    #[test]
    fn a_disk_with_the_same_name_is_not_the_paired_disk() {
        let mut d = Device { name: "PLAYER".into(), uuid: "U-1".into(), ..Device::default() };
        assert!(find_volume(&d, &[volume("PLAYER", "U-2")]).is_none());
        assert!(find_volume(&d, &[volume("RENAMED", "U-1")]).is_some());
        d.uuid.clear();
        assert!(find_volume(&d, &[volume("PLAYER", "U-2")]).is_some());
        assert!(find_volume(&d, &[volume("PLAYER", "U-2"), volume("PLAYER", "U-3")]).is_none());
    }

    #[test]
    fn a_garmin_is_recognised_on_the_usb_bus() {
        assert!(garmin_in("  | |   \"idProduct\" = 1\n  | |   \"idVendor\" = 2334\n"));
        assert!(!garmin_in("  | |   \"idVendor\" = 23345\n  \"idProduct\" = 2334\n"));
    }

    #[test]
    fn a_watch_of_the_same_model_is_not_the_paired_watch() {
        let watch =
            Watch { label: "Garmin Example".into(), serial: "2".into(), ..Watch::default() };
        let mut d =
            Device { name: "Garmin Example".into(), serial: "1".into(), ..Device::default() };
        assert!(!is_paired_watch(&d, &watch));
        d.serial.clear();
        assert!(is_paired_watch(&d, &watch));
    }
}
