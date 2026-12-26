# OffSync

[Nederlands](README.nl.md)

OffSync downloads playlists from YouTube Music and episodes of podcasts, and puts them on an offline player: a USB headset
(such as a Shokz) or a Garmin watch that plays music. It is a desktop app for macOS and Linux, part
of MegaVibe, and not affiliated with YouTube or Google.

**Status:** beta. It works with the devices named above, but expect rough edges.

**Your own responsibility.** OffSync is meant for music that you may keep a copy of, for yourself. The
[terms of YouTube](https://www.youtube.com/t/terms) allow downloading only where YouTube or the holder of the
rights permits it. Whether you may use OffSync for a playlist is up to you to check.

## Install

**macOS 11 or later:** download `OffSync.dmg` from
[Releases](https://github.com/rvartanov/OffSync/releases), open it and drag OffSync to your
Applications folder. OffSync has no developer certificate of Apple, so macOS stops it the first time.
Open System Settings, Privacy & Security, and choose "Open Anyway" there. After a new version, macOS can ask
once whether OffSync may use the keychain; enter the password of your Mac and choose "Always Allow".

**Linux:** build it yourself (see [Build](#build)).

## Use

1. **Sign in** (Playlists): a separate YouTube window opens. The sign-in goes to the keychain of
   the computer. So you do not have to sign in each time. macOS can ask for your password then;
   choose "Always Allow", because with "Allow" the question comes back at each start. OffSync does
   not see that password. Does Google refuse the window? Then use Settings, "Take over the sign-in
   from Chrome".
2. **Pair the device** (Settings, Devices): connect it and choose "Pair as player" or "Pair as watch". OffSync
   only writes to a paired device, recognised by its own number. On a Mac, only external and removable
   disks count, never a volume of macOS itself. Each device has its own bitrate, and
   switches for "Sync when connected" and, for a player, "Eject after the sync".
3. **Make a rule** (Playlists): choose a playlist and, if you like, one or more devices.
   Without a device OffSync keeps the playlist up to date in its folder on the computer.
   Instead of a playlist you can choose a folder of your own, which then goes to those devices. Music in
   the folders below it goes along. A folder below it that is on another disk
   does not go along; make a rule of its own for that one. OffSync only reads that folder and changes nothing in it.
   OffSync estimates the size and says whether it fits before you save. The folders get the name of the
   playlist; the folder for all downloads is in Settings. On the computer the podcasts are together there in the folder
   "Podcasts", each in its own folder. What an earlier version put elsewhere moves there by itself.
4. **Download**, then **Sync now**.

**Podcasts** (their own tab): choose "Add podcast" and search by name, or paste an RSS address or a link of Apple
Podcasts. Choose how many episodes to keep, from only the latest up to 20, and the devices. You do not have to
sign in for this. OffSync searches the open list of Apple Podcasts; what is only on Spotify is not in it and cannot be
followed. You follow a podcast on YouTube as a playlist. Open "Episodes" at a podcast to see which are downloaded and what did not work;
"Show notes" opens the page of the episode in your browser.

After that:

- While OffSync is open it looks at the playlists every 5 minutes, downloads new tracks and brings
  connected devices up to date. In Settings, Syncing, you choose how often, or switch it off.
- A paired USB player syncs when you connect it, and is ejected afterwards. For a watch, syncing when
  connected is off until you switch it on.
- A song goes to the device as soon as it is downloaded, while the rest is still coming in. Of a podcast the episodes go
  there once they are all in. The player stays connected until everything is on it, and then it is ejected.
- In a hurry? Choose "Eject", or "Disconnect" for a watch. What is on the device already can be played, and the rest follows
  the next time you connect it.
- Music and podcasts each have their own queue, also when they go to a device; on a device the podcasts are written first and then the music, in one sync.
- On a device all episodes are together in one folder "Podcasts", the newest first, with the name of the podcast in the file name. Episodes that an earlier version put in a
  folder for each podcast move there with the next sync. Whether a player keeps this order depends on the player.
  "Queue" shows what is busy and what waits. When you connect a device, OffSync first begins to look for what
  is new, so that a new episode is on it before the player is ejected.
- When a podcast has a new episode, OffSync downloads it and then deletes the oldest one, on the computer and with the
  next sync on the devices. It deletes only what it put there. When the new episode does not come in, the older one stays. When the
  feed cannot be read completely or is empty, nothing is deleted.
- Every connected device says how far it is: still syncing, waiting for something new, or done. When it says "Done", everything is on
  it and you can eject it.
- "Your own name" at a device (Settings, Devices) is the name that OffSync shows. The device itself does not change.
- When you give a rule another playlist or take a device off it, OffSync asks what to do with the old
  files: delete them or leave them. It deletes only what it put there itself.
- Songs download beside each other, five at once. "Downloads at once" in Settings, Syncing, changes that, from 1 to 10. With many
  at once YouTube can slow you down or block you for a while.
- New downloads get the square cover of the album, the album artist, the year and the number on the album, when YouTube
  Music has them. A clip has no album, so it gets none of these. Songs
  that OffSync has on the computer already and that have no cover get one bit by bit. What is on a device stays as it is.
- "Pause automatic sync" stops everything that OffSync does by itself, downloads too. The buttons
  keep working.
- Every rule shows how many songs are downloaded and how many are on each device, with a bar while OffSync
  works on it.
- Changing the bitrate of a device asks whether to convert the music that is there, or to use it for
  new tracks only.
- A folder of your own is followed as well: what you add goes along with the next sync, and what you take
  out is removed from the device, but only when OffSync put it there. When the folder is empty, gone or
  not completely readable, nothing is removed.
- A rule that cannot work now stays, and says why: the playlist is empty, gone or not completely
  readable, you are signed out, the device is full, or its folder disappeared from the device. Then nothing is removed.
  Try it again, change it or remove it.
- Open "Songs" at a rule to see the whole playlist, with what is not downloaded yet. What did not work is at the top.
- A song that cannot be downloaded gets three tries. After that the rule names it, with the reason and a "Try
  songs again" button. OffSync also keeps trying by itself: every hour, or once a day when YouTube says that the song is not available.
- "Start OffSync when I sign in" (Settings) is off until you switch it on. OffSync then starts without a
  window and shows an icon in the menu bar or system tray, which says what is going on, opens the
  window, pauses automatic sync and quits. The icon also says when you have to look at something: on
  macOS with a "!". Closing the window does not stop OffSync then. No icon, as on some Linux desktops?
  Start OffSync once more to open the window; "Quit OffSync" is in Settings too.
- The room on a connected device is kept up to date, also when you change something on it yourself. On a
  Mac, music that you delete in Finder keeps its room until you empty the Trash. A device that is not
  connected shows in Settings, Devices only, with what was seen last. "Refresh" there looks again.
- "Eject" (Settings, Devices, and at the bottom of the other pages) lets go of a player. While a sync is busy, OffSync asks whether to go on or to stop first. A watch has "Disconnect" instead: the song of this moment
  still goes there, and then OffSync leaves the watch alone until you connect it again or start a sync yourself.
- When you remove a rule and also its downloads, the folder on the computer goes too, unless something else is still in it.
- A Garmin watch shows its music only when its USB mode is MTP: on the watch, in Settings, System,
  sometimes under Advanced. OffSync says so when it sees a Garmin in another mode.
- Close Garmin Express, OpenMTP and the like before you sync a watch: only one program can use it at a time.

## Between Apple Music and YouTube Music

On a Mac, the tab SongShift keeps a playlist of one service the same on the other. OffSync uses the Music app of
the Mac for this. For songs that are not in your library, sign in to Apple Music there. On Linux this part does not work, and says so.

1. **Make a rule:** choose the playlist that leads and the playlist that follows, or let OffSync make a
   new one (on YouTube only you can see it). macOS asks once whether OffSync may use the Music app.
2. **That is all.** OffSync looks up every song by title, artist and length, and adds it. After that it
   follows by itself, every 5 minutes or as you chose, as long as the Music app is open: OffSync does not start the
   Music app by itself. "Pause automatic sync" stops this too.
3. **What did not work** is in the rule itself, with a way out: take what was found instead,
   search yourself, or skip the song. "All songs" shows what was chosen, and you can change it.

- Songs are found in spite of small differences: guests, "remastered" or "radio edit", accents, brackets,
  spelling, another script, or another length of the same song. When only another recording by
  the same artist is there, such as a live version, OffSync takes that one and shows it in the rule, so that
  you can change it. A karaoke version, a cover or a song by somebody else goes only when you choose it.
- A song that is in the second playlist already is not added again.
- Each rule goes one way. Songs that leave the first playlist stay in the second, unless you switch
  removal on for that rule. Then OffSync takes out only songs that it added itself.
- If most of those songs leave the first playlist at once, OffSync asks you first.
- When OffSync brought over something close to a song, for example another length from your library, and finds the song itself
  at Apple Music later, that one takes its place. The first goes out only when the other is there, and only if OffSync added it.
- Classical music: the same composer is not enough, the people who play have to be the same too.
- The rule shows what it is doing and how far it is. "Update now" goes before what OffSync does by itself, and waits for its turn
  when another rule that you started is busy.
- If you replace a match, OffSync takes the song that it added before out of the playlist again.
- Songs that you take out of the second playlist yourself are not put back.
- When a playlist is empty, gone or not completely readable, or you are signed out, nothing changes and
  the rule says why.
- To Apple Music, the Music app can only add songs that are already in your library. With a sign-in at Apple Music
  (under SongShift) OffSync also looks in everything that Apple has, in your country, and adds
  what it finds through the website. You need a subscription, and "Sync Library" on in the Music app. The song reaches
  your Mac a little later. This is no official connection: Apple does not offer one for free and its terms may not allow it,
  so using it is your own choice. When it stops working, songs from your library still go.
- The easiest way to sign in at Apple Music: open music.apple.com in Chrome, sign in there with your passkey or password, and choose
  "Take over the sign-in from Chrome" under SongShift. The window of OffSync itself takes only a password, and Apple
  sometimes asks you to unlock your account there. From macOS 27 on, first turn on "Google Chrome" for OffSync in System Settings,
  Privacy & Security, Files & Folders: macOS keeps the data of Chrome from other apps and does not ask.
- That route finds the playlist by its name. If two of your playlists have that name, OffSync adds nothing there and says so. The same
  goes when it holds other songs there than in the Music app, for example with another Apple account.

## What it removes, and what it leaves alone

- On a device, OffSync removes or replaces only music that it put there itself. Other music stays,
  also when it has the name of a track; that track is then not copied, and OffSync says so.
- What is on the device before OffSync's first sync is not its own, whatever its name. That goes for
  music of an earlier install too: after a clean install OffSync leaves it alone, and the log
  says how many files that are. The first sync
  of a rule to a folder that OffSync filled before, for example with an earlier version, removes
  nothing either.
- A rule can get more devices later, or lose one, with Change. That downloads nothing again,
  and removes nothing unless you choose so. The next sync fills a new device.
- Removing a rule leaves all files, unless you tick that OffSync also deletes its own files on the
  device or its own downloads.
- Nothing is removed when a playlist cannot be read completely, or was never downloaded to this
  folder. A track that is still in the playlist stays, also when its download is gone.
- On the computer everything stays, unless "Keep the download folder clean" is on. Then OffSync manages
  the folders of your playlists in `~/Music/OffSync` alone: music that is not, or no longer, in the playlist
  is deleted at once, not by way of the Trash, also when you put it there yourself. So keep nothing there that you have nowhere
  else. In a download folder that you chose elsewhere, or a folder that two rules share, OffSync
  deletes only what it downloaded itself.
- When a playlist does not fit, nothing changes on the device and OffSync says how much is missing.

## Where things are

| What | macOS | Linux |
|---|---|---|
| Music | `~/Music/OffSync` (Settings) | the same |
| Settings (`config.json`) | `~/Library/Application Support/OffSync` | `~/.local/share/offsync` |
| Songs of rules between services | `links.json` in the same folder | the same |
| Log | `~/Library/Logs/offsync.log` | `~/.local/share/offsync/offsync.log` |
| Start at sign-in | `~/Library/LaunchAgents/nl.megavibe.offsync.start.plist` | `~/.config/autostart/offsync.desktop` |
| Sign-in | Keychain, `nl.megavibe.offsync` | the keyring of the desktop |

The file for starting at sign-in is there only while that switch is on. If you remove the app, on macOS
the file removes itself the next time you sign in; on Linux it does nothing then and you can remove it. If you move the app, switch it on again.

Settings of the older sync script (`~/.config/shokz-sync/config.json`) are read once and never
changed. Do not use that script and OffSync at the same time.

Settings from before the sync rules become rules by themselves, one for each playlist and device. The
old file stays next to the new one as `config.before-rules.json`.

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

## Updates

Once a day OffSync looks whether there is a new version, and says so at the top of the page. You can switch that
off in Settings, Updates, and "Check for updates" there looks at once. Nothing is installed until you choose "Update".
What is new in a version folds out there too, for the one you have and for the one you can get.

"Update" renews everything. The downloader (yt-dlp) goes by itself, because YouTube changes
often. On a Mac a newer OffSync is downloaded and checked, takes the place of this one once nothing
runs, and starts again. The other programs, such as ffmpeg, come along with it. After that macOS can ask once for the
password of your keychain. An app that you built without a certificate, and OffSync on Linux, only
say that there is a new version.

## Development

[AGENTS.md](AGENTS.md) holds the working rules and all checks, [CHANGELOG.md](CHANGELOG.md) what
changed. Ideas and problems are welcome as an issue. Report a security problem as [SECURITY.md](SECURITY.md) says. Artwork and icons:
[brand/](brand/README.md).

## Licence

[MIT](LICENSE). The programs that OffSync brings along have their own licences:
[THIRD-PARTY.md](THIRD-PARTY.md).
