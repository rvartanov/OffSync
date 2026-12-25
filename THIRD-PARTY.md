# Programs and libraries of others

The code of OffSync itself has the [MIT licence](LICENSE). The app for macOS brings programs of others
along. They are separate programs that OffSync starts; each keeps its own licence. The exact versions,
addresses and checksums are in [app-tauri/deps.json](app-tauri/deps.json).

| Program | Licence | Source |
|---|---|---|
| yt-dlp | [Unlicense](https://github.com/yt-dlp/yt-dlp/blob/master/LICENSE); the program as released holds other code and is [GPL 3.0 or later](licenses/GPL-3.0.txt) as a whole | [yt-dlp](https://github.com/yt-dlp/yt-dlp), with the [licences of its parts](https://github.com/yt-dlp/yt-dlp/blob/master/THIRD_PARTY_LICENSES.txt) |
| ffmpeg | [GPL 3.0 or later](licenses/GPL-3.0.txt) for this build | [ffmpeg.org](https://ffmpeg.org/download.html), built by [Martin Riedl](https://ffmpeg.martin-riedl.de) |
| deno | [MIT](https://github.com/denoland/deno/blob/main/LICENSE.md) | [deno](https://github.com/denoland/deno) |
| libmtp and its tools | [LGPL 2.1 or later](licenses/LGPL-2.1.txt) | [libmtp](https://libmtp.sourceforge.net) |
| libusb | [LGPL 2.1 or later](licenses/LGPL-2.1.txt) | [libusb](https://libusb.info) |

The symbols on the page are from [Lucide](https://lucide.dev), with the [ISC licence](licenses/ISC-lucide.txt).

libmtp and libusb are built from their source, without changes, by `app-tauri/scripts/fetch-deps.py`. Change
the version there to build the tools with another one.

The Rust packages in OffSync are listed in `app-tauri/Cargo.lock`. `app-tauri/scripts/licenses.py` puts
their licence texts together; the app for macOS has them in `Contents/Resources/licenses`.

**Linux:** the ffmpeg that the build downloads there says of itself that it may not be redistributed. You
can build and use OffSync with it on your own computer, but do not pass that build on. That is why there
is no ready-made download for Linux.
