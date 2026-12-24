# Shared standards: what OffSync applies

OffSync follows the standards that every project of the family shares. They live in two private
repositories of the maintainer: `one-ops` (way of working, security baseline, notifications, the
template this repository started from) and `design-system` (look and interface rules). This page
says which version was last compared with this repository, and where it differs. A stricter rule in
[AGENTS.md](../AGENTS.md) wins.

## Standards applied

Last compared: 24-12-2026.

| File in `one-ops` | SHA-256 of the version applied |
|---|---|
| `docs/shared-standards.md` | `2704280a8dadce1b8b923ad4569207be27eab0c8cc8394843da98dbe7079cc0b` |
| `docs/security-baseline.md` | `85e57edb7f71eab81b66fdacd60a7d2b47db7d9d5529b3f616897ff789c053a6` |
| `docs/notifications.md` | `a05acbde685a29deaf4f1d74ab420752c81fbf7cd921c73812425b92fa1fbede` |
| `templates/AGENTS.md` | `25dca8d8c3aa234a1ea049c68a38b9149a14f1fc7d51bdd0cd264622fcfe4447` |
| `templates/CHANGELOG.md` | `187c936c2659ffaeb975534e256994c80a4605314bc3f72de81f4da9f505f99f` |

The design system is copied into `app-tauri/frontend/ds/`; its version stands in
`app-tauri/frontend/ds/DESIGN-SYSTEM-VERSION`.

**Keeping up.** A regular check in `one-ops` compares this table with its own files and reports this
repository when a file has changed. Then: read the change, close the gap here or open an issue for
it, and update the row (`sha256sum`) and the date in the same pull request.

## Where it differs, and why

| Rule | What differs | Why |
|---|---|---|
| CI on every pull request | CI is there but starts only once the repository is public | Private repositories share a small allowance of minutes; the same checks run locally before a merge |
| Icons for a web app in `brand/icons/` (`check_brand.py`) | OffSync has its own set of icon sizes and does not run that check | It is a desktop app: there is no favicon, manifest or home screen icon |
| Notifications: push, mail and wake | Messages are in the app and its log only | OffSync has no server and no account |
| Python tooling of the template | Rust with `cargo fmt`, `clippy`, `cargo test`, `cargo audit`; Node for the page | The app is written in Rust |
