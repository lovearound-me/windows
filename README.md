# Windows app

The Mac app's twin for Windows 10 and 11: a heart in the tray, the same
popover, book, settings and glow, the same server and account. Tauri 2: Rust
for everything the Mac app does in Swift, WebView2 pages for the views. The
bundle id is `me.lovearound.windows`; links open through `lovearound://` (and the
old `needed://`) as on the Mac. Data lives in
`%APPDATA%\me.lovearound.windows` (`session.json`, `settings.json`; the log is
under `%LOCALAPPDATA%`, below): the own
color and settings stay on this PC, as on the Mac; each contact's color is
kept on the server with the contact, so every device shows the same one.

## What it does

As the [Mac app](https://github.com/lovearound-me/mac#readme) does, with Windows in place of macOS:

- A left click on the heart in the tray opens the popover next to it. Below
  the circles, all other contacts appear in order of last send, then by name.
  The order stays put until the next opening. Long lists and search results
  scroll above Love ID. A
  right click: pause, "Книга…", "Настройки…", "Проверить обновления…",
  "Сообщить о проблеме…", "Скопировать отчёт для поддержки", "Открыть папку
  с логом", quit.
- The overlay is one transparent, click-through, never-focused window per
  monitor, hidden from screen capture (`WDA_EXCLUDEFROMCAPTURE`).
- "Тихо, когда что-то на весь экран" asks `SHQueryUserNotificationState`:
  a full-screen game or video, a presentation, or "busy" keep signals quiet.
- A log for support: `%LOCALAPPDATA%\me.lovearound.windows\logs\log.txt`
  (machine-local; Roaming never carries it), 512 KB, then `log.1.txt`; files
  not written for 14 days are deleted at startup. Opened by "Открыть папку с
  логом" in the tray menu and at the bottom of Settings. Each line: local time
  with offset, pid, thread, message. It holds email and uid (support needs
  them), never a refresh, ID or device token, an Authorization header, a
  request or response body, a contact's name or more than 3 characters of an
  invite code. 0.2.20 and older wrote it to `%APPDATA%`; the first start of a
  newer one moves it over and deletes the old files.
- No silent crashes: a panic is written to the log (place, thread,
  backtrace) and to `logs\crashes.txt`, and the app starts itself again with
  `--crashed`: only a window «Love Around неожиданно закрылся» (no single
  instance, tray, updater or network), with the report for support and
  «Запустить снова» — not after 3 crashes in 10 minutes. A failure before any
  window can exist is a message box with the log's path. Errors in the pages
  (`window.onerror`, unhandled rejections, failed commands) are logged.
- The report for support: one file, `%TEMP%\me.lovearound.windows\LoveAround-YYYY-MM-DD-HHMM.txt`
  (version, Windows, arch, locale, time, the account's uid and email, the
  person's own words, then `log.1.txt` and `log.txt`), put on the clipboard
  *as a file* (CF_HDROP), so Ctrl+V in Telegram or a mail attaches it.
  «Написать в поддержку» copies it and opens @LoveAroundHelpBot. From the tray,
  Settings, the sign-in screen when a sign-in did not finish, and the crash
  window. Reports older than a day are deleted at startup.
- "Запускать при входе в Windows": the Run key in HKCU (autostart plugin);
  on by default after the first launch.
- TLS is rustls (ring), never Windows' Schannel: Schannel loads every
  security provider installed on the PC into the app, and a broken one ends
  it at the first request, with nothing in the log (Avest CSP, common in
  Belarus: `avsspc.dll`, 0xc0000005). The roots are Windows' own store
  (antivirus and company roots too) and Mozilla's. The updater's own client
  is rustls as well.
- After a start that ended early, the next one looks for an update before
  anything else and installs it at once (`health.rs`, `updates::first_after_crash`):
  a start leaves `logs\starting.txt`, gone after two minutes or at a clean exit.
  It holds the start for 8 seconds at most when there is nothing new, so a build
  that crashes is replaced without a download by hand (unless it crashes before
  that check).
- Updates: 15 seconds after the start, then hourly, `lovearound.me/download/windows/latest.json`, signed with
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
| `anyone_wait.rs` | the hour between signals to anyone, whichever device sent the last one: from the socket (`limits`) and the answers to a send |
| `tray.rs`, `ui.rs` | the tray icon and menu; the popover, book and settings windows |
| `overlay.rs`, `presenting.rs` | the glow windows; full screen detection |
| `updates.rs` | the updater |
| `applog.rs` | `logs\log.txt` in `%LOCALAPPDATA%` (512 KB, then `log.1.txt`; 14 days): startup, sign-in, every API call, the stream, signals, contacts, devices, settings, updates, tray, windows, errors. No tokens, bodies or names |
| `crash.rs`, `report.rs` | the panic hook, `--crashed` and its loop guard; the report for support and the clipboard as a file |
| `main.rs` | commands the pages call, plugins, startup |
| `ui/` | the pages: Preact + htm (vendored, no build step), `lib.js` shared; `crash.html` and `report.html` for the crash window and «Сообщить о проблеме…» |

## Build

No Windows machine needed: `./build.sh` cross-builds in Docker
(`Dockerfile.build`: cargo-xwin with the MSVC target, NSIS) and leaves
`dist/LoveAroundSetup.exe`, its updater `.sig` and `LoveAround.version`.
Without `TAURI_SIGNING_PRIVATE_KEY` in the environment it is a test build:
no `.sig`, so it installs by hand but can't be published.
The unit tests are not run in CI; they run on Linux in the build image with
WebKitGTK added (`apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev
librsvg2-dev`, then `cargo test` in `src-tauri`).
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
