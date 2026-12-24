#!/usr/bin/env python3
"""Get the programs that OffSync brings along, for one processor type.

Every download is named in ../deps.json with its exact version and SHA-256; anything else is
refused. libusb and libmtp are built here from their source.

Usage: fetch-deps.py [arm64|x64]     (default: this computer)
Result: ../bin/<arm64|x64>/
"""

import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
import tarfile
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MTP_TOOLS = ["mtp-detect", "mtp-files", "mtp-folders", "mtp-sendfile", "mtp-delfile", "mtp-newfolder"]


def fetch(entry: dict, cache: Path) -> Path:
    target = cache / f"{entry['sha256'][:16]}-{entry['url'].rsplit('/', 1)[1]}"
    if not target.exists():
        print("download", entry["url"])
        part = target.with_suffix(".part")
        request = urllib.request.Request(entry["url"], headers={"User-Agent": "offsync-build"})
        with urllib.request.urlopen(request, timeout=120) as answer, part.open("wb") as out:
            shutil.copyfileobj(answer, out)
        part.rename(target)
    with target.open("rb") as f:
        found = hashlib.file_digest(f, "sha256").hexdigest() if hasattr(hashlib, "file_digest") else (
            hashlib.sha256(f.read()).hexdigest()
        )
    if found != entry["sha256"]:
        target.unlink()
        sys.exit(f"Checksum differs for {entry['url']}: {found}")
    return target


def program(name: str, archive: Path, out: Path) -> None:
    target = out / name
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as z, z.open(name) as src, target.open("wb") as dst:
            shutil.copyfileobj(src, dst)
    else:
        shutil.copyfile(archive, target)
    target.chmod(0o755)


def build(deps: dict, cache: Path, arch: str, system: str, out: Path) -> None:
    """libusb and libmtp, linked into the tools so that nothing has to be installed."""
    work = cache / f"build-{deps['libusb']['version']}-{deps['libmtp']['version']}-{system}-{arch}"
    done = work / "done"
    if not done.exists():
        shutil.rmtree(work, ignore_errors=True)
        work.mkdir(parents=True)
        prefix = work / "prefix"
        env = dict(os.environ)
        options = [f"--prefix={prefix}", "--disable-shared", "--enable-static"]
        libs = f"-L{prefix}/lib -lusb-1.0"
        if system == "macos":
            machine = {"arm64": "arm64", "x64": "x86_64"}[arch]
            flags = f"-arch {machine} -mmacosx-version-min=11.0"
            env.update(CFLAGS=flags, LDFLAGS=flags)
            options.append(f"--host={'aarch64' if arch == 'arm64' else 'x86_64'}-apple-darwin")
            libs += " -framework IOKit -framework CoreFoundation -framework Security"
        else:
            libs += " -lpthread"
        extra = {
            "libusb": ["--disable-udev"] if system == "linux" else [],
            "libmtp": ["--disable-rpath", "--disable-mtpz"],
        }
        for name in ("libusb", "libmtp"):
            with tarfile.open(fetch(deps[name]["source"], cache)) as tar:
                if hasattr(tarfile, "data_filter"):
                    tar.extractall(work, filter="data")
                else:
                    tar.extractall(work)
            source = work / f"{name}-{deps[name]['version']}"
            if name == "libmtp":
                env.update(LIBUSB_CFLAGS=f"-I{prefix}/include/libusb-1.0", LIBUSB_LIBS=libs)
                if system == "linux":
                    options.append(f"--with-udev={work / 'udev'}")
            log = work / f"{name}.log"
            print("build", name, "for", arch)
            with log.open("w") as f:
                for step in (
                    ["./configure", *options, *extra[name]],
                    ["make", f"-j{os.cpu_count() or 2}"],
                    ["make", "install"],
                ):
                    if subprocess.run(step, cwd=source, env=env, stdout=f, stderr=f).returncode:
                        sys.exit(f"{name}: {step[0]} failed, see {log}")
        done.touch()
    for tool in MTP_TOOLS:
        shutil.copy2(work / "prefix" / "bin" / tool, out / tool)


def main() -> None:
    system = {"Darwin": "macos", "Linux": "linux"}[platform.system()]
    here = "arm64" if platform.machine() in ("arm64", "aarch64") else "x64"
    arch = sys.argv[1] if len(sys.argv) > 1 else here
    if arch not in ("arm64", "x64") or (system == "linux" and arch != here):
        sys.exit("Choose arm64 or x64; on Linux only the type of this computer.")
    deps = json.loads((ROOT / "deps.json").read_text())
    # A folder of this user, so that nobody else on the computer can put a file in it.
    cache = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "offsync-build"
    cache.mkdir(parents=True, exist_ok=True)
    out = ROOT / "bin" / arch
    out.mkdir(parents=True, exist_ok=True)
    for name in ("yt-dlp", "deno", "ffmpeg"):
        program(name, fetch(deps[name]["files"][f"{system}-{arch}"], cache), out)
    build(deps, cache, arch, system, out)
    print("ready:", out)


if __name__ == "__main__":
    main()
