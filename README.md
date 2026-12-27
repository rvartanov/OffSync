<p align="center"><img src="brand/icons/offsync-128.png" width="96" alt=""></p>

# OffSync

[Nederlands](README.nl.md) · [Guide](docs/guide.md) · [Download](https://github.com/rvartanov/OffSync/releases) · [What is new](CHANGELOG.md)

**Your YouTube Music playlists and your podcasts on a player that needs no phone and no internet.** In the swimming pool with a
Shokz OpenSwim, on a run with only your watch, or anywhere with a player that connects as a USB disk. Make a rule once,
such as "this playlist goes to my headphones". After that OffSync keeps the device up to date each time you connect it.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/en/playlists-dark.webp">
    <img src="docs/images/en/playlists.webp" width="760" alt="OffSync with two rules: a playlist for the pool on a Shokz, and one for running on a Garmin watch and the Shokz. Both devices are connected and done.">
  </picture>
</p>

OffSync is a desktop app for macOS and Linux, part of MegaVibe, and not affiliated with YouTube, Google, Apple, Shokz or Garmin.

**Status:** in use with a Shokz OpenSwim Pro and a Garmin watch, other devices were not tried yet.

**Your own responsibility.** OffSync is meant for music that you may keep a copy of, for yourself. The
[terms of YouTube](https://www.youtube.com/t/terms) allow downloading only where YouTube or the holder of the
rights permits it. Whether you may use OffSync for a playlist is up to you to check.

## What it does

- **Music:** follows playlists of YouTube Music, and folders with music of your own.
- **Podcasts:** gets the newest episodes and takes the old ones away.
- **Several devices:** one playlist can go to your headphones and your watch, each with its own quality.
- **No double waiting:** a song goes to the device as soon as it is downloaded. In a hurry, let go halfway; the rest follows next time.
- **Careful:** on a device it removes only what it put there itself.
- **SongShift** (Mac): keeps a playlist the same between YouTube Music and Apple Music.

## Which devices work

A device needs a memory of its own for music, and has to connect to the computer in one of two ways:

| | USB disk | MTP |
|---|---|---|
| **How you recognise it** | It appears as a disk, such as `SWIM PRO` | It does not appear as a disk on a Mac |
| **Examples** | Shokz OpenSwim and OpenSwim Pro, MP3 players and other headphones with a memory | Garmin watches that play music |
| **Where the music goes** | A folder for each playlist | The music folder of the watch, with a playlist that you choose on the watch |
| **When it is done** | OffSync ejects it by itself | It can go off the cable |

**Swimming.** Bluetooth hardly works under water, so your phone cannot help you there. Headphones such as the Shokz OpenSwim play from
their own memory, and OffSync fills that. On an OpenSwim Pro, choose MP3 mode before you start.

**M4A or MP3.** OffSync writes songs as M4A (AAC). Not every player plays that kind. Then choose the file type MP3 at the device, and OffSync makes MP3 files while it copies.

| Device | Does it fit? |
|---|---|
| Shokz OpenSwim Pro | Yes, in use with OffSync. Shokz [lists M4A](https://shokz.com/pages/openswimpro-support). |
| Shokz OpenSwim (the first one) | Not tried. It connects as a disk; Shokz [lists AAC](https://uk.shokz.com/pages/openswim-faq) but does not name M4A. When it does not play a song, choose MP3 at the device. |
| Garmin watch with music | Yes, in use with OffSync. Set its USB mode to MTP. |
| Other MP3 players and headphones with a USB disk | Yes, with M4A or MP3. Not tried one by one. |
| Other watches with offline music | Not tried. It can work when the watch connects as a disk, or over MTP with a folder "Music". [Suunto](https://www.suunto.com/Support/Product-support/suunto_run/suunto_run/widgets/media-player/) lists AAC but does not name M4A. |
| Players that play only MP3, such as watches of [COROS](https://support.coros.com/hc/en-us/articles/4406180772244-Playing-Music-from-Your-COROS-Watch) and some of [Amazfit](https://support.amazfit.com/us/amazfit_stratos/docs/EFfodXOgAodQC9xfqQ4cTAGFnOb) | Not tried. Choose the file type MP3 at the device. The watch or player has to connect as a disk, or over MTP with a folder "Music". |
| Headphones with only Bluetooth, such as Shokz OpenRun | No. They have no memory for music. |

[More about devices](docs/guide.md#devices)

## Install

**macOS 11 or later:** download `OffSync.dmg` from
[Releases](https://github.com/rvartanov/OffSync/releases), open it and drag OffSync to your
Applications folder. OffSync has no developer certificate of Apple, so macOS stops it the first time.
Open System Settings, Privacy & Security, and choose "Open Anyway" there. After a new version, macOS can ask
once whether OffSync may use the keychain; enter the password of your Mac and choose "Always Allow".

**Linux:** build it yourself (see [Build](#build)).

## First steps

### 1. Sign in at YouTube

Under **Playlists**, choose "Sign in". A separate YouTube window opens. OffSync keeps the sign-in in the keychain of the
computer, so that you do not have to sign in each time. macOS can ask for your password then; choose "Always Allow",
because with "Allow" the question comes back at each start. OffSync does not see that password. Does Google refuse the window? Then
use Settings, "Take over the sign-in from Chrome". For podcasts you do not have to sign in.

### 2. Pair your headphones, player or watch

Connect it with the cable and open **Settings, Devices**. Choose "Pair as player" for a USB disk, or "Pair as watch" for a Garmin.
Give it a name of your own, such as "Swimming". From then on it syncs when you connect it; for a watch you switch that on yourself.

<p align="center"><img src="docs/images/en/player.webp" width="760" alt="Settings, Devices: a Shokz as a USB player, with its own name, bitrate, room and the button Eject"></p>

A Garmin watch shows its music only over MTP. On the watch, set the USB mode to MTP (Settings, System, sometimes under Advanced), and
close Garmin Express.

<p align="center"><img src="docs/images/en/watch.webp" width="760" alt="Settings, Devices: a Garmin watch, with the button Disconnect"></p>

### 3. Make a rule

Under **Playlists**, choose "Make a rule". Choose a playlist, or a folder with music of your own, and the devices it goes to. OffSync says before you save
whether it fits. Without a device the music stays on the computer only.

<p align="center"><img src="docs/images/en/rule.webp" width="760" alt="Making a rule: a playlist is chosen, with two devices, and OffSync says how much room is left on each"></p>

### 4. Download and sync

Choose **Download**, and then **Sync now**. While OffSync is open it does this by itself after that, every 5 minutes. **Queue** shows
what is busy and what waits. When it says "Done" at your device, everything is on it.

<p align="center"><img src="docs/images/en/queue.webp" width="760" alt="The queue: songs and an episode are downloading, while a song goes to the Shokz"></p>

### Podcasts

Under **Podcasts**, choose "Add podcast", search by name, and choose how many episodes to keep. They go along in the same sync as your music.

<p align="center"><img src="docs/images/en/podcasts.webp" width="760" alt="Two podcasts with their episodes, on a Shokz and a Garmin watch"></p>

### SongShift: between YouTube Music and Apple Music

On a Mac, SongShift keeps a playlist of one service the same on the other. What it cannot find is in the rule, with a way out.

<p align="center"><img src="docs/images/en/songshift.webp" width="760" alt="SongShift with two rules; one song was not found, and OffSync offers a live version"></p>

**Read on** in the [guide](docs/guide.md): [devices](docs/guide.md#devices), [playlists](docs/guide.md#playlists-and-folders),
[podcasts](docs/guide.md#podcasts), [syncing](docs/guide.md#syncing), [SongShift](docs/guide.md#between-apple-music-and-youtube-music),
[what OffSync removes](docs/guide.md#what-it-removes-and-what-it-leaves-alone) and [updates](docs/guide.md#updates). Short answers are in the app under Settings,
Frequently asked questions.

## Build

Needed: [Rust](https://rustup.rs) and Python 3; on macOS the Xcode Command Line Tools; on Linux a C
compiler, `make`, and the development packages of WebKitGTK 4.1, librsvg and D-Bus. The icon in the
system tray needs `libayatana-appindicator3` when OffSync runs; without it everything else works.

```bash
app-tauri/scripts/make-signing-key.sh                 # macOS, once: a fixed signature; the keychain still asks once for each new version
app-tauri/scripts/build-local.sh --native --install   # macOS: for this Mac, into ~/Applications
app-tauri/scripts/build-local.sh                      # macOS: app and dmg for every Mac; Linux: dist/offsync
```

An app that is already in `~/Applications` moves to the Trash first. The build downloads yt-dlp,
deno and ffmpeg and the source of libusb and libmtp, each at the exact version and checksum in
`app-tauri/deps.json`. The app is signed for the Mac that built it only.

## Development

[AGENTS.md](AGENTS.md) holds the working rules and all checks, [CHANGELOG.md](CHANGELOG.md) what
changed. Ideas and problems are welcome as an issue. Report a security problem as [SECURITY.md](SECURITY.md) says. Artwork and icons:
[brand/](brand/README.md).

The pictures here show the real page of the app with made-up playlists, songs and podcasts. `app-tauri/ui-tests/screenshots.js` makes them again.

## Licence

[MIT](LICENSE). The programs that OffSync brings along have their own licences:
[THIRD-PARTY.md](THIRD-PARTY.md).
