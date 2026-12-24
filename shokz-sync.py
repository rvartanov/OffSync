#!/usr/bin/env python3
"""Shokz-sync: spiegel MediaHuman-ripmappen naar de Shokz, gefilterd op de
actuele YouTube Music-playlists.

MediaHuman verwijdert geen bestanden als een nummer uit de playlist
verdwijnt. Dit script haalt daarom per playlist de actuele tracklijst op
via ytmusicapi en synct alleen bestanden die daar nog in staan. Bestanden
op het doel (Shokz) die niet meer in de playlist staan, worden verwijderd.
Uit de rip-map zelf wordt niets verwijderd (alleen gerapporteerd), tenzij
--prune-rip expliciet wordt meegegeven.

Config: ~/.config/shokz-sync/config.json (zie config.example.json).
  volume_name/volume_uuid: herkenning van het doelvolume.
  rip_base: basismap met de rip-mappen.
  auto_eject: ontkoppel het volume na een sync (standaard aan).
  paused: automatische trigger doet niets (handmatige sync blijft werken).
  prune_rip: verwijder ook verouderde bestanden uit de rip-map (standaard uit).
  playlists: sync-regels met id, rip_dir (of source_dir als volledig pad),
             dest_dir en enabled.
"""
import argparse
import fcntl
import json
import os
import re
import shutil
import subprocess
import sys
import unicodedata
from datetime import datetime
from pathlib import Path

HOME = Path.home()
CONFIG_PATH = Path(os.environ.get(
    "SHOKZ_SYNC_CONFIG", HOME / ".config" / "shokz-sync" / "config.json"))
LOG_PATH = HOME / "Library" / "Logs" / "shokz-sync.log"
LOCK_PATH = HOME / ".local" / "share" / "shokz-sync" / "sync.lock"
AUDIO_EXTS = {".m4a", ".mp3", ".aac", ".flac", ".wav", ".ogg"}
SKIP_SUFFIXES = (".part", ".tmp", ".download", ".crdownload")

DEFAULT_CONFIG = {
    "volume_name": "",
    "volume_uuid": "",
    "rip_base": "~/Music/ShokzAutoSync",
    "auto_eject": True,
    "paused": False,
    "prune_rip": False,
    "auth_file": "~/.local/share/applemusic-ytsync/browser.json",
    "playlists": [],
}


def log(msg):
    line = f"{datetime.now():%Y-%m-%d %H:%M:%S} {msg}"
    print(line, flush=True)
    try:
        LOG_PATH.parent.mkdir(parents=True, exist_ok=True)
        with open(LOG_PATH, "a", encoding="utf-8") as f:
            f.write(line + "\n")
    except OSError:
        pass


def load_config():
    if CONFIG_PATH.exists():
        cfg = json.loads(CONFIG_PATH.read_text(encoding="utf-8"))
        merged = dict(DEFAULT_CONFIG)
        merged.update(cfg)
        return merged
    CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
    CONFIG_PATH.write_text(json.dumps(DEFAULT_CONFIG, indent=2) + "\n", encoding="utf-8")
    log(f"Config aangemaakt: {CONFIG_PATH} (volume_name nog leeg)")
    return dict(DEFAULT_CONFIG)


def normalize(text):
    """Normaliseer artiest/titel voor matching: lowercase, accenten weg,
    leestekens weg, featuring-varianten en haakjes-inhoud versoepeld."""
    text = unicodedata.normalize("NFKD", text)
    text = "".join(c for c in text if not unicodedata.combining(c))
    text = text.lower()
    text = re.sub(r"[\{\(\[][^}\)\]]*official[^}\)\]]*[}\)\]]", " ", text)
    text = text.replace("&", " and ")
    text = re.sub(r"\b(feat|ft|featuring)\b.*", "", text)
    text = re.sub(r"[^a-z0-9]+", " ", text)
    return " ".join(text.split())


def track_keys(title, artists):
    """Meerdere sleutels per track: volledige artiestenlijst en alleen
    de eerste artiest (MediaHuman zet soms maar een deel in de naam)."""
    keys = set()
    names = [a for a in artists if a]
    if names:
        keys.add(normalize(" ".join(names) + " " + title))
        keys.add(normalize(names[0] + " " + title))
        # Woordvolgorde-onafhankelijk (bestandsnaam herhaalt soms de artiest
        # achter de titel, bijv. "Artiest - Titel _ Artiest {Official Video}")
        keys.add(" ".join(sorted(set(normalize(names[0] + " " + title).split()))))
    keys.add(normalize(title))
    return keys


def fetch_playlist_tracks(playlist_id, auth_file):
    from ytmusicapi import YTMusic

    yt = YTMusic(str(Path(auth_file).expanduser()))
    data = yt.get_playlist(playlist_id, limit=None) or {}
    tracks = []
    for t in data.get("tracks") or []:
        title = t.get("title") or ""
        artists = [a.get("name", "") for a in (t.get("artists") or [])]
        if title:
            tracks.append((title, artists))
    return tracks


def list_audio_files(folder):
    if not folder.is_dir():
        return []
    out = []
    for p in sorted(folder.iterdir()):
        if not p.is_file() or p.name.startswith("."):
            continue
        if p.name.lower().endswith(SKIP_SUFFIXES):
            continue
        if p.suffix.lower() in AUDIO_EXTS:
            out.append(p)
    return out


def volume_uuid(mount_path):
    try:
        out = subprocess.run(
            ["diskutil", "info", "-plist", str(mount_path)],
            capture_output=True, text=True, timeout=20,
        ).stdout
        m = re.search(r"<key>VolumeUUID</key>\s*<string>([^<]+)</string>", out)
        return m.group(1) if m else ""
    except Exception:
        return ""


def resolve_dest(cfg, args):
    """Bepaal doelmap. Geeft Path of None (alleen loggen)."""
    if args.dest:
        return Path(args.dest).expanduser()
    volumes = sorted(p.name for p in Path("/Volumes").iterdir()) if Path("/Volumes").is_dir() else []
    name = (cfg.get("volume_name") or "").strip()
    if not name:
        log(f"Trigger: volumes aanwezig: {volumes}. volume_name niet geconfigureerd, "
            f"alleen gelogd, niet gesynct. Zet de Shokz-volumenaam in {CONFIG_PATH}.")
        return None
    mount = Path("/Volumes") / name
    if not mount.is_dir():
        log(f"Volume '{name}' niet aanwezig (wel: {volumes}), niets te doen.")
        return None
    want_uuid = (cfg.get("volume_uuid") or "").strip()
    if want_uuid:
        got = volume_uuid(mount)
        if got != want_uuid:
            log(f"Volume '{name}' heeft UUID {got or 'onbekend'}, verwacht {want_uuid}. Niet syncen.")
            return None
    return mount


def sync_playlist(pl, rip_base, dest_root, dry_run, prune_rip, auth_file):
    rip_dir = (Path(pl["source_dir"]).expanduser() if pl.get("source_dir")
               else rip_base / pl["rip_dir"])
    label = pl.get("name") or pl.get("rip_dir") or rip_dir.name
    dest_dir = dest_root / pl["dest_dir"]
    tracks = fetch_playlist_tracks(pl["id"], auth_file)
    keyset = set()
    for title, artists in tracks:
        keyset |= track_keys(title, artists)
    log(f"{label}: playlist {len(tracks)} tracks")

    rip_files = list_audio_files(rip_dir)
    wanted = {}      # bestandsnaam -> bronpad
    unmatched = []
    for f in rip_files:
        stem = f.stem
        if " - " in stem:
            artist, title = stem.split(" - ", 1)
            cands = {normalize(artist + " " + title), normalize(title),
                     " ".join(sorted(set(normalize(artist + " " + title).split())))}
        else:
            cands = {normalize(stem)}
        if cands & keyset:
            wanted[f.name] = f
        else:
            unmatched.append(f)
    log(f"{label}: rip-bestanden {len(rip_files)}, gematcht {len(wanted)}, "
        f"ongematcht/verouderd {len(unmatched)}")
    for f in unmatched[:20]:
        log(f"  ongematcht in rip-map (blijft staan): {f.name}")
    if len(unmatched) > 20:
        log(f"  ... en nog {len(unmatched) - 20} ongematchte rip-bestanden")

    dest_files = {p.name: p for p in list_audio_files(dest_dir)}
    to_add = [name for name in wanted if name not in dest_files]
    to_remove = [name for name in dest_files if name not in wanted]
    # Gewijzigde bestanden (zelfde naam, andere grootte) opnieuw kopiëren.
    to_update = [
        name for name in wanted
        if name in dest_files and dest_files[name].stat().st_size != wanted[name].stat().st_size
    ]
    log(f"{pl['dest_dir']}: toevoegen {len(to_add)}, bijwerken {len(to_update)}, "
        f"verwijderen (niet meer in playlist) {len(to_remove)}")
    for name in to_remove[:20]:
        log(f"  verwijderen van doel: {name}")

    if dry_run:
        log(f"{pl['dest_dir']}: dry-run, niets gewijzigd")
        return {"matched": len(wanted), "rip": len(rip_files), "unmatched": len(unmatched),
                "add": len(to_add), "update": len(to_update), "remove": len(to_remove),
                "bytes_needed": sum(wanted[n].stat().st_size for n in to_add + to_update)}

    dest_dir.mkdir(parents=True, exist_ok=True)
    for name in to_add + to_update:
        # copyfile i.p.v. copy2: geen xattrs, dus geen ._-sidecars op FAT32
        shutil.copyfile(wanted[name], dest_dir / name)
        st = wanted[name].stat()
        os.utime(dest_dir / name, (st.st_atime, st.st_mtime))
    for name in to_remove:
        dest_files[name].unlink()
    # ruim eventuele ._-sidecars op die macOS eerder aanmaakte
    for sidecar in dest_dir.glob("._*"):
        sidecar.unlink()
    if prune_rip:
        for f in unmatched:
            f.unlink()
        log(f"{label}: --prune-rip: {len(unmatched)} verouderde rip-bestanden verwijderd")
    return {"matched": len(wanted), "rip": len(rip_files), "unmatched": len(unmatched),
            "add": len(to_add), "update": len(to_update), "remove": len(to_remove),
            "bytes_needed": 0}


def main():
    ap = argparse.ArgumentParser(description="Shokz-sync")
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--dest", default="")
    ap.add_argument("--prune-rip", action="store_true",
                    help="verwijder ook verouderde bestanden uit de rip-map (standaard uit)")
    ap.add_argument("--trigger", action="store_true", help="aangeroepen door launchd bij mount")
    args = ap.parse_args()

    LOCK_PATH.parent.mkdir(parents=True, exist_ok=True)
    lock_f = open(LOCK_PATH, "w")
    try:
        fcntl.flock(lock_f, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        log("Andere shokz-sync draait al, stop.")
        return 0

    cfg = load_config()
    if args.trigger and cfg.get("paused"):
        log("Auto-sync gepauzeerd (paused=true): trigger doet niets, "
            "volume blijft aangekoppeld.")
        return 0
    dest_root = resolve_dest(cfg, args)
    if dest_root is None:
        return 0
    log(f"Sync naar {dest_root} (dry-run={args.dry_run})")

    rip_base = Path(cfg["rip_base"]).expanduser()

    # Eerst alles doorrekenen (dry) voor de ruimtecheck, dan echt.
    rules = [pl for pl in cfg["playlists"] if pl.get("enabled", True)]
    if len(rules) < len(cfg["playlists"]):
        log(f"{len(cfg['playlists']) - len(rules)} sync-regel(s) uitgeschakeld, overgeslagen.")
    auth_file = cfg.get("auth_file") or DEFAULT_CONFIG["auth_file"]
    plans = []
    total_needed = 0
    for pl in rules:
        stats = sync_playlist(pl, rip_base, dest_root, dry_run=True, prune_rip=False,
                              auth_file=auth_file)
        plans.append((pl, stats))
        total_needed += stats["bytes_needed"]
    if not args.dry_run:
        free = shutil.disk_usage(dest_root).free
        log(f"Ruimte: nodig {total_needed / 1e9:.2f} GB, vrij {free / 1e9:.2f} GB")
        if total_needed > free:
            log("Onvoldoende vrije ruimte op doel, sync afgebroken.")
            return 1
        for pl, _ in plans:
            sync_playlist(pl, rip_base, dest_root, dry_run=False,
                          prune_rip=args.prune_rip or bool(cfg.get("prune_rip")),
                          auth_file=auth_file)
    tot_rip = sum(s["rip"] for _, s in plans)
    tot_match = sum(s["matched"] for _, s in plans)
    log(f"Klaar. Rip-bestanden {tot_rip}, gematcht {tot_match} "
        f"({(100 * tot_match / tot_rip) if tot_rip else 0:.1f}%)")
    # Ontkoppelen na sync (ook als er niets te doen was), zodat het
    # apparaat zo van de draad kan. Niet bij --dest/--dry-run en niet
    # als auto_eject uit staat in de config.
    if not args.dry_run and not args.dest and not cfg.get("auto_eject", True):
        log("Auto-eject staat uit: volume blijft aangekoppeld.")
    if not args.dry_run and not args.dest and cfg.get("auto_eject", True):
        subprocess.run(["sync"], check=False)
        r = subprocess.run(["diskutil", "eject", str(dest_root)],
                           capture_output=True, text=True)
        log(f"Eject {dest_root}: rc={r.returncode} "
            f"{(r.stdout or r.stderr).strip()}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
