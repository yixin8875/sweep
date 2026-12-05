use std::time::Duration;

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    time::sleep,
};

use crate::{
    cli,
    state::{self, AppState},
    task::{self, TaskKind, TaskStatus},
    tray,
    types::{
        AppStats, CliInfo, DiskUsage, HardwareExtra, OutputEvent, ProcessRef, RunResult,
        TaskResult, TrashResult, UninstallApp, UpdatesPayload,
    },
};

fn emit_task(app: &AppHandle, kind: TaskKind, status: TaskStatus, error: Option<&str>) {
    let _ = app.emit(
        "task:state",
        json!({ "kind": kind, "status": status, "error": error }),
    );
}

fn task_result(outcome: task::TaskOutcome) -> TaskResult {
    TaskResult {
        ok: outcome.is_ok(),
        status: outcome.status.as_str().to_string(),
        exit_code: outcome.exit_code,
        freed_bytes: outcome.freed_bytes,
        summary: outcome.summary,
        error: outcome.error,
        output_tail: outcome.output_tail,
    }
}

fn preview_status(error: Option<&str>) -> TaskStatus {
    match error {
        None => TaskStatus::Completed,
        Some(message) if message.contains("已取消") => TaskStatus::Cancelled,
        Some(message) if message.contains("超过 10 分钟") => TaskStatus::Timeout,
        Some(_) => TaskStatus::Failed,
    }
}

fn main_window(app: &AppHandle) -> Result<tauri::WebviewWindow, String> {
    app.get_webview_window("main")
        .ok_or_else(|| "主窗口不存在".to_string())
}

#[tauri::command]
pub fn window_minimize(app: AppHandle) -> Result<(), String> {
    main_window(&app)?
        .minimize()
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn window_toggle_maximize(app: AppHandle) -> Result<(), String> {
    let window = main_window(&app)?;
    let maximized = window.is_maximized().map_err(|error| error.to_string())?;
    if maximized {
        window.unmaximize().map_err(|error| error.to_string())?;
    } else {
        window.maximize().map_err(|error| error.to_string())?;
    }
    let next = window.is_maximized().unwrap_or(!maximized);
    let _ = app.emit("window:maximized", next);
    Ok(())
}

#[tauri::command]
pub fn window_close(app: AppHandle) -> Result<(), String> {
    main_window(&app)?.hide().map_err(|error| error.to_string())
}

#[tauri::command]
pub fn window_is_maximized(app: AppHandle) -> bool {
    main_window(&app)
        .and_then(|window| window.is_maximized().map_err(|error| error.to_string()))
        .unwrap_or(false)
}

#[tauri::command]
pub fn app_cli_info(state: State<'_, AppState>) -> CliInfo {
    state.cli.as_ref().map(|cli| cli.info()).unwrap_or(CliInfo {
        root: None,
        mole_script: None,
        status_bin: None,
        analyze_bin: None,
        version: None,
    })
}

#[tauri::command]
pub fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
pub fn app_open_external(app: AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:")) {
        return Err("不支持的链接".into());
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn app_hide(app: AppHandle) -> Result<(), String> {
    main_window(&app)?.hide().map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn app_quit(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.set_quitting();
    state::cancel_slot(&state.clean_preview_cancel);
    state::cancel_slot(&state.clean_cancel);
    state::cancel_slot(&state.optimize_cancel);
    state::cancel_slot(&state.status_cancel);
    state::cancel_slot(&state.gpu_cancel);
    // Give the runners a moment to kill their process trees before exiting.
    for _ in 0..30 {
        if state.tasks.active().is_none() {
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub fn clean_preview_start(app: AppHandle, state: State<'_, AppState>) -> Result<u64, String> {
    let cli = state.cli()?.clone();
    let tasks = state.tasks.clone();
    let guard = tasks.begin(TaskKind::Preview)?;
    let run_id = state.next_preview_id();
    let mut cancel = state::start_cancel(&state.clean_preview_cancel);
    emit_task(&app, TaskKind::Preview, TaskStatus::Running, None);
    let preview_target = app.clone();
    let state_target = app.clone();
    tauri::async_runtime::spawn(async move {
        let _guard = guard;
        let preview = cli::run_clean_preview(
            &cli,
            move |preview| {
                let _ = preview_target.emit("clean:preview", &preview);
            },
            &mut cancel,
            run_id,
        )
        .await;
        emit_task(
            &state_target,
            TaskKind::Preview,
            preview_status(preview.error.as_deref()),
            preview.error.as_deref(),
        );
    });
    Ok(run_id)
}

#[tauri::command]
pub fn clean_preview_cancel(state: State<'_, AppState>) {
    state::cancel_slot(&state.clean_preview_cancel);
}

#[tauri::command]
pub async fn clean_run(app: AppHandle, state: State<'_, AppState>) -> Result<TaskResult, String> {
    let cli = state.cli()?.clone();
    let tasks = state.tasks.clone();
    let _guard = tasks.begin(TaskKind::Clean)?;
    emit_task(&app, TaskKind::Clean, TaskStatus::Running, None);
    let mut cancel = state::start_cancel(&state.clean_cancel);
    let emitter = app.clone();
    let outcome = cli::run_clean_stream(
        &cli,
        move |event: OutputEvent| {
            let _ = emitter.emit("clean:output", &event);
        },
        &mut cancel,
    )
    .await;
    state::cancel_slot(&state.clean_cancel);
    if outcome.is_ok() {
        state.add_cleaned(&app, outcome.freed_bytes);
    }
    emit_task(
        &app,
        TaskKind::Clean,
        outcome.status,
        outcome.error.as_deref(),
    );
    Ok(task_result(outcome))
}

#[tauri::command]
pub fn clean_cancel(state: State<'_, AppState>) {
    state::cancel_slot(&state.clean_cancel);
}

#[tauri::command]
pub async fn software_list(
    app: AppHandle,
    state: State<'_, AppState>,
    force: Option<bool>,
) -> Result<Vec<UninstallApp>, String> {
    let cli = state.cli()?.clone();
    let apps = cli::list_apps(&cli, force.unwrap_or(false)).await?;
    // Uninstalls only count once the app is really gone from a refreshed list.
    state.reconcile_uninstalls(&app, &apps);
    if let Ok(mut guard) = state.last_apps.lock() {
        *guard = apps.clone();
    }
    let icon_app = app.clone();
    let icon_apps = apps.clone();
    tauri::async_runtime::spawn(async move {
        cli::resolve_app_icons(icon_app, icon_apps).await;
    });
    Ok(apps)
}

#[tauri::command]
pub async fn software_uninstall(
    _app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<RunResult, String> {
    let cli = state.cli()?.clone();
    let item = state
        .last_apps
        .lock()
        .ok()
        .and_then(|apps| apps.iter().find(|app| app.id == id).cloned())
        .ok_or_else(|| "软件列表已更新，请刷新后重试".to_string())?;
    let result = cli::uninstall_app(&cli, &item).await;
    if result.ok {
        state.mark_uninstall_pending(&item);
    }
    Ok(result)
}

#[tauri::command]
pub async fn software_updates() -> UpdatesPayload {
    cli::list_updates().await
}

#[tauri::command]
pub async fn software_startups() -> Vec<Value> {
    cli::list_startups().await
}

#[tauri::command]
pub async fn software_toggle_startup(item: Value, enabled: bool) -> RunResult {
    cli::set_startup_enabled(&item, enabled).await
}

#[tauri::command]
pub async fn optimize_run(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<TaskResult, String> {
    let cli = state.cli()?.clone();
    let tasks = state.tasks.clone();
    let _guard = tasks.begin(TaskKind::Optimize)?;
    emit_task(&app, TaskKind::Optimize, TaskStatus::Running, None);
    let mut cancel = state::start_cancel(&state.optimize_cancel);
    let emitter = app.clone();
    let outcome = cli::run_optimize_stream(
        &cli,
        move |event: OutputEvent| {
            let _ = emitter.emit("optimize:output", &event);
        },
        &mut cancel,
    )
    .await;
    state::cancel_slot(&state.optimize_cancel);
    if outcome.is_ok() {
        state.add_optimized(&app);
    }
    emit_task(
        &app,
        TaskKind::Optimize,
        outcome.status,
        outcome.error.as_deref(),
    );
    Ok(task_result(outcome))
}

#[tauri::command]
pub fn optimize_cancel(state: State<'_, AppState>) {
    state::cancel_slot(&state.optimize_cancel);
}

#[tauri::command]
pub async fn analyze_scan(
    state: State<'_, AppState>,
    target: Option<String>,
) -> Result<Value, String> {
    let cli = state.cli()?.clone();
    let target = target.as_deref().filter(|value| !value.trim().is_empty());
    cli::analyze_disk(&cli, target).await
}

#[tauri::command]
pub fn analyze_disk(target: String) -> Option<DiskUsage> {
    cli::disk_usage(&target)
}

#[tauri::command]
pub async fn analyze_trash(paths: Vec<String>) -> Vec<TrashResult> {
    cli::trash_paths(paths).await
}

#[tauri::command]
pub fn analyze_open(app: AppHandle, target: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !cli::is_viewable_path(&target) {
        return Err("路径不存在或不可访问".into());
    }
    app.opener()
        .open_path(&target, None::<&str>)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn analyze_reveal(app: AppHandle, target: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !cli::is_viewable_path(&target) {
        return Err("路径不存在或不可访问".into());
    }
    app.opener()
        .reveal_item_in_dir(&target)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn status_start(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let already = state
        .status_cancel
        .lock()
        .map(|guard| guard.is_some())
        .unwrap_or(false);
    if already {
        return Ok(());
    }
    let cli = state.cli()?.clone();
    if !cli.status_bin.exists() {
        let _ = app.emit("status:error", "找不到状态组件 status".to_string());
        return Ok(());
    }

    let mut cancel = state::start_cancel(&state.status_cancel);
    let status_app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            if *cancel.borrow() {
                break;
            }
            let mut child = match cli::status_stream(&cli) {
                Ok(child) => child,
                Err(error) => {
                    let _ = status_app.emit("status:error", error.to_string());
                    tokio::select! {
                        _ = sleep(Duration::from_secs(3)) => {}
                        _ = cancel.changed() => break,
                    }
                    continue;
                }
            };

            if let Some(stderr) = child.stderr.take() {
                tauri::async_runtime::spawn(async move {
                    let mut lines = BufReader::new(stderr).lines();
                    while let Ok(Some(_)) = lines.next_line().await {}
                });
            }

            if let Some(stdout) = child.stdout.take() {
                let mut lines = BufReader::new(stdout).lines();
                loop {
                    tokio::select! {
                        _ = cancel.changed() => {
                            let _ = child.kill().await;
                            break;
                        }
                        line = lines.next_line() => {
                            match line {
                                Ok(Some(line)) => {
                                    if let Ok(value) = serde_json::from_str::<Value>(&line) {
                                        if value.get("collected_at").is_some() {
                                            let _ = status_app.emit("status:snapshot", value);
                                        }
                                    }
                                }
                                _ => break,
                            }
                        }
                    }
                }
            }
            let _ = child.wait().await;
            if *cancel.borrow() {
                break;
            }
            tokio::select! {
                _ = sleep(Duration::from_millis(2500)) => {}
                _ = cancel.changed() => break,
            }
        }
    });

    let mut gpu_cancel = state::start_cancel(&state.gpu_cancel);
    let gpu_app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            if *gpu_cancel.borrow() {
                break;
            }
            let payload = match cli::gpu_sample().await {
                Some(sample) => json!({
                    "usage": sample.usage,
                    "memoryUsedMB": sample.memory_used_mb,
                    "memoryTotalMB": sample.memory_total_mb,
                }),
                None => json!({ "usage": null }),
            };
            let _ = gpu_app.emit("status:gpu", payload);
            #[cfg(not(windows))]
            break;
            #[cfg(windows)]
            tokio::select! {
                _ = sleep(Duration::from_secs(2)) => {}
                _ = gpu_cancel.changed() => break,
            }
        }
    });

    Ok(())
}

#[tauri::command]
pub fn status_stop(state: State<'_, AppState>) {
    state::cancel_slot(&state.status_cancel);
    state::cancel_slot(&state.gpu_cancel);
}

#[tauri::command]
pub async fn status_hardware() -> HardwareExtra {
    cli::probe_hardware().await
}

#[tauri::command]
pub async fn status_process_icons(
    items: Vec<ProcessRef>,
) -> std::collections::HashMap<String, Option<String>> {
    cli::process_icons(items).await
}

#[tauri::command]
pub async fn status_kill(pid: u32) -> RunResult {
    cli::kill_process(pid).await
}

#[tauri::command]
pub fn tray_stats(state: State<'_, AppState>) -> AppStats {
    state
        .stats
        .lock()
        .map(|stats| stats.clone())
        .unwrap_or_default()
}

#[tauri::command]
pub fn tray_set_keep_awake(state: State<'_, AppState>, on: bool) -> bool {
    state.set_keep_awake(on)
}

#[tauri::command]
pub fn tray_keep_awake(state: State<'_, AppState>) -> bool {
    state.keep_awake_enabled()
}

#[tauri::command]
pub fn tray_hide(app: AppHandle) {
    tray::hide_tray(&app);
}

#[tauri::command]
pub async fn tray_clean_screen(app: AppHandle) -> Result<(), String> {
    tray::show_clean_screen(&app)
}

#[tauri::command]
pub fn tray_close_clean_screen(app: AppHandle) {
    tray::close_clean_screen(&app);
}

#[tauri::command]
pub fn tray_open_main(app: AppHandle) {
    tray::show_main(&app);
}
