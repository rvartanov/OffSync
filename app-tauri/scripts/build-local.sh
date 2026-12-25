#!/bin/bash
# Build OffSync on this computer.
#   macOS: dist/OffSync.app and dist/OffSync.dmg, for Apple and Intel processors
#   Linux: dist/offsync/ with the program and what it brings along
# Usage: app-tauri/scripts/build-local.sh [--native] [--install]
#   --native   macOS: only for the processor of this Mac, which is quicker
#   --install  macOS: also put the app in ~/Applications; the one there moves to the Trash
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# `tauri/custom-protocol`, below, is what makes it a real build for Tauri, not one for development.
# Without this the program names the folders, and so the user, of the computer that built it.
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=/build"
native= install=
for option in "$@"; do
  case "$option" in
    --native) native=1 ;;
    --install) install=1 ;;
    *) echo "Unknown option: $option" >&2; exit 2 ;;
  esac
done
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

if [ "$(uname -s)" != Darwin ]; then
  python3 scripts/fetch-deps.py
  cargo build --release --locked --features tauri/custom-protocol -p offsync
  rm -rf dist/offsync
  mkdir -p dist/offsync
  cp target/release/offsync dist/offsync/
  cp -R bin dist/offsync/bin
  echo "Built: dist/offsync"
  exit 0
fi

case "$(uname -m)" in arm64) archs="arm64 x64" ;; *) archs="x64 arm64" ;; esac
[ -z "$native" ] || archs=${archs%% *}
programs=()
for arch in $archs; do
  case "$arch" in arm64) target=aarch64-apple-darwin ;; *) target=x86_64-apple-darwin ;; esac
  python3 scripts/fetch-deps.py "$arch"
  rustup target add "$target"
  cargo build --release --locked --features tauri/custom-protocol -p offsync --target "$target"
  programs+=("target/$target/release/offsync")
done

app=dist/OffSync.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/bin"
lipo -create "${programs[@]}" -output "$app/Contents/MacOS/OffSync"
for arch in $archs; do cp -R "bin/$arch" "$app/Contents/Resources/bin/$arch"; done
mkdir "$app/Contents/Resources/licenses" "$work/icon.iconset"
cp ../LICENSE ../THIRD-PARTY.md ../licenses/*.txt "$app/Contents/Resources/licenses/"
targets=()
for arch in $archs; do case "$arch" in arm64) targets+=(aarch64-apple-darwin) ;; *) targets+=(x86_64-apple-darwin) ;; esac; done
python3 scripts/licenses.py "$app/Contents/Resources/licenses/rust-packages.txt" "${targets[@]}"
for size in 16 32 128 256 512; do
  sips -z $size $size ../brand/icons/offsync-1024.png --out "$work/icon.iconset/icon_${size}x${size}.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) ../brand/icons/offsync-1024.png --out "$work/icon.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$work/icon.iconset" -o "$app/Contents/Resources/AppIcon.icns"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>OffSync</string>
<key>CFBundleDisplayName</key><string>OffSync</string>
<key>CFBundleIdentifier</key><string>nl.megavibe.offsync</string>
<key>CFBundleVersion</key><string>${version%%-*}</string>
<key>CFBundleShortVersionString</key><string>${version%%-*}</string>
<key>OffSyncVersion</key><string>${version}</string>
<key>CFBundleExecutable</key><string>OffSync</string>
<key>CFBundleIconFile</key><string>AppIcon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSAppleEventsUsageDescription</key><string>OffSync uses the Music app to keep your playlists the same between Apple Music and YouTube Music.</string>
</dict></plist>
PLIST
# Signed for this Mac only; there is no Apple developer certificate.
for arch in $archs; do
  for program in "$app/Contents/Resources/bin/$arch"/*; do
    # The downloader brings a signed Python along, which a new signature would break.
    [ "$(basename "$program")" = yt-dlp ] || codesign --force --sign - "$program"
  done
done
# With a certificate of your own (make-signing-key.sh) the signature stays the same for each build. The
# keychain still asks once for each: without a developer account it also remembers the exact build.
signing=${OFFSYNC_SIGNING:-$HOME/.config/offsync-signing}
if [ -e "$signing/identity" ]; then
  security unlock-keychain -p "$(cat "$signing/password")" "$signing/signing.keychain-db"
  codesign --force --keychain "$signing/signing.keychain-db" --sign "$(cat "$signing/identity")" "$app"
  security lock-keychain "$signing/signing.keychain-db"
else
  codesign --force --sign - "$app"
fi
hdiutil create -volname OffSync -srcfolder "$app" -ov -format UDZO dist/OffSync.dmg >/dev/null
echo "Built: $app ($version) and dist/OffSync.dmg"

if [ -n "$install" ]; then
  mkdir -p "$HOME/Applications"
  if [ -e "$HOME/Applications/OffSync.app" ]; then
    mv "$HOME/Applications/OffSync.app" "$HOME/.Trash/OffSync $(date +%Y-%m-%d-%H%M%S).app"
  fi
  cp -R "$app" "$HOME/Applications/OffSync.app"
  echo "Installed: $HOME/Applications/OffSync.app"
fi
