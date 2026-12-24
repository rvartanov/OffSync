# Changelog

## Unreleased

- OffSync, a desktop app for macOS and Linux: sign in to YouTube, choose playlists, download them,
  and mirror them to a paired USB player or Garmin watch, with a preview, a bitrate per device and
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
