#!/bin/bash
# Haalt gebundelde sidecars op voor dit platform/architectuur.
# Resultaat: app-tauri/bin/<arch>/{yt-dlp,deno,ffmpeg,mtp-*}
# Versies staan in app-tauri/deps.json; update = pin daar aanpassen.
set -euo pipefail
cd "$(dirname "$0")/.."
OS="$(uname -s)"
ARCH="$(uname -m)"
case "$ARCH" in arm64|aarch64) ARCHDIR=arm64 ;; *) ARCHDIR=x64 ;; esac
BIN="bin/$ARCHDIR"
DEPS="/tmp/offsync-deps-$OS-$ARCHDIR"
mkdir -p "$BIN" "$DEPS"
cd "$DEPS"

fetch() { [ -f "$1" ] || { echo "Download $1"; curl -sL -o "$1" "$2"; }; }

if [ "$OS" = "Darwin" ]; then
  fetch yt-dlp "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp_macos"
  if [ "$ARCHDIR" = "arm64" ]; then
    fetch deno.zip "https://github.com/denoland/deno/releases/download/v2.9.10/deno-aarch64-apple-darwin.zip"
    fetch ffmpeg.zip "https://ffmpeg.martin-riedl.de/redirect/latest/macos/arm64/release/ffmpeg.zip"
  else
    fetch deno.zip "https://github.com/denoland/deno/releases/download/v2.9.10/deno-x86_64-apple-darwin.zip"
    fetch ffmpeg.zip "https://ffmpeg.martin-riedl.de/redirect/latest/macos/amd64/release/ffmpeg.zip"
  fi
else
  if [ "$ARCHDIR" = "arm64" ]; then
    fetch yt-dlp "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp_linux_aarch64"
    fetch deno.zip "https://github.com/denoland/deno/releases/download/v2.9.10/deno-aarch64-unknown-linux-gnu.zip"
    fetch ffmpeg.zip "https://ffmpeg.martin-riedl.de/redirect/latest/linux/arm64/release/ffmpeg.zip"
  else
    fetch yt-dlp "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp_linux"
    fetch deno.zip "https://github.com/denoland/deno/releases/download/v2.9.10/deno-x86_64-unknown-linux-gnu.zip"
    fetch ffmpeg.zip "https://ffmpeg.martin-riedl.de/redirect/latest/linux/amd64/release/ffmpeg.zip"
  fi
fi
fetch libusb.tar.bz2 "https://github.com/libusb/libusb/releases/download/v1.0.29/libusb-1.0.29.tar.bz2"
fetch libmtp.tar.gz "https://downloads.sourceforge.net/project/libmtp/libmtp/1.1.22/libmtp-1.1.22.tar.gz"

cp yt-dlp "$OLDPWD/$BIN/yt-dlp"
[ -f deno ] || unzip -o -q deno.zip
cp deno "$OLDPWD/$BIN/deno"
[ -f ffmpeg ] || unzip -o -q ffmpeg.zip
cp ffmpeg "$OLDPWD/$BIN/ffmpeg"

# libmtp + libusb statisch (Garmin MTP op Mac en Linux)
if [ ! -x "$DEPS/mtp-prefix/bin/mtp-detect" ]; then
  [ -d libusb-1.0.29 ] || tar xf libusb.tar.bz2
  [ -d libmtp-1.1.22 ] || tar xf libmtp.tar.gz
  (cd libusb-1.0.29 && ./configure --prefix="$DEPS/mtp-prefix" \
      --disable-shared --enable-static >/dev/null && make -j4 >/dev/null && make install >/dev/null)
  if [ "$OS" = "Darwin" ]; then
    LIBS="-L$DEPS/mtp-prefix/lib -lusb-1.0 -framework IOKit -framework CoreFoundation -framework Security"
  else
    LIBS="-L$DEPS/mtp-prefix/lib -lusb-1.0 -lpthread"
  fi
  (cd libmtp-1.1.22 && \
    LIBUSB_CFLAGS="-I$DEPS/mtp-prefix/include/libusb-1.0" LIBUSB_LIBS="$LIBS" \
    ./configure --prefix="$DEPS/mtp-prefix" --disable-shared --enable-static \
      --disable-rpath >/dev/null && make -j4 >/dev/null && make install >/dev/null)
fi
for tool in mtp-detect mtp-files mtp-folders mtp-sendfile mtp-delfile mtp-newfolder; do
  cp "$DEPS/mtp-prefix/bin/$tool" "$OLDPWD/$BIN/$tool"
done
chmod +x "$OLDPWD/$BIN/"*
echo "Sidecars klaar in $BIN:"
ls -la "$OLDPWD/$BIN"
"$OLDPWD/$BIN/yt-dlp" --version
