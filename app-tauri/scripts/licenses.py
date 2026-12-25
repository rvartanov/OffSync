#!/usr/bin/env python3
"""Put the licence texts of all Rust packages in the app into one file.

Usage: licenses.py OUTPUT [TARGET...]
"""
import json
import subprocess
import sys
from pathlib import Path

NAMES = ("license", "licence", "copying", "notice", "unlicense")


def main() -> None:
    output, targets = Path(sys.argv[1]), sys.argv[2:]
    command = ["cargo", "metadata", "--locked", "--format-version", "1"]
    for target in targets:
        command += ["--filter-platform", target]
    data = json.loads(subprocess.run(command, check=True, capture_output=True).stdout)
    used = {node["id"] for node in data["resolve"]["nodes"]}
    texts: dict[str, list[str]] = {}
    without = []
    for package in data["packages"]:
        if not package["source"] or package["id"] not in used:
            continue
        name = f"{package['name']} {package['version']} ({package['license'] or 'see its files'})"
        folder = Path(package["manifest_path"]).parent
        files = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.lower().startswith(NAMES)]
        for file in files:
            texts.setdefault(file.read_text(errors="replace").strip(), []).append(name)
        if not files:
            without.append(f"{name}: {package['repository'] or 'https://crates.io'}")
    line = "=" * 80
    parts = [f"{line}\n" + "\n".join(sorted(set(names))) + f"\n{line}\n\n{text}\n" for text, names in texts.items()]
    parts.append(f"{line}\nWithout a licence file of their own\n{line}\n\n" + "\n".join(without) + "\n")
    output.write_text("\n".join(parts))
    print(f"Licences of {len(used)} packages in {output}")


if __name__ == "__main__":
    main()
