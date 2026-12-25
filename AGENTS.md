# Working rules for coding agents

OffSync copies music from YouTube Music to a headset or sports watch, for listening offline. It is a
desktop app. Exposure tier: offline ([SECURITY.md](SECURITY.md)). The repository is private for now
and is meant to become public later: write every file, commit and pull request as if it already is.

## Way of working

- One change, one branch, one small pull request off a fresh `origin/main`. Read `git status` before
  each commit; never `git add -A` blindly. English in code, commits and pull requests; text that a
  user reads in Dutch and English, through one catalogue.
- Run the checks below yourself before a merge and name them in the pull request. While the
  repository is private, GitHub Actions uses a small shared allowance, so the checks run locally.
  Once it is public, CI runs them, and nothing merges unless every check is green.
- A change in behaviour, settings or install steps updates the docs that describe it and adds a
  line under `## Unreleased` in `CHANGELOG.md`, in the same pull request.
- Tests first for new behaviour, with made-up data only.
- Versions start at `v0.0.1-alpha.1`. Existing tags are never rewritten.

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

## Before the repository becomes public

That is the maintainer's decision, each time. First scan the full history for secrets and personal
data, add a licence, check the licences of bundled programs and
the terms of the services used, and set the secrets that CI reads. CI starts by itself then.

## Checks to run

```bash
cd app-tauri
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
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
  songs, and `apple.rs` talks to the Music app.
- `app-tauri/src-tauri/`: the window (`window.rs`), the icon (`tray.rs`), the commands the page can
  call, and the keychain.
- `app-tauri/frontend/`: the page. Plain scripts, no build step. `i18n/` is the one catalogue, for the
  page and for the messages of `core/`. `ds/` is the design system, copied: never edit it; own styles
  use its tokens only.
- `app-tauri/ui-tests/`: the page in a browser. `app-tauri/deps.json`: the bundled programs.
- `brand/`: artwork and icons ([brand/README.md](brand/README.md)); never draw a new logo.
- `tools/check_names.py`: copied from the shared template, not edited here.
- [docs/standards.md](docs/standards.md): which shared standards apply, and where OffSync differs.
