# Windows app

The Mac app's twin for Windows 10 and 11: a heart in the tray, the same
popover, book, settings and glow, the same server and account. Tauri 2: Rust
for everything the Mac app does in Swift, WebView2 pages for the views. The
bundle id is `me.lovearound.windows`; links open through `lovearound://` (and the
old `needed://`) as on the Mac. Data lives in
`%APPDATA%\me.lovearound.windows` (`session.json`, `settings.json`): the own
color and settings stay on this PC, as on the Mac; each contact's color is
kept on the server with the contact, so every device shows the same one.

## What it does

As the [Mac app](https://github.com/lovearound-me/mac#readme) does, with Windows in place of macOS:

- A left click on the heart in the tray opens the popover next to it; a
  right click: pause, "Книга…", "Настройки…", "Проверить обновления…", quit.
- The overlay is one transparent, click-through, never-focused window per
  monitor, hidden from screen capture (`WDA_EXCLUDEFROMCAPTURE`).
- "Тихо, когда что-то на весь экран" asks `SHQueryUserNotificationState`:
  a full-screen game or video, a presentation, or "busy" keep signals quiet.
- A log for testers: `%APPDATA%\me.lovearound.windows\log.txt`, opened by
  "Открыть папку с логом" in the tray menu and at the bottom of Settings.
  Never holds a refresh, ID or device token.
- "Запускать при входе в Windows": the Run key in HKCU (autostart plugin);
  on by default after the first launch.
- Updates: hourly, `lovearound.me/download/windows/latest.json`, signed with
  a minisign key (public half in `tauri.conf.json`). Installed once nothing
  of the app is open and no sign-in in the browser is under way (for up to
  15 minutes). On Windows the install ends the process at once; the passive
  installer starts the new version itself (`/R`). The private key is only in the GitHub secret
  `TAURI_SIGNING_PRIVATE_KEY` and in the owner's password manager, never in
  a file on a dev machine. Without it no update reaches the installed apps.

## Layout

| Path | Contains |
|---|---|
| `src-tauri/src/config.rs` | API base, Firebase key, site, scheme |
| `auth.rs`, `api.rs`, `stream.rs` | Firebase Auth over REST, the `/v1` client, `WS /v1/stream` — ports of the Swift files |
| `model.rs` | the state (`AppModel.swift`); every change is sent whole to the pages as `state` |
| `settings.rs` | what stays on this PC |
| `tray.rs`, `ui.rs` | the tray icon and menu; the popover, book and settings windows |
| `overlay.rs`, `presenting.rs` | the glow windows; full screen detection |
| `updates.rs` | the updater |
| `applog.rs` | `log.txt` in the data folder (≈256 KB, then `log.old.txt`): startup, sign-in steps, links, updates, tray, server errors, panics. No tokens |
| `main.rs` | commands the pages call, plugins, startup |
| `ui/` | the pages: Preact + htm (vendored, no build step), `lib.js` shared |

## Build

No Windows machine needed: `./build.sh` cross-builds in Docker
(`Dockerfile.build`: cargo-xwin with the MSVC target, NSIS) and leaves
`dist/LoveAroundSetup.exe`, its updater `.sig` and `LoveAround.version`.
Without `TAURI_SIGNING_PRIVATE_KEY` in the environment it is a test build:
no `.sig`, so it installs by hand but can't be published.
`./publish.sh` makes them the GitHub release `v<version>` of this repository,
with `latest.json` for the updater; lovearound.me/download/LoveAroundSetup.exe
and /download/windows/latest.json redirect to the latest release. The version
is `0.2.<commit count of this repository>` (0.1.x came from the old shared one).
Normally a release is **Actions → Release → Run workflow** (or
`gh workflow run release -R lovearound-me/windows`): the same two scripts on
a GitHub runner, with the updater key in the secret `TAURI_SIGNING_PRIVATE_KEY`.

The release page says what changed: `publish.sh` lists every
`Release-note: …` line in the messages of the commits since the last release,
oldest first. So a commit people would notice carries one line per change,
written for them (e.g. `Release-note: A contact's color is the same on every
device.`), and one they wouldn't (keys, CI, refactoring) carries none; a
squash-merged PR keeps its line when it is in the merge message. A release
with no such line says "Small fixes under the hood." and warns in the run.

The installer has no Authenticode signature, so SmartScreen warns on the first
run ("Подробнее" → "Выполнить в любом случае"); the site's FAQ says so. It
installs for the current user, no admin rights, and fetches WebView2 if the
PC lacks it.
