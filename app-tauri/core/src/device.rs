//! Which disks are connected.

use crate::config::Device;
use crate::known::Room;
use crate::mtp::Watch;
use crate::proc::run;
use serde::{Deserialize, Serialize};
use std::fs;
use std::os::unix::fs::MetadataExt;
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

/// What `diskutil info -plist` says of a volume.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "PascalCase")]
struct Info {
    #[serde(rename = "VolumeUUID")]
    uuid: String,
    device_identifier: String,
    filesystem_type: String,
    content: String,
    bus_protocol: String,
    mount_point: String,
    internal: Option<bool>,
    removable_media: bool,
    writable_volume: Option<bool>,
    system_image: bool,
}

/// What `diskutil apfs list -plist` says.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "PascalCase")]
struct Apfs {
    containers: Vec<Container>,
}
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "PascalCase")]
struct Container {
    volumes: Vec<ApfsVolume>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ApfsVolume {
    device_identifier: String,
    roles: Vec<String>,
}

/// The number of a volume of a Mac, or nothing when music does not belong there: a disk inside the
/// Mac, a part of macOS on any disk, a disk image, or a volume that cannot be written. Names do not
/// count, because they differ for each language. What is not certain is refused.
fn storage_id(info: &[u8], apfs: impl FnOnce() -> Vec<u8>) -> Option<String> {
    let info: Info = plist::from_bytes(info).ok()?;
    // A card in the reader of a Mac is internal, but can be taken out.
    let outside = info.internal == Some(false) || info.removable_media;
    let of_the_system = info.system_image
        || info.mount_point == "/"
        || ["EFI", "Apple_Boot"].contains(&info.content.as_str());
    let image = info.bus_protocol == "Disk Image";
    if !outside || of_the_system || image || info.writable_volume == Some(false) {
        return None;
    }
    if info.filesystem_type == "apfs" {
        // An external disk with macOS has these too: System, Data, Recovery, Preboot, VM, Update.
        let list: Apfs = plist::from_bytes(&apfs()).ok()?;
        let mut all = list.containers.iter().flat_map(|c| &c.volumes);
        let volume = all.find(|v| v.device_identifier == info.device_identifier)?;
        if !volume.roles.is_empty() {
            return None;
        }
    }
    Some(info.uuid)
}

/// The number of the volume at this place, when OffSync may use it.
fn volume_id(path: &Path) -> Option<String> {
    let p = path.to_string_lossy();
    if cfg!(target_os = "macos") {
        // First with a time limit: a network share that hangs would hold up the rest.
        let ask = |args: &[&str]| run(Path::new("/usr/sbin/diskutil"), args, SHORT);
        let info = ask(&["info", "-plist", &p]);
        let apfs = || ask(&["apfs", "list", "-plist"]).out.into_bytes();
        let uuid = info.ok.then(|| storage_id(info.out.as_bytes(), apfs))??;
        // A folder that a disk left behind is on the start disk.
        let disk = |p: &Path| fs::metadata(p).ok().map(|m| m.dev());
        let mounted = disk(path)? != disk(path.parent()?)?;
        (mounted && !path.join("System/Library/CoreServices").exists()).then_some(uuid)
    } else {
        // Without an answer it is an ordinary folder and no disk.
        let r = run(Path::new("/usr/bin/findmnt"), &["-no", "UUID", "-M", &p], SHORT);
        r.ok.then(|| r.out.trim().to_string())
    }
}

/// Free and total room of the disk that is mounted here now. Cheap: it asks the disk nothing.
pub fn room(path: &Path) -> Option<Room> {
    let disk = |p: &Path| fs::metadata(p).ok().map(|m| m.dev());
    // A folder that a disk left behind would give the room of the start disk.
    if disk(path)? == disk(path.parent()?)? {
        return None;
    }
    let s = rustix::fs::statvfs(path).ok()?;
    Some(Room { free: s.f_bavail * s.f_frsize, total: s.f_blocks * s.f_frsize })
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

/// Is this still the same disk, and one that OffSync may use? Asked right before each change.
pub fn may_write(volume: &Volume) -> bool {
    volume_id(&volume.path).is_some_and(|uuid| uuid == volume.uuid)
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

    /// Made-up output of a Mac. `keys`: what differs from a USB player.
    fn info(keys: &[(&str, &str)]) -> Vec<u8> {
        let mut all = std::collections::BTreeMap::from([
            ("VolumeUUID", "<string>U-1</string>"),
            ("VolumeName", "<string>PLAYER</string>"),
            ("DeviceIdentifier", "<string>disk4s1</string>"),
            ("FilesystemType", "<string>msdos</string>"),
            ("Content", "<string>DOS_FAT_32</string>"),
            ("BusProtocol", "<string>USB</string>"),
            ("MountPoint", "<string>/Volumes/PLAYER</string>"),
            ("Internal", "<false/>"),
            ("RemovableMedia", "<true/>"),
            ("WritableVolume", "<true/>"),
            ("SystemImage", "<false/>"),
            ("Size", "<integer>4000000000</integer>"),
        ]);
        all.extend(keys.iter().copied());
        all.retain(|_, v| !v.is_empty());
        let all: String = all.iter().map(|(k, v)| format!("<key>{k}</key>{v}")).collect();
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>{all}</dict></plist>")
            .into_bytes()
    }
    fn apfs(role: &str) -> Vec<u8> {
        let roles = if role.is_empty() { "".into() } else { format!("<string>{role}</string>") };
        format!(
            "<plist version=\"1.0\"><dict><key>Containers</key><array><dict>\
             <key>ContainerReference</key><string>disk5</string><key>Volumes</key><array>\
             <dict><key>DeviceIdentifier</key><string>disk5s9</string><key>Roles</key><array/></dict>\
             <dict><key>DeviceIdentifier</key><string>disk5s1</string><key>Name</key><string>x</string>\
             <key>Roles</key><array>{roles}</array></dict></array></dict></array></dict></plist>"
        )
        .into_bytes()
    }

    #[test]
    fn a_player_a_card_and_an_external_disk_are_storage() {
        let none = || panic!("not asked for");
        let ok = Some("U-1".to_string());
        assert_eq!(storage_id(&info(&[]), none), ok);
        // A card in the reader of the Mac, and a USB disk that is not removable.
        assert_eq!(storage_id(&info(&[("Internal", "<true/>")]), none), ok);
        assert_eq!(storage_id(&info(&[("RemovableMedia", "<false/>")]), none), ok);
        // The name says nothing.
        assert_eq!(storage_id(&info(&[("VolumeName", "<string>Recovery</string>")]), none), ok);
        assert_eq!(storage_id(&info(&[("VolumeUUID", "")]), none), Some(String::new()));
        let disk = [
            ("FilesystemType", "<string>apfs</string>"),
            ("DeviceIdentifier", "<string>disk5s1</string>"),
        ];
        assert_eq!(storage_id(&info(&disk), || apfs("")), ok);
    }

    #[test]
    fn a_volume_of_the_system_is_never_storage() {
        let inside = [("Internal", "<true/>"), ("RemovableMedia", "<false/>")];
        let none = || panic!("not asked for");
        assert_eq!(storage_id(&info(&inside), none), None);
        for (key, value) in [
            ("WritableVolume", "<false/>"),
            ("BusProtocol", "<string>Disk Image</string>"),
            ("MountPoint", "<string>/</string>"),
            ("SystemImage", "<true/>"),
            ("Content", "<string>EFI</string>"),
        ] {
            assert_eq!(storage_id(&info(&[(key, value)]), none), None, "{key}");
        }
        // The same on an external disk with macOS.
        let disk = [
            ("FilesystemType", "<string>apfs</string>"),
            ("DeviceIdentifier", "<string>disk5s1</string>"),
        ];
        for role in ["System", "Data", "Recovery", "Preboot", "VM", "Update", "Backup"] {
            assert_eq!(storage_id(&info(&disk), || apfs(role)), None, "{role}");
        }
        // Without a clear answer: no.
        assert_eq!(storage_id(&info(&disk), Vec::new), None);
        let unknown = [("Internal", ""), ("RemovableMedia", "")];
        assert_eq!(storage_id(&info(&unknown), none), None);
        assert_eq!(storage_id(b"not a list", none), None);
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
