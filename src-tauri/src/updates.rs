use std::time::Duration;

use tauri::{AppHandle, Runtime};
use tauri_plugin_dialog::{DialogExt, MessageDialogBuilder, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_updater::UpdaterExt;

use std::sync::Arc;

use tauri::Manager;

use crate::model::Model;
use crate::{health, ui};

/// After a start that ended early: how long to wait for the answer, and for
/// the download of a build found then.
const CHECK_AFTER_CRASH: Duration = Duration::from_secs(8);
const DOWNLOAD_AFTER_CRASH: Duration = Duration::from_secs(120);

/// Checks lovearound.me soon after the start and then every hour, downloads a new build in the background
/// and installs it on its own. A tray app is rarely quit, so the install does
/// not wait for a quit: it goes as soon as the person isn't using the app.
pub fn watch(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(15)).await;
        loop {
            if let Err(e) = install_when_idle(&app).await {
                alog!("update: {e}");
            }
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
    });
}

/// On Windows `install` starts the installer and ends this process at once
/// (`std::process::exit`, in the updater plugin): the passive NSIS installer
/// then starts the new version itself (`/R`, with this launch's arguments).
/// So whatever is only in memory is gone, above all an open sign-in's
/// one-time key: the update waits for the browser to come back, for up to
/// 15 minutes (`Model::signing_in`).
async fn install_when_idle(app: &AppHandle) -> tauri_plugin_updater::Result<()> {
    let Some(update) = app.updater_builder().on_before_exit(|| {
        alog!("update: the installer is started, this process ends");
        health::lived();
    }).build()?.check().await? else {
        alog!("update: checked, nothing new");
        return Ok(());
    };
    alog!("update: {} found (this is {}), downloading", update.version, update.current_version);
    let bytes = update.download(|_, _| {}, || {}).await?;
    alog!("update: downloaded {} bytes", bytes.len());
    // Not while the popover or a window is open: the restart would close it
    // under the cursor. Signals during the restart are missed, like any time
    // the app is offline.
    let mut said = false;
    while ui::in_use(app) || app.state::<Arc<Model>>().signing_in() {
        if !said {
            alog!("update: waiting (a window is open or a sign-in is under way)");
            said = true;
        }
        tokio::time::sleep(Duration::from_secs(20)).await;
    }
    alog!("update: installing {}", update.version);
    update.install(bytes)?;
    // Reached on macOS and Linux only.
    app.restart();
}

/// The last start ended early (`health`): before the network, the tray and
/// the windows, a new build is looked for and, if there is one, installed at
/// once, so a build that crashes is replaced without a download by hand. It
/// holds up the start (on the main thread, nothing is shown yet), for 8
/// seconds at most when there is nothing new or no network, longer only while
/// a found build downloads. Whatever fails, the start goes on as usual.
pub fn first_after_crash(app: &AppHandle) {
    alog!("update: the last start ended early, looking for a new build first");
    let found = tauri::async_runtime::block_on(async {
        let updater = app
            .updater_builder()
            .on_before_exit(|| {
                alog!("update: the installer is started, this process ends");
                health::lived();
            })
            .build()
            .map_err(|e| e.to_string())?;
        let found = tokio::time::timeout(CHECK_AFTER_CRASH, updater.check()).await.map_err(|_| "no answer in 8 s".to_string())?.map_err(|e| e.to_string())?;
        let Some(update) = found else { return Ok(None) };
        alog!("update: {} found (this is {}), installing it now", update.version, update.current_version);
        let bytes = tokio::time::timeout(DOWNLOAD_AFTER_CRASH, update.download(|_, _| {}, || {})).await.map_err(|_| "the download took too long".to_string())?.map_err(|e| e.to_string())?;
        // On Windows this ends the process; the installer starts the new build.
        update.install(bytes).map_err(|e| e.to_string())?;
        Ok::<_, String>(Some(update.version))
    });
    match found {
        Ok(None) => alog!("update: checked, nothing new; starting as usual"),
        // Reached on macOS and Linux only.
        Ok(Some(_)) => app.restart(),
        Err(e) => alog!("update: {e}; starting as usual"),
    }
}

/// "Проверить обновления…": says what it found, and installs on a yes.
pub fn check_now(app: &AppHandle) {
    let app = app.clone();
    alog!("update: checking by hand");
    tauri::async_runtime::spawn(async move {
        let found = match app.updater() {
            Ok(updater) => updater.check().await,
            Err(e) => Err(e),
        };
        let dialog = app.dialog();
        match found {
            Ok(Some(update)) => {
                alog!("update: {} found by hand (this is {})", update.version, update.current_version);
                let yes = wait(
                    dialog
                        .message(tr!("Вышла версия {new}, у тебя {current}. Установить сейчас?", new = update.version, current = update.current_version))
                        .title(tr!("Есть обновление"))
                        .buttons(MessageDialogButtons::OkCancelCustom(tr!("Установить"), tr!("Позже"))),
                )
                .await;
                if !yes {
                    alog!("update: {} put off", update.version);
                }
                if yes {
                    alog!("update: {} chosen by hand, installing", update.version);
                    match update.download_and_install(|_, _| {}, || {}).await {
                        Ok(()) => app.restart(),
                        Err(e) => {
                            alog!("update: {e}");
                            wait(
                                dialog
                                    .message(tr!("Не получилось скачать обновление. Попробуй позже или скачай с lovearound.me."))
                                    .kind(MessageDialogKind::Error)
                                    .title("Love Around"),
                            )
                            .await;
                        }
                    }
                }
            }
            Ok(None) => {
                alog!("update: checked by hand, this is the latest");
                wait(dialog.message(tr!("У тебя последняя версия, {version}.", version = app.package_info().version)).title("Love Around")).await;
            }
            Err(e) => {
                alog!("update: check failed: {e}");
                wait(
                    dialog
                        .message(tr!("Не получилось проверить обновления. Проверь интернет и попробуй ещё раз."))
                        .kind(MessageDialogKind::Error)
                        .title("Love Around"),
                )
                .await;
            }
        }
    });
}

/// A dialog awaited without holding up one of the few async workers while it
/// is open, as `blocking_show` would. True for "Установить" (or OK).
async fn wait<R: Runtime>(dialog: MessageDialogBuilder<R>) -> bool {
    let (tx, rx) = tokio::sync::oneshot::channel();
    dialog.show(move |yes| {
        let _ = tx.send(yes);
    });
    rx.await.unwrap_or(false)
}
