#!/bin/bash
# Lokale build van OffSync, zonder GitHub Actions.
# macOS: universal .app (arm64 + x64) + .dmg in dist/
# Linux: .deb en AppImage via cargo-tauri als die er is, anders binary in dist/
# Gebruik: bash app-tauri/scripts/build-local.sh [--install]
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
START=$(date +%s)

bash scripts/fetch-deps.sh
python3 scripts/make-icons.py 2>/dev/null || echo "make-icons overgeslagen (Pillow ontbreekt)"

if [ "$(uname -s)" = "Darwin" ]; then
  rustup target add aarch64-apple-darwin x86_64-apple-darwin >/dev/null 2>&1 || true
  # x64-sidecars voor universal
  if [ ! -x bin/x64/yt-dlp ]; then
    mkdir -p bin/x64 /tmp/offsync-x64
    cd /tmp/offsync-x64
    curl -sL -o yt-dlp https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp_macos
    curl -sL -o deno.zip https://github.com/denoland/deno/releases/download/v2.9.10/deno-x86_64-apple-darwin.zip
    unzip -o -q deno.zip
    curl -sL -o ffmpeg.zip "https://ffmpeg.martin-riedl.de/redirect/latest/macos/amd64/release/ffmpeg.zip"
    unzip -o -q ffmpeg.zip
    cp yt-dlp deno ffmpeg "$OLDPWD/bin/x64/"
    # MTP-tools x64: statisch bouwen met -arch x86_64
    export CFLAGS="-arch x86_64" LDFLAGS="-arch x86_64"
    [ -d libusb-1.0.29 ] || { curl -sL -o libusb.tar.bz2 https://github.com/libusb/libusb/releases/download/v1.0.29/libusb-1.0.29.tar.bz2; tar xf libusb.tar.bz2; }
    [ -d libmtp-1.1.22 ] || { curl -sL -o libmtp.tar.gz https://downloads.sourceforge.net/project/libmtp/libmtp/1.1.22/libmtp-1.1.22.tar.gz; tar xf libmtp.tar.gz; }
    (cd libusb-1.0.29 && ./configure --host=x86_64-apple-darwin --prefix=/tmp/offsync-x64/mtp-prefix \
        --disable-shared --enable-static >/dev/null && make -j4 >/dev/null && make install >/dev/null)
    (cd libmtp-1.1.22 && LIBUSB_CFLAGS="-I/tmp/offsync-x64/mtp-prefix/include/libusb-1.0" \
        LIBUSB_LIBS="-L/tmp/offsync-x64/mtp-prefix/lib -lusb-1.0 -framework IOKit -framework CoreFoundation -framework Security" \
        ./configure --host=x86_64-apple-darwin --prefix=/tmp/offsync-x64/mtp-prefix \
        --disable-shared --enable-static --disable-rpath >/dev/null && make -j4 >/dev/null && make install >/dev/null)
    for tool in mtp-detect mtp-files mtp-folders mtp-sendfile mtp-delfile mtp-newfolder; do
      cp "/tmp/offsync-x64/mtp-prefix/bin/$tool" "$OLDPWD/bin/x64/$tool"
    done
    cd "$OLDPWD"
    chmod +x bin/x64/*
  fi
  (cd src-tauri && cargo build --release --target aarch64-apple-darwin \
                 && cargo build --release --target x86_64-apple-darwin)
  mkdir -p dist
  APP="dist/OffSync.app"
  rm -rf "$APP"
  mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/bin"
  lipo -create \
    src-tauri/target/aarch64-apple-darwin/release/offsync \
    src-tauri/target/x86_64-apple-darwin/release/offsync \
    -output "$APP/Contents/MacOS/OffSync"
  cp -R bin/* "$APP/Contents/Resources/bin/"
  cp deps.json "$APP/Contents/Resources/deps.json"
  ICONSET=/tmp/offsync.iconset; rm -rf "$ICONSET"; mkdir -p "$ICONSET"
  for size in 16 32 128 256 512; do
    sips -z $size $size ../brand/icons/offsync-1024.png \
      --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
    sips -z $((size*2)) $((size*2)) ../brand/icons/offsync-1024.png \
      --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
  done
  iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"
  cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>OffSync</string>
<key>CFBundleDisplayName</key><string>OffSync</string>
<key>CFBundleIdentifier</key><string>nl.megavibe.offsync</string>
<key>CFBundleVersion</key><string>1.0.0</string>
<key>CFBundleShortVersionString</key><string>1.0.0</string>
<key>CFBundleExecutable</key><string>OffSync</string>
<key>CFBundleIconFile</key><string>AppIcon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
  codesign --force --deep --sign - "$APP"
  hdiutil create -volname OffSync -srcfolder "$APP" -ov -format UDZO \
    dist/OffSync.dmg >/dev/null
  echo "Gebouwd: $APP en dist/OffSync.dmg"
  lipo -archs "$APP/Contents/MacOS/OffSync"
  if [ "${1:-}" = "--install" ]; then
    mkdir -p "$HOME/Applications"
    rm -rf "$HOME/Applications/OffSync.app"
    cp -R "$APP" "$HOME/Applications/OffSync.app"
    echo "Geïnstalleerd: $HOME/Applications/OffSync.app"
  fi
else
  (cd src-tauri && cargo build --release)
  mkdir -p dist
  cp src-tauri/target/release/offsync dist/
  cp -R bin dist/
  echo "Gebouwd: dist/offsync (Linux; deb/AppImage via cargo tauri build)"
fi
echo "Buildtijd: $(( $(date +%s) - START ))s op $(hostname)"
