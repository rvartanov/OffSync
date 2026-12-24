import importlib.util
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def load(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / f"{name}.py")
    mod = importlib.util.module_from_spec(spec)
    sys.modules[name] = mod
    spec.loader.exec_module(mod)
    return mod


def test_parse_playlist_id():
    ui = load("interface")
    assert ui.parse_playlist_id(
        "https://music.youtube.com/playlist?list=PLabc123_-XYZ") == "PLabc123_-XYZ"
    assert ui.parse_playlist_id("PLabc123_-XYZ") == "PLabc123_-XYZ"
    assert ui.parse_playlist_id("geen id") == ""


def test_catalogs_same_keys():
    nl = json.loads((ROOT / "i18n/nl.json").read_text())
    en = json.loads((ROOT / "i18n/en.json").read_text())
    assert set(nl) == set(en)


def test_defaults():
    sync = load("shokz-sync")
    assert sync.DEFAULT_CONFIG["auto_eject"] is True
    assert sync.DEFAULT_CONFIG["paused"] is False
    assert sync.DEFAULT_CONFIG["prune_rip"] is False


def test_normalize():
    sync = load("shokz-sync")
    assert sync.normalize("Beyoncé – Halo (Official Video)") == "beyonce halo"
