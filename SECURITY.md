# Security policy

Exposure tier: **offline**. OffSync is a desktop app: it runs on the user's own computer and opens no
port. [docs/standards.md](docs/standards.md) says which security baseline it follows and where it
differs.

## What OffSync keeps and sends

- **Sign-in.** The cookies of YouTube are in the keychain of the system, and no others except the one below. Without a
  usable keychain they stay in memory until OffSync closes. The downloader reads cookies from a file
  only, so during a download there is a file, one for each download that runs, that only the user can read, in the app's own folder; it
  is removed after the download, when OffSync closes, or at the next start if the app was broken off. Anyone who can use
  the user's account on the computer can use the sign-in, as with a browser. "Sign out" removes it.
- **Sign-in at Apple Music** is optional and in the same place in the keychain. OffSync keeps one cookie of the web
  player, `media-user-token`. It goes only to `amp-api.music.apple.com`, never to YouTube or to the downloader, except
  that the downloader reads it from Chrome when you ask for that, and the client that carries it follows no redirects. With it, OffSync reads the names and songs of your playlists and adds
  songs to the playlist of a rule. The web player's own public key is read from its page each time and not kept.
  Signing out at one service leaves the other.
- **Taking over from Chrome** happens only when the user asks for it. The downloader then writes the
  cookies of all sites to such a private file; OffSync keeps those of YouTube, or with the button for Apple Music only
  `media-user-token`, and removes the file.
  For Apple Music the downloader then goes to no site at all.
  macOS 27 allows this only after the user turns it on for OffSync in System Settings; it can be off again afterwards.
- **Signature (macOS).** Without a certificate each build is another app to macOS. `make-signing-key.sh`
  makes one that stays on this Mac, in a folder that only you can read. Who has that folder can make an app
  that macOS takes for OffSync, so do not share it or put it in a backup that others can read. The
  keychain asks once for each new version, because it also remembers the exact build.
- **Traffic.** OffSync talks to YouTube, and to GitHub to look for new versions, once a day unless that is switched off. For a rule between Apple
  Music and YouTube Music it searches YouTube for the titles and artists of that playlist, without
  your sign-in unless that finds nothing, and changes the playlist that you chose there. When you are signed in
  at Apple Music, it searches there too for titles and artists that are not in your library, without the sign-in. "Search in
  Apple Music" opens the page of Apple with the title and artist of that song, only when you press it.
  For podcasts it sends what you search for to the open list of Apple (`itunes.apple.com`), without a sign-in, and gets the
  feeds and episodes that you follow from their own servers. Those can be addresses without encryption, because many podcasts
  have no other. A server of a podcast sees the address of your network, as with every podcast app.
  Nothing goes anywhere else, and there are no statistics.
- **The address of a podcast** can hold a key, for example of a podcast that you pay for. It is in the settings file, which only
  the user can read, and in no log or message, not in the music folder and not on a device.
- **Feeds** are untrusted: only `http` and `https` addresses count, names are cleaned as below, sizes have a limit, and an
  episode is used only when the converter recognises it as sound.
- **The log** holds names of playlists and tracks, never cookies or the numbers of devices.
- **The sign-in windows** show YouTube or Apple Music and cannot call the functions of the app. The app's own page
  loads nothing from outside.
- **Files.** Names from YouTube and from podcasts are cleaned before they become file names, and programs get them as
  separate arguments, never through a shell. OffSync writes only to the chosen folders and paired
  devices, and removes there only what it put there ([the guide](docs/guide.md#what-it-removes-and-what-it-leaves-alone) says how it knows).
- **The Music app** (macOS) is asked through `osascript` with fixed scripts; names and numbers go along as
  arguments, never as a part of a script. macOS asks the user for permission first. OffSync adds songs
  to, and removes songs from, plain playlists only, never the library itself.
- **Starting at sign-in** is one file of the user, without administrator rights, and only while the user
  has the switch on. It starts the app itself and nothing else.
- **A second start** asks the first, through a socket in the app's own private folder, to show its
  window. Nothing is read from that socket, and it is no network port.
- **Bundled programs** are checked against the checksum in `app-tauri/deps.json` at build time. The
  downloader can update itself from its official release, when the user asks for it.
- **Updating OffSync** (macOS) happens only when the user asks for it. The new app comes from the release
  on GitHub. It is used only when its checksum is right, when macOS says that it has the same certificate as the app
  that runs, and when it is the version that the release says. So who can change the release but does not have the
  signing key cannot get an app onto a computer in this way. Without such a certificate OffSync does not update itself.

## Reporting a vulnerability

Report security problems privately, not in an issue: use "Report a vulnerability" on the Security tab
of this repository. Describe the problem, how to reproduce it and what an attacker gains.

Never put real cookies, tokens, passwords, playlists or account details in a report, issue or pull
request.

NL: meld een probleem privé, via GitHub (Security, "Report a vulnerability") of bij de beheerder. Zet
nooit echte cookies, sleutels, playlists of accountgegevens in een melding.

## Supported versions

Fixes are made on `main`. Only the latest version is supported.
