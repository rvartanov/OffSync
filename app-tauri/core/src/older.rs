//! Settings from before the sync rules: a playlist went to "the player" and "the watch", with folders
//! and a bitrate of its own. Read only, and turned into rules.

use crate::config::{self, Device, Rule, ORIGINAL};
use crate::files::sanitize;
use serde::Deserialize;
use serde_json::Value;

/// Then the highest choice, which meant: as it was downloaded.
const HIGHEST: u32 = 256;

#[derive(Deserialize)]
#[serde(default)]
struct Playlist {
    name: String,
    id: String,
    rip_dir: String,
    source_dir: String,
    dest_dir: String,
    garmin_dir: String,
    enabled: bool,
    to_shokz: bool,
    to_garmin: bool,
}

impl Default for Playlist {
    fn default() -> Self {
        Playlist {
            name: String::new(),
            id: String::new(),
            rip_dir: String::new(),
            source_dir: String::new(),
            dest_dir: String::new(),
            garmin_dir: String::new(),
            enabled: true,
            to_shokz: true,
            to_garmin: false,
        }
    }
}

#[derive(Deserialize)]
#[serde(default)]
pub struct Config {
    volume_name: String,
    volume_uuid: String,
    rip_base: String,
    auto_eject: bool,
    paused: bool,
    prune_rip: bool,
    language: String,
    daily_rip: bool,
    devices: Vec<Device>,
    playlists: Vec<Playlist>,
    bitrate_shokz: u32,
    bitrate_garmin: u32,
}

impl Default for Config {
    fn default() -> Self {
        let now = config::Config::default();
        Config {
            volume_name: String::new(),
            volume_uuid: String::new(),
            rip_base: now.rip_base,
            auto_eject: true,
            paused: now.paused,
            prune_rip: now.prune_rip,
            language: now.language,
            daily_rip: true,
            devices: vec![],
            playlists: vec![],
            bitrate_shokz: HIGHEST,
            bitrate_garmin: 192,
        }
    }
}

pub fn is_older(settings: &Value) -> bool {
    settings.is_object() && settings.get("version").is_none()
}

impl Config {
    pub fn renew(self) -> config::Config {
        let mut devices = self.devices;
        if devices.is_empty() && !self.volume_name.is_empty() {
            devices.push(Device {
                kind: "mass".into(),
                name: self.volume_name,
                uuid: self.volume_uuid,
                ..Device::default()
            });
        }
        for d in &mut devices {
            let watch = d.kind == "mtp";
            let rate = if watch { self.bitrate_garmin } else { self.bitrate_shokz };
            d.bitrate = if rate >= HIGHEST { ORIGINAL } else { rate };
            // A playlist could have a bitrate of its own. What is on the device stays as it is.
            d.only_new = true;
            // A watch only synced when it was asked for.
            d.auto_sync = !watch;
            d.auto_eject = !watch && self.auto_eject;
        }
        let of = |kind: &str| {
            let mut all = devices.iter().filter(|d| d.kind == kind);
            all.clone().find(|d| d.enabled).or_else(|| all.next()).map(Device::key)
        };
        let (player, watch) = (of("mass"), of("mtp"));
        let mut playlists = vec![];
        for p in self.playlists {
            let rule = |device: String, folder: String| Rule {
                name: p.name.clone(),
                id: p.id.clone(),
                device,
                folder,
                rip_dir: p.rip_dir.clone(),
                source_dir: p.source_dir.clone(),
                enabled: p.enabled,
                ..Rule::default()
            };
            let on_watch = sanitize(if p.garmin_dir.is_empty() { &p.name } else { &p.garmin_dir });
            let to_player = player.clone().filter(|_| p.to_shokz);
            let to_watch = watch.clone().filter(|_| p.to_garmin);
            if to_player.is_none() && to_watch.is_none() {
                // It still downloads, and a device can be chosen.
                playlists.push(rule(String::new(), p.dest_dir.clone()));
            }
            playlists.extend(to_player.map(|d| rule(d, p.dest_dir.clone())));
            playlists.extend(to_watch.map(|d| rule(d, on_watch)));
        }
        config::Config {
            version: config::VERSION,
            revision: 0,
            rip_base: self.rip_base,
            paused: self.paused,
            prune_rip: self.prune_rip,
            downloads: config::Config::default().downloads,
            look_every: config::Config::default().look_every,
            language: self.language,
            theme: config::Config::default().theme,
            live: self.daily_rip,
            check_updates: true,
            told_background: false,
            links: vec![],
            devices,
            playlists,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn renewed(settings: Value) -> config::Config {
        assert!(is_older(&settings));
        serde_json::from_value::<Config>(settings).unwrap().renew()
    }

    #[test]
    fn a_playlist_becomes_a_rule_for_each_device_with_its_own_folder() {
        let cfg = renewed(json!({
            "auto_eject": false, "daily_rip": false, "bitrate_shokz": 256, "bitrate_garmin": 128,
            "last_rip": "42",
            "devices": [{"kind": "mass", "name": "PLAYER", "uuid": "U-1", "enabled": true},
                {"kind": "mtp", "name": "Garmin Example", "serial": "000EXAMPLE", "enabled": false}],
            "playlists": [{"name": "Calm", "id": "PL-a", "rip_dir": "c", "source_dir": "/own",
                "dest_dir": "01/Calm", "garmin_dir": "Calm: 2", "to_garmin": true, "bitrate": 128}]
        }));
        let rules: Vec<_> =
            cfg.playlists.iter().map(|r| (r.device.as_str(), r.folder.as_str())).collect();
        assert_eq!(rules, [("mass:U-1", "01/Calm"), ("mtp:000EXAMPLE", "Calm- 2")]);
        assert!(cfg.playlists.iter().all(|r| r.source_dir == "/own" && r.rip_dir == "c"));
        assert!(!cfg.live);
        let (player, watch) = (&cfg.devices[0], &cfg.devices[1]);
        assert_eq!((player.bitrate, watch.bitrate), (ORIGINAL, 128));
        assert!(player.only_new && player.auto_sync && !player.auto_eject);
        assert!(watch.only_new && !watch.auto_sync && !watch.auto_eject && !watch.enabled);
    }

    #[test]
    fn a_playlist_without_a_device_stays() {
        let cfg = renewed(json!({"playlists": [{"name": "Calm", "id": "PL-a", "enabled": false}]}));
        assert_eq!((cfg.playlists.len(), cfg.playlists[0].device.as_str()), (1, ""));
        assert!(!cfg.playlists[0].enabled);
    }
}
