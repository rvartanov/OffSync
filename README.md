# OffSync

[Nederlands](README.nl.md)

OffSync downloads playlists from YouTube Music and puts them on an offline player: a USB headset
(such as a Shokz) or a Garmin watch that plays music. It is a desktop app for macOS and Linux, part
of MegaVibe, and not affiliated with YouTube or Google.

**Status:** in development. There is no release yet; build it yourself (see below).

## Use

1. **Sign in** (Playlists): a separate YouTube window opens. The sign-in goes to the keychain of the
   computer. macOS can ask whether OffSync may use the keychain; choose "Always allow". Does Google
   refuse the window? Then use Settings, "Take over the sign-in from Chrome".
2. **Choose playlists**: fetch them, tick the ones you want, and choose player, watch or both. Under
   "Folders and bitrate" each playlist can have its own folders and bitrate.
3. **Pair the device** (Devices): connect it and choose "Pair as player" or "Pair as watch". OffSync
   only writes to a paired device, recognised by its own number.
4. **Download**, then **Preview** to see what a sync would add and remove, then **Sync now**.

After that:

- A paired USB player syncs by itself when you connect it while OffSync is open, and is ejected
  afterwards. Both can be switched off. A watch syncs with "Sync now".
- New tracks are downloaded once a day while OffSync is open. This can be switched off.
- Close Garmin Express before you sync a watch: only one program can use it at a time.

## What it removes, and what it leaves alone

- On a device, OffSync removes or replaces only music that it put there itself. Other music stays,
  also when it has the name of a track; that track is then not copied, and OffSync says so.
- At the first sync to a folder there is no list yet of what OffSync put there. Then a file counts as
  its own when a file of the same name is in the download folder. Look at the preview first.
- Nothing is removed when a playlist cannot be read completely, or was never downloaded to this
  folder. A track that is still in the playlist stays, also when its download is gone.
- On the computer everything stays, unless "Remove downloads of tracks that left a playlist" is on.
  Then OffSync removes only files that it downloaded itself, not music that was already in the folder
  or that an earlier version downloaded.
- When a playlist does not fit, nothing changes on the device and OffSync says how much is missing.

## Where things are

| What | macOS | Linux |
|---|---|---|
| Music | `~/Music/OffSync` (Settings) | the same |
| Settings (`config.json`) | `~/Library/Application Support/OffSync` | `~/.local/share/offsync` |
| Log | `~/Library/Logs/offsync.log` | `~/.local/share/offsync/offsync.log` |
| Sign-in | Keychain, `nl.megavibe.offsync` | the keyring of the desktop |

Settings of the older sync script (`~/.config/shokz-sync/config.json`) are read once and never
changed. Do not use that script and OffSync at the same time.

## Build

Needed: [Rust](https://rustup.rs) and Python 3; on macOS the Xcode Command Line Tools; on Linux a C
compiler, `make`, and the development packages of WebKitGTK 4.1, librsvg and D-Bus.

```bash
app-tauri/scripts/build-local.sh --native --install   # macOS: for this Mac, into ~/Applications
app-tauri/scripts/build-local.sh                      # macOS: app and dmg for every Mac; Linux: dist/offsync
```

An app that is already in `~/Applications` moves to the Trash first. The build downloads yt-dlp,
deno and ffmpeg and the source of libusb and libmtp, each at the exact version and checksum in
`app-tauri/deps.json`. The app is signed for the Mac that built it only.

## Updates

"Check for updates" in Settings renews the downloader (yt-dlp), because YouTube changes often, and
says whether there is a newer OffSync. The other programs are renewed with OffSync itself.

## Development

[AGENTS.md](AGENTS.md) holds the working rules and all checks, [CHANGELOG.md](CHANGELOG.md) what
changed. Report a security problem as [SECURITY.md](SECURITY.md) says. Artwork and icons:
[brand/](brand/README.md).
