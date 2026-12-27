# Guide to OffSync

[Nederlands](guide.nl.md) · [Back to the start](../README.md)

Everything that OffSync does, in detail. For the first steps, see the [README](../README.md#first-steps).

- [Devices](#devices)
- [Playlists and folders](#playlists-and-folders)
- [Podcasts](#podcasts)
- [Syncing](#syncing)
- [Between Apple Music and YouTube Music](#between-apple-music-and-youtube-music)
- [What it removes, and what it leaves alone](#what-it-removes-and-what-it-leaves-alone)
- [Where things are](#where-things-are)
- [Updates](#updates)

## Devices

OffSync only writes to a paired device, recognised by its own number (Settings, Devices). On a Mac, only external and removable
disks count, never a volume of macOS itself. Each device has its own bitrate and file type, and
switches for "Sync when connected" and, for a player, "Eject after the sync".

### Shokz and other players with a USB disk

<p align="center"><img src="images/en/player.webp" width="760" alt="A Shokz in Settings, Devices"></p>

- Connect the headphones with their own charging cable or cradle. An OpenSwim Pro appears as the disk `SWIM PRO`.
- Every playlist gets a folder of its own on the disk, and all podcasts are together in the folder "Podcasts".
- In which order it plays is up to the player. Shokz says that an OpenSwim Pro does not always follow the names of the files, and that you
  [choose the order in the Shokz app](https://shokz.com/blogs/news/openswim-pro-mp3-storage).
- For swimming, use MP3 mode: Bluetooth hardly works under water.
- Songs go there as M4A (AAC). OffSync can also copy MP3, AAC, FLAC and WAV files from a folder of your own; it makes other kinds into M4A first. With a
  bitrate below "as downloaded" it also makes larger files into M4A.
- Does your player not play M4A? Choose the file type "MP3" at the device in Settings, Devices. OffSync then makes an MP3 of every song while it
  copies; files that are MP3 already go there as they are. Your downloads stay M4A.
- MP3 needs a higher bitrate than M4A to sound the same. With the bitrate on 320, a normal download becomes an MP3 of 192 kbps, one of high
  quality 256 kbps, and speech 128 kbps. So MP3 takes more room, and the first sync takes longer.
- When you change the file type, the next sync replaces the music that OffSync put on the device, song by song. A song that cannot be made
  stays as it was. Your own files stay too.

### Garmin and other watches over MTP

<p align="center"><img src="images/en/watch.webp" width="760" alt="A Garmin watch in Settings, Devices"></p>

- A Garmin watch shows its music only when its USB mode is MTP: on the watch, in Settings, System,
  sometimes under Advanced. OffSync says so when it sees a Garmin in another mode.
- Close Garmin Express, OpenMTP and the like before you sync a watch: only one program can use it at a time.
- The music goes to the music folder of the watch, with a folder and a playlist for each rule. You choose that playlist on the watch.
- Connect one MTP device at a time. OffSync does not write when it sees two.
- Another watch can work when it connects over MTP and has a folder "Music". That was not tried.
- A watch gets its music over the cable. OffSync does not send music over Wi-Fi or Bluetooth.

### For every device

- A paired USB player syncs when you connect it, and is ejected afterwards. For a watch, syncing when
  connected is off until you switch it on.
- Every connected device says how far it is: still syncing, waiting for something new, or done. When it says "Done", everything is on
  it and you can eject it.
- "Eject" (Settings, Devices, and at the bottom of the other pages) lets go of a player. While a sync is busy, OffSync asks whether to go on or to stop first. A watch has "Disconnect" instead: the song of this moment
  still goes there, and then OffSync leaves the watch alone until you connect it again or start a sync yourself.
- The room on a connected device is kept up to date, also when you change something on it yourself. On a
  Mac, music that you delete in Finder keeps its room until you empty the Trash. A device that is not
  connected shows in Settings, Devices only, with what was seen last. "Refresh" there looks again.
- Changing the bitrate of a device asks whether to convert the music that is there, or to use it for
  new tracks only.
- "Your own name" at a device (Settings, Devices) is the name that OffSync shows. The device itself does not change.

## Playlists and folders

- A rule says which playlist goes to which devices. Without a device OffSync keeps the playlist up to date in its folder on the computer.
- Instead of a playlist you can choose a folder of your own, which then goes to those devices. Music in
  the folders below it goes along. A folder below it that is on another disk
  does not go along; make a rule of its own for that one. OffSync only reads that folder and changes nothing in it.
- OffSync estimates the size and says whether it fits before you save. The folders get the name of the
  playlist; the folder for all downloads is in Settings.
- Every rule shows how many songs are downloaded and how many are on each device, with a bar while OffSync
  works on it.
- Open "Songs" at a rule to see the whole playlist, with what is not downloaded yet. What did not work is at the top.
- When you give a rule another playlist or take a device off it, OffSync asks what to do with the old
  files: delete them or leave them. It deletes only what it put there itself.
- A folder of your own is followed as well: what you add goes along with the next sync, and what you take
  out is removed from the device, but only when OffSync put it there. When the folder is empty, gone or
  not completely readable, nothing is removed.
- A rule that cannot work now stays, and says why: the playlist is empty, gone or not completely
  readable, you are signed out, the device is full, or its folder disappeared from the device. Then nothing is removed.
  Try it again, change it or remove it.
- A song that cannot be downloaded gets three tries. After that the rule names it, with the reason and a "Try
  songs again" button. OffSync also keeps trying by itself: every hour, or once a day when YouTube says that the song is not available.
- Songs download beside each other, five at once. "Downloads at once" in Settings, Syncing, changes that, from 1 to 10. With many
  at once YouTube can slow you down or block you for a while.
- New downloads get the square cover of the album, the album artist, the year and the number on the album, when YouTube
  Music has them. A clip has no album, so it gets none of these. Songs
  that OffSync has on the computer already and that have no cover get one bit by bit. What is on a device stays as it is.
- When you remove a rule and also its downloads, the folder on the computer goes too, unless something else is still in it.

## Podcasts

<p align="center"><img src="images/en/podcasts.webp" width="760" alt="Two podcasts with their episodes"></p>

Under Podcasts, choose "Add podcast" and search by name, or paste an RSS address or a link of Apple
Podcasts. Choose how many episodes to keep, from only the latest up to 20, and the devices. You do not have to
sign in for this. OffSync searches the open list of Apple Podcasts; what is only on Spotify is not in it and cannot be
followed. You follow a podcast on YouTube as a playlist. Open "Episodes" at a podcast to see which are downloaded and what did not work;
"Show notes" opens the page of the episode in your browser.

- On the computer the podcasts are together in the folder "Podcasts" in the download folder, each in its own folder. What an earlier version put elsewhere moves
  there by itself.
- On a device all episodes are together in one folder "Podcasts", the newest first, with the name of the podcast in the file name. Episodes that an earlier version put in a
  folder for each podcast move there with the next sync. Whether a player keeps this order depends on the player.
  "Queue" shows what is busy and what waits. When you connect a device, OffSync first begins to look for what
  is new, so that a new episode is on it before the player is ejected.
- When a podcast has a new episode, OffSync downloads it and then deletes the oldest one, on the computer and with the
  next sync on the devices. It deletes only what it put there. When the new episode does not come in, the older one stays. When the
  feed cannot be read completely or is empty, nothing is deleted.

## Syncing

<p align="center"><img src="images/en/queue.webp" width="760" alt="The queue, while songs come in and go to a device"></p>

- While OffSync is open it looks at the playlists every 5 minutes, downloads new tracks and brings
  connected devices up to date. In Settings, Syncing, you choose how often, or switch it off.
- A song goes to the device as soon as it is downloaded, while the rest is still coming in. Of a podcast the episodes go
  there once they are all in. The player stays connected until everything is on it, and then it is ejected.
- In a hurry? Choose "Eject", or "Disconnect" for a watch. What is on the device already can be played, and the rest follows
  the next time you connect it.
- Music and podcasts each have their own queue, also when they go to a device; on a device the podcasts are written first and then the music, in one sync.
- "Pause automatic sync" stops everything that OffSync does by itself, downloads too. The buttons
  keep working.
- "Start OffSync when I sign in" (Settings) is off until you switch it on. OffSync then starts without a
  window and shows an icon in the menu bar or system tray, which says what is going on, opens the
  window, pauses automatic sync and quits. The icon also says when you have to look at something: on
  macOS with a "!". Closing the window does not stop OffSync then. No icon, as on some Linux desktops?
  Start OffSync once more to open the window; "Quit OffSync" is in Settings too.

## Between Apple Music and YouTube Music

<p align="center"><img src="images/en/songshift.webp" width="760" alt="SongShift with two rules"></p>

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

## Updates

Once a day OffSync looks whether there is a new version, and says so at the top of the page. You can switch that
off in Settings, Updates, and "Check for updates" there looks at once. Nothing is installed until you choose "Update".
What is new in a version folds out there too, for the one you have and for the one you can get.

"Update" renews everything. The downloader (yt-dlp) goes by itself, because YouTube changes
often. On a Mac a newer OffSync is downloaded and checked, takes the place of this one once nothing
runs, and starts again. The other programs, such as ffmpeg, come along with it. After that macOS can ask once for the
password of your keychain. An app that you built without a certificate, and OffSync on Linux, only
say that there is a new version.
