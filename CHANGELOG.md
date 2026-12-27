# Changelog

## Unreleased

## 1.0.1 (27-12-2026)

- The first version that is not a beta.
- Each device has a file type: M4A as before, or MP3 for a player or watch that does not play M4A. OffSync makes the MP3 files while it copies,
  with title and cover; the downloads stay as they are. A change replaces what OffSync put on the device, song by song, with the next sync.
- 38 packages that no build used are gone from the lock file, among them a `zbus` with a known flaw (RUSTSEC-2026-0724).

## 1.0.0-beta.3 (27-12-2026)

- The README and a new guide, in English and Dutch, say which devices work (Shokz and other USB players, also for swimming, and watches over
  MTP) and which do not, with pictures of the app.
- The frequently asked questions say which devices work, and how to take music along while swimming.
- Two messages were lost behind another text with the same key: the log names the rule that does not work now, and SongShift says why it waits.

## 1.0.0-beta.2 (26-12-2026)

- A song goes to a connected device as soon as it is downloaded, instead of after the whole download. Of a podcast the episodes go there
  once they are all in.
- You can let go of a device halfway: "Eject", or the new "Disconnect" for a watch. A watch gets a playlist of the songs that are on it by
  then. The rest follows with the next connection.
- Removing a rule with its downloads removes the empty folder on the computer too.
- On the computer the podcasts are together in the folder "Podcasts" in the download folder. Existing downloads move there as they are.

## 1.0.0-beta.1 (26-12-2026)

- Settings, Updates has a field that folds out with what is new, in this version and in the ones before it.
- When there is a new version, a second field there says what it changes, before you choose "Update".

## 0.1.0-beta.13 (26-12-2026)

- SongShift finds the right version of a song more often. With a sign-in at Apple Music, OffSync no longer stops at something close to
  it in your library, and replaces what it added before when the song itself is there.
- The same composer is no longer enough for a match: somebody else who plays is another recording. A composer before the title, names in
  another script and other ways to write the title of the same album are recognised.
- Each rule in SongShift shows what it is doing, how far it is and how the last update ended.
- "Update now" did nothing while another rule was busy. Now it says at once that it is busy, and waits for its turn.

## 0.1.0-beta.12 (26-12-2026)

- macOS 27 keeps the data of Chrome from other apps without asking you. OffSync now recognises that when you take over a sign-in, says
  where to turn it on, and opens System Settings there.
- When a sign-in cannot be taken over from Chrome, the log holds what the downloader said about it.

## 0.1.0-beta.11 (26-12-2026)

- The sign-in at Apple Music can be taken over from Chrome, where a passkey works. OffSync keeps only the sign-in of Apple Music.

## 0.1.0-beta.10 (26-12-2026)

- On a device all podcasts are together in one folder "Podcasts", the newest episode first. The name of the podcast is in the name of
  the file. Episodes that an earlier version put in a folder for each podcast move there with the next sync.
- Settings has tabs: General, Devices, Syncing, Updates, Frequently asked questions and Log. Devices and Log are no longer in the top bar.
- You choose the theme: light, dark, or the same as the system.
- The page "Services" is now called "SongShift".
- A sync that takes longer than the time between two looks no longer starts another one when nothing new was found.

## 0.1.0-beta.9 (26-12-2026)

- Podcasts have their own queue of downloads, beside the one for music, with several episodes at the same time. To a device
  there is a queue for podcasts and one for music; they are written in turns, never two at once.
- A new page "Queue" shows for each of them what OffSync is busy with and what still waits.
- You choose how often OffSync looks for something new and syncs. It was every 15 minutes, now it is every 5 unless you choose otherwise.
- After "Eject" the device says that it is busy and that the cable has to stay, and then that you can unplug it safely. The same when
  OffSync ejects by itself after a sync.
- When an episode is in the feed but its file is missing on the server of the podcast, OffSync says so and does not try it again
  and again.

## 0.1.0-beta.8 (26-12-2026)

- Signing in at Apple Music works: a protection of OffSync's own window was also on in the window of Apple, so that its page
  never finished loading and showed no sign-in button.

## 0.1.0-beta.7 (26-12-2026)

- Podcasts, on a tab of their own: search by name or paste an RSS address, choose how many episodes to keep and which
  devices get them. Old episodes leave by themselves. The list of episodes shows how each one is doing,
  with a link to its show notes. No sign-in is needed.
- Music and podcasts go along in one sync. When you connect a device, OffSync first looks for what is new, and it ejects a
  player only when that is on it too.
- A device can have a name of your own.
- Every connected device says how far it is: busy, waiting for something new, or done and ready to eject.
- The bottom of the window shows the version, with links to the source of OffSync and to MegaVibe.
- A sign-in window that was slow to answer once was no longer followed: you were signed in at Apple Music or YouTube, and
  OffSync did not notice it. It keeps looking now.
- The frequently asked questions explain why you would sign in to Apple Music.

## 0.1.0-beta.6 (26-12-2026)

- A rule to Apple Music can add songs that are not in your library. Sign in to Apple Music under Services for that. It goes
  through the website of Apple and is no official connection.

## 0.1.0-beta.5 (25-12-2026)

- What did not work is shown more quietly: a small coloured symbol, in the size of the lines beside it.
- New downloads get the square cover of the album, the album artist, the year and the number on the album, when YouTube
  Music has them. What it does not say stays empty; a clip has no album and so no cover. Songs that OffSync
  has on the computer already and that have no cover get one too, a few at a time. A device that has such a song does
  not get it again.
- A song that is converted for a device keeps its cover.

## 0.1.0-beta.4 (25-12-2026)

- A song that did not work has a coloured row in the list, under Playlists and under Services.
- Settings has frequently asked questions. The explanation about the keychain is there now, not on the first page.
- "Check for updates" says whether there is a new version, and "Update" is a choice after that. OffSync also looks once
  a day by itself and says so at the top of the page; Settings can switch that off.
- A song that the Music app does not take no longer stops the whole rule; that song is named under "Did not work".
- What went wrong or needs you stands out: a box with a colour and a symbol at the top of the rule, a label for songs
  that did not work, and a mark in the menu that shows on every page.
- Songs download beside each other, five at once. Settings has the number, from 1 to 10.

## 0.1.0-beta.3 (25-12-2026)

- The app explains why it uses the keychain, and says so when it waits for your password.
- The log says why a rule between music services cannot be updated.
- "Eject" is also at the connected player at the bottom of the other pages.

## 0.1.0-beta.2 (25-12-2026)

- One button, "Update", renews everything: on a Mac also OffSync itself with the programs that it brings along. It waits
  until nothing runs, and starts again by itself. The new app has to have the same signature as this one.
- A song that does not come in gets three tries. Then the rule names it and says why: not available on YouTube, or
  downloading does not work now. "Try songs again" does so at once, and OffSync keeps trying now and then by itself.
- Every sync rule opens to show all its songs, with those that did not come in at the top, and a
  note at each one that is not downloaded yet.
- The log and the status name each song that could not be downloaded, with why.
- With "Keep the download folder clean" on (before: "Remove downloads of tracks that left a playlist"), OffSync manages
  the playlist folders in `~/Music/OffSync` alone: every song there that is not in the playlist is deleted at once, also one
  that you put there yourself. A download folder elsewhere, or one that two rules share, keeps your own music.

## 0.1.0-beta.1 (25-12-2026)

The first public version.

- The licence is MIT. [THIRD-PARTY.md](THIRD-PARTY.md) names the programs of others and their licences, and the
  app for macOS has the texts.
- "Check for updates" finds a newer beta too, and never offers an older version.
- The app no longer names the folders of the computer that built it.
- A new icon: headphones with an arrow down, clear at a small size too.
- Every sync rule shows how many songs are downloaded and how many are on each device, with a bar while
  OffSync works on it. A device says what is being copied to it.
- When a rule gets another playlist or loses a device, OffSync asks whether the old files are deleted or stay.
- A rule can be removed or changed at any moment, also during a download or a sync. A removal
  stops only the work for that rule; the rest goes on. A changed rule is synced again as it is now. Removing files from a device interrupts a sync, which then goes on by itself.
- A player is ejected only when the download is done and all songs are on it. Before, connecting it during a
  download brought only the first songs. New songs of "Download" now go to a connected device too.
- macOS: `make-signing-key.sh` makes a certificate of your own for the builds on this Mac. The keychain
  still asks once for each new version: only builds with a developer account of Apple can prevent that.
- All your YouTube playlists show, not only the first 25 or so.
- One sync rule can go to several devices: tick them in the rule. Rules for the same playlist show as one,
  with the size and the problems of each device. Removing a rule asks for each device whether the files go.
- A sync rule can take a folder on the computer instead of a playlist, and bring it to a device. OffSync
  only reads that folder. Songs with the same name in different folders get the name of their folder too.
- Devices: the room is kept up to date while a device is connected, also when you change something on it
  yourself. "Refresh" looks again, "Eject" lets go of a player and asks first when a sync is busy, and a
  bar shows how far the copying is. A device that is not connected shows only in Devices, with what was
  seen last.
- A watch shows by itself when you connect it. A Garmin whose USB mode is not MTP shows no files; OffSync
  now says what to change on the watch.
- Rules between services go by themselves: no more approval step. What did not work is in the rule, with
  a way out for each song. A rule that was still waiting for approval starts too; only additions follow
  from that.
- When only another recording by the same artist is found, such as a live version, it goes too. The rule
  shows it, and you can change it.
- Searching on YouTube goes without your sign-in. Signed in, YouTube sometimes left out the very song and
  gave only covers of it. The sign-in goes along only when nothing is found without it.
- Songs are found far better between services. On two test sets of 187 well-known songs, 174 go by
  themselves instead of 139. OffSync asks YouTube in more ways, knows its Dutch "met" for "feat.",
  compares names in different scripts, and accepts another release of the same song. A song that is
  already in the playlist in another release is not added again.
- Removed: "only the first tracks" of a rule, which then gets the whole playlist, and the preview of a sync.
- A sync rule no longer needs a device: the playlist is then downloaded and kept up to date on the
  computer only. Choose a device later, or take it off again, without downloading again; nothing is
  removed. The estimate shows the size on the computer too.
- The playlists tab says how many playlists were fetched and when. The line at the top no longer shows
  a message that is not true any more, such as "no device is paired" after pairing one, and "Sync now"
  says why it has nothing to do.
- On a Mac only external and removable disks count as a player. Recovery, Preboot and other volumes of
  macOS, the start disk, disk images and read-only volumes are no longer offered, and OffSync never
  writes or removes anything there, also when an earlier setting names one.
- Services (macOS): keep a playlist the same between Apple Music and YouTube Music, in one direction for
  each rule.
  Removal is off until you switch it on, and touches only songs that OffSync added.
- "Start OffSync when I sign in": OffSync starts without a window and stays available through an icon in
  the menu bar or system tray, also after closing the window. The icon says when a rule does not work
  or you are signed out. Off until you switch it on. Starting OffSync twice opens the window of the first.
- A device that is too full is now shown at the rule too.
- Sync rules: choose a playlist and a paired device, see the estimated size and the room that is left
  before you save, and change or remove the rule later. Removing asks whether the files go too. Several
  players can be paired, and the room on each is always visible.
- Playlists are followed every 15 minutes instead of once a day. "Pause automatic sync" now stops
  automatic downloads too. Syncing when connected and ejecting are switches of each device; a watch
  can sync when connected as well.
- The bitrate belongs to the device (128, 192, 256, or 320 kbps: as downloaded) and no longer to a
  playlist. Changing it asks whether to convert what is there. 256 kbps, which meant "as downloaded",
  becomes 320.
- A rule that cannot work stays and says why, and nothing is removed. OffSync no longer makes a folder
  again that disappeared from the device.
- Changed: a file that was on a device before the first sync is never removed or replaced, also when it
  has the name of a download or came from an earlier install. The first sync of a rule to a folder that was filled before removes nothing.
- Settings of an earlier version become rules; the old file is kept as `config.before-rules.json`.
- OffSync, a desktop app for macOS and Linux: sign in to YouTube, choose playlists, download them,
  and mirror them to a paired USB player or Garmin watch, with a bitrate per device and
  per playlist, automatic sync and eject. Interface in Dutch and English.
- Security: the sign-in is in the keychain of the system instead of a plain file, and only the
  cookies of YouTube are kept. A sign-in file of an earlier version is moved there and removed.
- Security: bundled programs have an exact version and are checked by checksum; `Cargo.lock` pins
  every Rust package.
- Changed: a sync removes or replaces only music that OffSync put on the device, and nothing when the
  playlist could not be read completely. Cleaning up downloads removes only what OffSync downloaded.
  Stopping a download also stops what the downloader started. Two playlists can no longer share one folder.
- Changed: settings are in the app's own folder. The file of the older script is read once.
- Fixed: sync to a Garmin watch, which could not find the music folder; sync on Linux, which always
  said that nothing fits; bitrate per playlist, which was not saved; unfinished downloads on the
  player; tracks with accents that were downloaded again; another artist's track with the same title
  taken for the right one; looking for devices during a transfer, which broke it off.
- Removed: the older sync script and its local web page. That page accepted requests from any website
  that was open in a browser. Switch off its background services if they are still installed.
- Working rules, security policy, shared checks and this changelog.
