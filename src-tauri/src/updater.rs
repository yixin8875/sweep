//! GitHub Releases updater.
//!
//! The plugin fetches `latest.json` from the configured GitHub release and
//! verifies every artifact against the public key in `tauri.conf.json`.
//! Downloads and installation happen in Rust so the renderer only receives
//! progress events.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::types::{UpdateInfo, UpdateProgress};

static UPDATING: AtomicBool = AtomicBool::new(false);

fn info_from(update: &Update) -> UpdateInfo {
    UpdateInfo {
        current_version: update.current_version.clone(),
        version: update.version.clone(),
        date: update.date.map(|date| date.to_string()),
        body: update.body.clone(),
    }
}

async fn check_update(app: &AppHandle) -> Result<Option<UpdateInfo>, String> {
    let updater = app
        .updater()
        .map_err(|error| format!("更新组件不可用：{error}"))?;
    let update = updater
        .check()
        .await
        .map_err(|error| format!("检查更新失败：{error}"))?;
    Ok(update.as_ref().map(info_from))
}

#[tauri::command]
pub async fn app_update_check(app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    check_update(&app).await
}

#[tauri::command]
pub async fn app_update_install(app: AppHandle) -> Result<(), String> {
    if UPDATING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("更新已在进行中".to_string());
    }

    let updater = match app.updater() {
        Ok(updater) => updater,
        Err(error) => {
            UPDATING.store(false, Ordering::SeqCst);
            return Err(format!("更新组件不可用：{error}"));
        }
    };
    let update = match updater.check().await {
        Ok(Some(update)) => update,
        Ok(None) => {
            UPDATING.store(false, Ordering::SeqCst);
            return Err("当前已是最新版本".to_string());
        }
        Err(error) => {
            UPDATING.store(false, Ordering::SeqCst);
            return Err(format!("检查更新失败：{error}"));
        }
    };

    let progress_handle = app.clone();
    let finish_handle = app.clone();
    let mut downloaded = 0u64;
    let outcome = update
        .download_and_install(
            move |chunk_length, total| {
                downloaded = downloaded.saturating_add(chunk_length as u64);
                let _ = progress_handle.emit(
                    "update:progress",
                    UpdateProgress {
                        phase: "downloading".to_string(),
                        downloaded,
                        total,
                    },
                );
            },
            move || {
                let _ = finish_handle.emit(
                    "update:progress",
                    UpdateProgress {
                        phase: "installing".to_string(),
                        downloaded: 0,
                        total: None,
                    },
                );
            },
        )
        .await;

    if outcome.is_ok() {
        #[cfg(target_os = "macos")]
        app.restart();
        #[cfg(not(target_os = "macos"))]
        {
            // Windows continues running after staging the update. Release the
            // guard so a later "install update" call is not rejected forever.
            UPDATING.store(false, Ordering::SeqCst);
            return Ok(());
        }
    }

    UPDATING.store(false, Ordering::SeqCst);
    outcome.map_err(|error| format!("安装更新失败：{error}"))
}
