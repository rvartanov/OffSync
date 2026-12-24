#!/usr/bin/env python3
"""Shokz-sync interface: lokale webpagina om sync-regels en schakelaars
te beheren. Alleen localhost, geen buitenverkeer.

Start: python3 interface.py [--port 8766]
Config: ~/.config/shokz-sync/config.json (zelfde als shokz-sync.py).
"""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlparse, parse_qs

HOME = Path.home()
ROOT = Path(__file__).resolve().parent
CONFIG_PATH = Path(os.environ.get(
    "SHOKZ_SYNC_CONFIG", HOME / ".config" / "shokz-sync" / "config.json"))
LOG_PATH = HOME / "Library" / "Logs" / "shokz-sync.log"
SCRIPT = Path(os.environ.get("SHOKZ_SYNC_SCRIPT", ROOT / "shokz-sync.py"))
PYTHON = os.environ.get("SHOKZ_SYNC_PYTHON", sys.executable)

DEFAULTS = {
    "volume_name": "", "volume_uuid": "", "rip_base": "~/Music/ShokzAutoSync",
    "auto_eject": True, "paused": False, "prune_rip": False,
    "auth_file": "~/.local/share/applemusic-ytsync/browser.json",
    "playlists": [],
}
TOGGLES = ("auto_eject", "paused", "prune_rip")


def load_config():
    cfg = dict(DEFAULTS)
    if CONFIG_PATH.exists():
        cfg.update(json.loads(CONFIG_PATH.read_text(encoding="utf-8")))
    return cfg


def save_config(cfg):
    CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
    tmp = CONFIG_PATH.with_suffix(".json.tmp")
    tmp.write_text(json.dumps(cfg, indent=2, ensure_ascii=False) + "\n",
                   encoding="utf-8")
    tmp.replace(CONFIG_PATH)


def parse_playlist_id(value):
    """Haal een playlist-ID uit een URL of geef de waarde zelf terug."""
    value = (value or "").strip()
    m = re.search(r"[?&]list=([A-Za-z0-9_-]+)", value)
    if m:
        return m.group(1)
    if re.fullmatch(r"[A-Za-z0-9_-]{10,}", value):
        return value
    return ""


def volume_status(cfg):
    name = (cfg.get("volume_name") or "").strip()
    mount = Path("/Volumes") / name if name else None
    present = bool(mount and mount.is_dir())
    free = total = None
    if present:
        usage = shutil.disk_usage(mount)
        free, total = usage.free, usage.total
    return {"name": name, "uuid": cfg.get("volume_uuid", ""),
            "present": present, "free_bytes": free, "total_bytes": total}


def rip_subdirs(cfg):
    base = Path(cfg.get("rip_base") or DEFAULTS["rip_base"]).expanduser()
    if not base.is_dir():
        return []
    out = []
    for p in sorted(base.iterdir()):
        if p.is_dir() and not p.name.startswith("."):
            out.append({"name": p.name, "path": str(p),
                        "files": sum(1 for f in p.iterdir() if f.is_file())})
    return out


def log_tail(lines=40):
    if not LOG_PATH.exists():
        return []
    return LOG_PATH.read_text(encoding="utf-8", errors="replace").splitlines()[-lines:]


def yt_playlists(cfg):
    from ytmusicapi import YTMusic
    yt = YTMusic(str(Path(cfg["auth_file"]).expanduser()))
    out = []
    for p in yt.get_library_playlists(limit=100) or []:
        if p.get("playlistId"):
            out.append({"id": p["playlistId"], "title": p.get("title", ""),
                        "count": p.get("count")})
    return out


def run_sync(dry_run):
    cmd = [PYTHON, str(SCRIPT)] + (["--dry-run"] if dry_run else [])
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=3600)
        return {"rc": r.returncode,
                "output": (r.stdout + r.stderr).strip().splitlines()[-60:]}
    except subprocess.TimeoutExpired:
        return {"rc": -1, "output": ["Sync duurde te lang en is gestopt."]}


def clean_rule(rule):
    return {
        "name": str(rule.get("name", "")).strip(),
        "id": parse_playlist_id(str(rule.get("id", ""))),
        "rip_dir": str(rule.get("rip_dir", "")).strip(),
        "source_dir": str(rule.get("source_dir", "")).strip(),
        "dest_dir": str(rule.get("dest_dir", "")).strip(),
        "enabled": bool(rule.get("enabled", True)),
    }


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def _send(self, code, body, ctype="application/json"):
        data = body if isinstance(body, bytes) else body.encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def _json(self, obj, code=200):
        self._send(code, json.dumps(obj, ensure_ascii=False))

    def _local(self):
        host = (self.headers.get("Host") or "").split(":")[0]
        return host in ("localhost", "127.0.0.1", "::1")

    def do_GET(self):
        if not self._local():
            return self._json({"error": "alleen localhost"}, 403)
        path = urlparse(self.path).path
        if path == "/":
            return self._send(200, (ROOT / "static" / "index.html").read_bytes(),
                              "text/html; charset=utf-8")
        if path == "/api/state":
            cfg = load_config()
            return self._json({"config": cfg, "volume": volume_status(cfg),
                               "rip_subdirs": rip_subdirs(cfg),
                               "log": log_tail()})
        if path == "/api/yt-playlists":
            try:
                return self._json({"playlists": yt_playlists(load_config())})
            except Exception as e:  # auth/netwerk: eerlijk melden
                return self._json({"error": str(e)}, 502)
        if path.startswith(("/static/", "/i18n/", "/brand/")):
            f = (ROOT / path.lstrip("/")).resolve()
            if ROOT in f.parents and f.is_file():
                types = {".css": "text/css", ".js": "text/javascript",
                         ".json": "application/json", ".svg": "image/svg+xml",
                         ".png": "image/png", ".ico": "image/x-icon",
                         ".webmanifest": "application/manifest+json"}
                return self._send(200, f.read_bytes(),
                                  types.get(f.suffix, "application/octet-stream"))
        return self._json({"error": "niet gevonden"}, 404)

    def do_POST(self):
        if not self._local():
            return self._json({"error": "alleen localhost"}, 403)
        path = urlparse(self.path).path
        try:
            body = json.loads(self.rfile.read(
                int(self.headers.get("Content-Length") or 0)) or b"{}")
        except json.JSONDecodeError:
            return self._json({"error": "ongeldige JSON"}, 400)
        cfg = load_config()
        if path == "/api/toggle":
            key = body.get("key")
            if key not in TOGGLES:
                return self._json({"error": "onbekende schakelaar"}, 400)
            cfg[key] = bool(body.get("value"))
            save_config(cfg)
            return self._json({"ok": True, "config": cfg})
        if path == "/api/config":
            rules = [clean_rule(r) for r in body.get("playlists", [])]
            bad = [r for r in rules if not r["id"] or not r["dest_dir"]
                   or not (r["rip_dir"] or r["source_dir"])]
            if bad:
                return self._json(
                    {"error": "Elke regel heeft een playlist, bronmap en "
                              "doelmap nodig."}, 400)
            cfg["playlists"] = rules
            for key in ("volume_name", "volume_uuid", "rip_base"):
                if key in body:
                    cfg[key] = str(body[key]).strip()
            save_config(cfg)
            return self._json({"ok": True, "config": cfg})
        if path == "/api/sync":
            return self._json(run_sync(bool(body.get("dry_run"))))
        return self._json({"error": "niet gevonden"}, 404)


def main():
    ap = argparse.ArgumentParser(description="Shokz-sync interface")
    ap.add_argument("--port", type=int, default=8766)
    args = ap.parse_args()
    server = ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    print(f"Shokz-sync interface: http://localhost:{args.port}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
