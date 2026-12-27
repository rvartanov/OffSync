# Working rules for coding agents

OffSync copies music from YouTube Music and podcasts to headphones with a memory (such as a Shokz), a USB player or a sports watch, for listening offline. It is a
desktop app. Exposure tier: offline ([SECURITY.md](SECURITY.md)). The repository is public:
everybody can read every file, commit, issue and pull request.

## Way of working

- One change, one branch, one small pull request off a fresh `origin/main`. Read `git status` before
  each commit; never `git add -A` blindly. English in code, commits and pull requests; text that a
  user reads in Dutch and English, through one catalogue.
- Run the checks below yourself before a merge and name them in the pull request. CI runs them
  too, and nothing merges unless every check is green.
- A change in behaviour, settings or install steps updates the docs that describe it and adds a
  line under `## Unreleased` in `CHANGELOG.md`, in the same pull request. Read the frequently asked questions
  in the app too (`faq.*` in `app-tauri/frontend/i18n/`, Dutch and English): correct an answer that is no longer
  true, and add a question when the change raises one.
- Tests first for new behaviour, with made-up data only.
- Versions follow the shared standard: `v0.0.1-alpha.1` first, then `v0.1.0-beta.1`, `v0.1.0-beta.2` and so on; `v1.0.0-beta.1` follows `v0.1.0-beta.13`, and `v1.0.1`, no longer a beta, follows `v1.0.0-beta.3`. Existing tags are never rewritten.

## Privacy, names and secrets

- Nothing personal or sensitive in code, tests, docs, commits, issues or pull requests: no account or
  playlist ids, names, places, hostnames, IP addresses, e-mail addresses, device serial numbers or
  health data. Use made-up examples (`https://example.test`).
- Names are neutral: `person-a`, `agent-a`, `server-a`, "the maintainer". What belongs to one install
  is a setting with a neutral default.
- Cookies, tokens and sign-in data live in the system's keychain, never in Git, logs or error
  messages. The one exception is the short-lived private file for the downloader (SECURITY.md). Downloaded music never goes into Git.

## Security

- Dependencies are locked and pinned, and a new one is at least a week old. Bundled programs
  (such as a downloader or a converter) come from their official release at an exact version, with
  the checksum verified. No `curl | sh`.
- Titles, file names and answers from outside are untrusted: never build a shell command from
  them, and never write outside the chosen folder or device.
- Write to a device only after the user chose it. Delete there only what the app put there itself.
- Pull requests that touch sign-in, secrets or updates get a second review before the merge.

## Releases

Only the maintainer decides on a release. A release holds `OffSync.dmg` for macOS and its checksum. Do not
publish a build for Linux: the ffmpeg in it may not be redistributed ([THIRD-PARTY.md](THIRD-PARTY.md)). Before a
new bundled program or package goes in, check its licence.

Each version says what is new in a few short lines a user understands, in Dutch and English: at the top of
`app-tauri/frontend/changes.json`, and as the lists right under `**New**` and `**Nieuw**` in the text of the
release. The app shows both under Settings, Updates.

## Checks to run

```bash
cd app-tauri
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
scripts/test-secret-service.sh                            # Linux only, when `keychain.rs` or its packages change
cargo test -p offsync-core --test programs -- --ignored   # with the real programs: first scripts/fetch-deps.py
(cd ui-tests && npm ci --ignore-scripts && npm test)      # the page in Chromium, with axe; BROWSER_CHANNEL=chrome uses an installed Chrome
cargo audit && npm audit --prefix ui-tests
cd .. && gitleaks git
NEUTRAL_NAMES=... python3 tools/check_names.py --base origin/main --source app-tauri/
```

The tests use stand-ins for the downloader, the watch and the Music app. A real download, the sign-in window, the
Mac build, the Music app, changing a playlist on YouTube, a USB player and a watch have to be tried on a computer that has them; say in the pull
request which of these were not.

## Where things live

- `app-tauri/core/`: everything OffSync does, without a window, so that it can be tested. `mirror.rs`
  decides what a sync changes; `usb.rs` and `mtp.rs` carry it out. `rules.rs` removes a rule and
  estimates its size; `older.rs` turns settings of earlier versions into rules; `startup.rs` starts the
  app at sign-in. `links.rs` keeps playlists the same between music services, `songs.rs` compares two
  songs, `apple.rs` talks to the Music app, and
  `shop.rs` to the web player of Apple Music. `podcast.rs` finds podcasts, reads feeds and gets episodes.
- `app-tauri/src-tauri/`: the window (`window.rs`), the icon (`tray.rs`), the commands the page can
  call, and the keychain.
- `app-tauri/frontend/`: the page. Plain scripts, no build step. `i18n/` is the one catalogue, for the
  page and for the messages of `core/`. `ds/` is the design system, copied: never edit it; own styles
  use its tokens only.
- `app-tauri/ui-tests/`: the page in a browser. `app-tauri/deps.json`: the bundled programs.
- `brand/`: artwork and icons ([brand/README.md](brand/README.md)); never draw a new logo.
- `tools/check_names.py`: copied from the shared template, not edited here.
- `README.md` is the start: what it is, which devices, first steps. `docs/guide.md` has every detail. Both also in Dutch (`.nl.md`);
  change the two languages together.
- `docs/images/`: the pictures in them, made by `app-tauri/ui-tests/screenshots.js` with made-up data. Make them again when a
  screen in them changes, and never use a picture of somebody's own screen.
- [docs/standards.md](docs/standards.md): which shared standards apply, and where OffSync differs.
