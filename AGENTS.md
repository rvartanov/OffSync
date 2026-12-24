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
  messages. Downloaded music never goes into Git.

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
data, add a licence and both READMEs (English and Dutch), check the licences of bundled programs and
the terms of the services used, and turn on CI with lint, tests, a secret scan and a dependency audit.

## Checks to run

Fill in with the first code: format, lint, tests, dependency audit, and a secret scan over the
history (`gitleaks git`).
