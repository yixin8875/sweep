use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    time::sleep,
};

use crate::{
    autostart, cli, leftovers, native, prefs,
    state::{self, AppState},
    task::{self, TaskKind, TaskStatus},
    tray,
    types::{
        AppStats, CliInfo, DiagnosticsInfo, DiskUsage, HardwareExtra, LeftoverPayload, OutputEvent,
        PermissionsInfo, ProcessRef, RunResult, Settings, TaskResult, TrashResult, UninstallApp,
        UpdateItem, UpdatesPayload, UpgradePayload, WhitelistData, WindowPlacement,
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

/// A finished task should reach the user when the app is out of sight, but
/// never add noise on top of a window they are already watching.
fn notify_if_hidden(app: &AppHandle, title: &str, body: &str) {
    let visible = app
        .get_webview_window("main")
        .and_then(|window| window.is_visible().ok())
        .unwrap_or(true);
    if visible {
        return;
    }
    let enabled = app
        .try_state::<AppState>()
        .map(|state| state.settings().notify)
        .unwrap_or(false);
    if !enabled {
        return;
    }
    native::notify(title, body);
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

fn save_window_now(app: &AppHandle, state: &AppState) {
    let Ok(window) = main_window(app) else {
        return;
    };
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    let (Ok(position), Ok(size)) = (window.outer_position(), window.outer_size()) else {
        return;
    };
    if size.width == 0 || size.height == 0 {
        return;
    }
    state.save_window(
        app,
        WindowPlacement {
            x: position.x,
            y: position.y,
            width: size.width,
            height: size.height,
        },
        true,
    );
}

#[tauri::command]
pub fn window_close(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    save_window_now(&app, &state);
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
    save_window_now(&app, &state);
    state::cancel_slot(&state.clean_preview_cancel);
    state::cancel_slot(&state.clean_cancel);
    state::cancel_slot(&state.optimize_cancel);
    state::cancel_slot(&state.upgrade_cancel);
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
    let options = state.settings().clean;
    let mut cancel = state::start_cancel(&state.clean_preview_cancel);
    emit_task(&app, TaskKind::Preview, TaskStatus::Running, None);
    let preview_target = app.clone();
    let state_target = app.clone();
    tauri::async_runtime::spawn(async move {
        let _guard = guard;
        let preview = cli::run_clean_preview(
            &cli,
            &options,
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
    let options = state.settings().clean;
    let mut cancel = state::start_cancel(&state.clean_cancel);
    let emitter = app.clone();
    let outcome = cli::run_clean_stream(
        &cli,
        &options,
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
    let body = outcome
        .summary
        .clone()
        .or_else(|| outcome.error.clone())
        .unwrap_or_else(|| {
            if outcome.is_ok() {
                "清理完成".into()
            } else {
                "清理未完成".into()
            }
        });
    notify_if_hidden(
        &app,
        if outcome.is_ok() {
            "Sweep · 清理完成"
        } else {
            "Sweep · 清理未完成"
        },
        &body,
    );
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
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<RunResult, String> {
    let cli = state.cli()?.clone();
    let item = state
        .last_apps
        .lock()
        .ok()
        .and_then(|apps| apps.iter().find(|entry| entry.id == id).cloned())
        .ok_or_else(|| "软件列表已更新，请刷新后重试".to_string())?;
    let result = cli::uninstall_app(&cli, &item).await;
    if result.ok {
        if result.removed == Some(true) {
            // MSIX/Appx and macOS removal is confirmed by the call itself.
            state.add_uninstalled(&app, 1);
        } else {
            state.mark_uninstall_pending(&item);
        }
    }
    Ok(result)
}

#[tauri::command]
pub async fn software_updates(state: State<'_, AppState>) -> Result<UpdatesPayload, String> {
    let payload = cli::list_updates().await;
    if let Ok(mut guard) = state.last_updates.lock() {
        *guard = payload.items.clone();
    }
    Ok(payload)
}

#[tauri::command]
pub async fn software_upgrade(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<UpgradePayload, String> {
    run_upgrades(app, state, vec![id]).await
}

#[tauri::command]
pub async fn software_upgrade_all(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> Result<UpgradePayload, String> {
    run_upgrades(app, state, ids).await
}

#[tauri::command]
pub fn software_cancel_upgrade(state: State<'_, AppState>) {
    state::cancel_slot(&state.upgrade_cancel);
}

async fn run_upgrades(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> Result<UpgradePayload, String> {
    let cached = state
        .last_updates
        .lock()
        .map(|items| items.clone())
        .unwrap_or_default();
    let items = ids
        .iter()
        .map(|id| {
            cached
                .iter()
                .find(|item| &item.id == id)
                .cloned()
                .unwrap_or_else(|| UpdateItem {
                    name: id.clone(),
                    id: id.clone(),
                    current: "—".into(),
                    available: "—".into(),
                })
        })
        .collect::<Vec<_>>();
    if items.is_empty() {
        return Err("没有可升级的项目".into());
    }

    let tasks = state.tasks.clone();
    let _guard = tasks.begin(TaskKind::Upgrade)?;
    emit_task(&app, TaskKind::Upgrade, TaskStatus::Running, None);
    let mut cancel = state::start_cancel(&state.upgrade_cancel);
    let emitter = app.clone();
    let results = cli::upgrade_items(&items, &mut cancel, |progress| {
        let _ = emitter.emit("software:upgrade", &progress);
    })
    .await;
    state::cancel_slot(&state.upgrade_cancel);

    let cancelled = results
        .iter()
        .any(|item| item.status == "cancelled" || item.status == "skipped");
    let ok = results.iter().all(|item| item.ok);
    let status = if cancelled {
        TaskStatus::Cancelled
    } else if ok {
        TaskStatus::Completed
    } else {
        TaskStatus::Failed
    };
    emit_task(
        &app,
        TaskKind::Upgrade,
        status,
        if ok {
            None
        } else {
            Some("部分项目未能升级")
        },
    );
    let finished = results.iter().filter(|item| item.ok).count();
    notify_if_hidden(
        &app,
        if ok {
            "Sweep · 升级完成"
        } else {
            "Sweep · 升级未全部完成"
        },
        &format!("{finished} / {} 项升级成功", results.len()),
    );
    Ok(UpgradePayload {
        ok,
        cancelled,
        items: results,
    })
}

#[tauri::command]
pub async fn software_leftovers(
    state: State<'_, AppState>,
    id: String,
) -> Result<LeftoverPayload, String> {
    let app = state
        .last_apps
        .lock()
        .ok()
        .and_then(|apps| apps.iter().find(|entry| entry.id == id).cloned())
        .ok_or_else(|| "软件列表已更新，请刷新后重试".to_string())?;
    let mut items = leftovers::find_leftovers(&app);
    let mut registry_error = None;
    if state.settings().registry_leftovers {
        let is_admin = cli::is_admin().await;
        match leftovers::registry_candidates(&app, is_admin).await {
            Ok(extra) => items.extend(extra),
            Err(error) => registry_error = Some(error),
        }
    }
    // Deletion is limited to exactly the items this scan returned.
    state.set_registry_candidates(
        items
            .iter()
            .filter(|item| item.source == "registry")
            .map(|item| item.path.clone()),
    );
    state.set_leftover_candidates(
        items
            .iter()
            .filter(|item| item.source == "file")
            .map(|item| item.path.clone()),
    );
    Ok(LeftoverPayload {
        app: app.name,
        items,
        registry_error,
    })
}

#[tauri::command]
pub async fn software_trash_leftovers(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<Vec<TrashResult>, String> {
    let (allowed, rejected) = state.take_leftover_candidates(paths);
    let mut results = cli::trash_leftover_paths(allowed).await;
    results.extend(rejected.into_iter().map(|path| TrashResult {
        path,
        ok: false,
        error: Some("路径不来自本次残留扫描，已跳过".to_string()),
    }));
    Ok(results)
}

#[tauri::command]
pub async fn software_remove_registry(
    app: AppHandle,
    state: State<'_, AppState>,
    keys: Vec<String>,
) -> Result<Vec<TrashResult>, String> {
    let (allowed, rejected) = state.take_registry_candidates(keys);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default();
    let backup_dir = app
        .path()
        .app_data_dir()
        .map(|dir| dir.join("registry-backups").join(stamp.to_string()))
        .unwrap_or_else(|_| std::env::temp_dir().join(format!("sweep-registry-backups-{stamp}")));
    let mut results = cli::remove_registry_keys(allowed, &backup_dir).await;
    results.extend(rejected.into_iter().map(|path| TrashResult {
        path,
        ok: false,
        error: Some("注册表项不来自本次扫描，已跳过".to_string()),
    }));
    Ok(results)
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
    run_sfc: Option<bool>,
) -> Result<TaskResult, String> {
    let cli = state.cli()?.clone();
    let tasks = state.tasks.clone();
    let _guard = tasks.begin(TaskKind::Optimize)?;
    emit_task(&app, TaskKind::Optimize, TaskStatus::Running, None);
    let settings = state.settings();
    // "ask" means the UI asked before starting; a missing answer stays with
    // the safe default of skipping the long SFC pass.
    let run_sfc = run_sfc.unwrap_or(settings.sfc_policy == "auto");
    let mut cancel = state::start_cancel(&state.optimize_cancel);
    let emitter = app.clone();
    let outcome = cli::run_optimize_stream(
        &cli,
        run_sfc,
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
    notify_if_hidden(
        &app,
        if outcome.is_ok() {
            "Sweep · 优化完成"
        } else {
            "Sweep · 优化未完成"
        },
        outcome.error.as_deref().unwrap_or(if outcome.is_ok() {
            "优化完成"
        } else {
            "优化未完成"
        }),
    );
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
pub fn app_platform() -> String {
    std::env::consts::OS.to_string()
}

#[tauri::command]
pub async fn analyze_scan(
    state: State<'_, AppState>,
    target: Option<String>,
    scan_id: Option<u64>,
) -> Result<Value, String> {
    let cli = state.cli()?.clone();
    let mut cancel = state::start_cancel(&state.analyze_cancel);
    let target = target.as_deref().filter(|value| !value.trim().is_empty());
    let scan_id = scan_id.unwrap_or(0);
    let result = cli::analyze_disk(&cli, target, &mut cancel).await;
    // Do not clear the shared cancel slot here: a newer scan may already have
    // installed its own sender, and cancelling it would kill the new scan
    // whenever the older one finishes last. The next start_cancel replaces it.
    let mut value = result?;
    if let Value::Object(ref mut map) = value {
        map.insert("scanId".to_string(), json!(scan_id));
    }
    Ok(value)
}

#[tauri::command]
pub fn analyze_cancel(state: State<'_, AppState>) {
    state::cancel_slot(&state.analyze_cancel);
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
    if !cli::is_openable_path(&target) {
        return Err("该路径不可直接打开（程序、脚本或快捷方式请使用“在文件夹中显示”）".into());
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

/// Start the status and GPU samplers. Callers must already hold a status
/// reference; starting again replaces any previous sampler.
fn start_status_samplers(app: &AppHandle, cli: cli::CliPaths, interval: String) {
    let state = app.state::<AppState>();
    state.set_status_running(true);

    let mut cancel = state::start_cancel(&state.status_cancel);
    let status_app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            if *cancel.borrow() {
                break;
            }
            let mut child = match cli::status_stream(&cli, &interval) {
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
        // Probe once per app run. A machine without a supported monitor is
        // remembered so we never respawn nvidia-smi every couple of seconds.
        if gpu_app.state::<AppState>().gpu_state() == 2 {
            let _ = gpu_app.emit("status:gpu", json!({ "usage": null, "supported": false }));
            return;
        }
        loop {
            if *gpu_cancel.borrow() {
                break;
            }
            match cli::gpu_sample().await {
                Some(sample) => {
                    gpu_app.state::<AppState>().set_gpu_state(1);
                    let _ = gpu_app.emit(
                        "status:gpu",
                        json!({
                            "usage": sample.usage,
                            "memoryUsedMB": sample.memory_used_mb,
                            "memoryTotalMB": sample.memory_total_mb,
                            "supported": true,
                        }),
                    );
                }
                None => {
                    gpu_app.state::<AppState>().set_gpu_state(2);
                    let _ =
                        gpu_app.emit("status:gpu", json!({ "usage": null, "supported": false }));
                    break;
                }
            }
            #[cfg(not(windows))]
            break;
            #[cfg(windows)]
            tokio::select! {
                _ = sleep(Duration::from_secs(2)) => {}
                _ = gpu_cancel.changed() => break,
            }
        }
    });
}

fn stop_status_samplers(app: &AppHandle) {
    let state = app.state::<AppState>();
    state::cancel_slot(&state.status_cancel);
    state::cancel_slot(&state.gpu_cancel);
    state.set_status_running(false);
}

#[tauri::command]
pub fn status_start(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let refs = state.acquire_status();
    if refs > 1 {
        return Ok(());
    }

    let settings = state.settings();
    if settings.sample_interval == "off" {
        let _ = app.emit(
            "status:error",
            "状态采样已关闭，可在设置中重新开启。".to_string(),
        );
        return Ok(());
    }
    let cli = state.cli()?.clone();
    if !cli.status_bin.exists() {
        let _ = app.emit("status:error", "找不到状态组件 status".to_string());
        return Ok(());
    }
    // A delayed stop may still be pending; the epoch bump in acquire_status
    // prevents it from tearing down the sampler we are about to start.
    if state.status_running() {
        return Ok(());
    }
    start_status_samplers(&app, cli, settings.sample_interval);
    Ok(())
}

#[tauri::command]
pub fn status_stop(app: AppHandle, state: State<'_, AppState>) {
    if state.release_status() > 0 {
        return;
    }
    let epoch = state.status_epoch();
    tauri::async_runtime::spawn(async move {
        sleep(Duration::from_secs(20)).await;
        let current = app.state::<AppState>();
        if current.status_refs() == 0 && current.status_epoch() == epoch {
            stop_status_samplers(&app);
        }
    });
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
    if let Some(reason) = cli::kill_block_reason(pid) {
        return RunResult::error(reason);
    }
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

/// Jump to the disk-clean screen without running anything destructive.
#[tauri::command]
pub fn tray_open_clean(app: AppHandle) {
    tray::show_main(&app);
    let _ = app.emit("app:navigate", "clean");
}

#[tauri::command]
pub fn settings_get(app: AppHandle, state: State<'_, AppState>) -> Settings {
    let mut settings = state.settings();
    // The OS is the source of truth for autostart: a user may remove the
    // entry from Task Manager or Login Items without opening Sweep.
    let enabled = autostart::is_enabled();
    if enabled != settings.autostart {
        settings.autostart = enabled;
        state.save_settings(&app, settings.clone());
    }
    settings
}

#[tauri::command]
pub fn settings_save(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> Result<Settings, String> {
    let next = settings.sanitized();
    let previous = state.settings();
    if next.autostart != previous.autostart {
        autostart::set_enabled(next.autostart)
            .map_err(|error| format!("无法更新开机自启: {error}"))?;
    }
    let interval_changed = next.sample_interval != previous.sample_interval;
    let next = state.save_settings(&app, next);
    if interval_changed && state.status_refs() > 0 {
        if next.sample_interval == "off" {
            stop_status_samplers(&app);
        } else if let Ok(cli) = state.cli() {
            start_status_samplers(&app, cli.clone(), next.sample_interval.clone());
        }
    }
    Ok(next)
}

#[tauri::command]
pub async fn app_permissions(state: State<'_, AppState>) -> Result<PermissionsInfo, String> {
    let info = state.cli.as_ref().map(|cli| cli.info()).unwrap_or(CliInfo {
        root: None,
        mole_script: None,
        status_bin: None,
        analyze_bin: None,
        version: None,
    });
    Ok(PermissionsInfo {
        is_admin: cli::is_admin().await,
        full_disk_access: full_disk_access(),
        cli_found: info.mole_script.is_some(),
        cli_version: info.version,
        platform: std::env::consts::OS.to_string(),
    })
}

#[cfg(target_os = "macos")]
fn full_disk_access() -> Option<bool> {
    let home = dirs::home_dir()?;
    // A missing History.db means Safari was never used; that is not a denied
    // read. Only an explicit permission error proves the app lacks access.
    Some(
        match std::fs::File::open(home.join("Library/Safari/History.db")) {
            Ok(_) => true,
            Err(error) => error.kind() != std::io::ErrorKind::PermissionDenied,
        },
    )
}

#[cfg(not(target_os = "macos"))]
fn full_disk_access() -> Option<bool> {
    None
}

#[tauri::command]
pub fn app_open_privacy_settings(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    #[cfg(target_os = "macos")]
    let url = "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";
    #[cfg(windows)]
    let url = "ms-settings:privacy";
    #[cfg(not(any(windows, target_os = "macos")))]
    return Err("当前平台不支持".into());
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn pick_folder() -> Result<Option<String>, String> {
    native::pick_folder().await
}

#[tauri::command]
pub fn whitelist_get() -> WhitelistData {
    prefs::read_whitelist()
}

#[tauri::command]
pub fn whitelist_add(entry: String) -> Result<WhitelistData, String> {
    prefs::add_whitelist_entry(&entry)
}

#[tauri::command]
pub fn whitelist_remove(entry: String) -> Result<WhitelistData, String> {
    prefs::remove_whitelist_entry(&entry)
}

#[tauri::command]
pub async fn app_history(state: State<'_, AppState>, limit: Option<u32>) -> Result<Value, String> {
    let cli = state.cli()?.clone();
    cli::run_history(&cli, limit.unwrap_or(20)).await
}

#[tauri::command]
pub async fn app_history_export(
    app: AppHandle,
    state: State<'_, AppState>,
    limit: Option<u32>,
) -> Result<String, String> {
    let cli = state.cli()?.clone();
    let value = cli::run_history(&cli, limit.unwrap_or(50)).await?;
    let path = downloads_file("sweep-history", "json")?;
    let text = serde_json::to_string_pretty(&value).map_err(|error| error.to_string())?;
    std::fs::write(&path, text).map_err(|error| format!("无法写入历史文件: {error}"))?;
    reveal_path(&app, &path)?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn app_data_dir(app: AppHandle) -> Option<String> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|path| path.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn app_open_data_dir(app: AppHandle) -> Result<(), String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    reveal_path(&app, &dir)
}

#[tauri::command]
pub fn app_diagnostics(app: AppHandle, state: State<'_, AppState>) -> DiagnosticsInfo {
    let info = state.cli.as_ref().map(|cli| cli.info()).unwrap_or(CliInfo {
        root: None,
        mole_script: None,
        status_bin: None,
        analyze_bin: None,
        version: None,
    });
    DiagnosticsInfo {
        app_version: app.package_info().version.to_string(),
        platform: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        cli: info,
        data_dir: app
            .path()
            .app_data_dir()
            .ok()
            .map(|path| path.to_string_lossy().into_owned()),
        log_dir: app
            .path()
            .app_log_dir()
            .ok()
            .map(|path| path.to_string_lossy().into_owned()),
        whitelist_path: prefs::whitelist_path().to_string_lossy().into_owned(),
        settings: state.settings(),
    }
}

#[tauri::command]
pub fn app_export_diagnostics(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let info = app_diagnostics(app.clone(), state);
    let path = downloads_file("sweep-diagnostics", "json")?;
    let text = serde_json::to_string_pretty(&info).map_err(|error| error.to_string())?;
    std::fs::write(&path, text).map_err(|error| format!("无法写入诊断文件: {error}"))?;
    reveal_path(&app, &path)?;
    Ok(path.to_string_lossy().into_owned())
}

fn downloads_file(prefix: &str, extension: &str) -> Result<std::path::PathBuf, String> {
    let dir = dirs::download_dir()
        .or_else(dirs::home_dir)
        .ok_or_else(|| "找不到下载目录".to_string())?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    Ok(dir.join(format!("{prefix}-{stamp}.{extension}")))
}

fn reveal_path(app: &AppHandle, path: &std::path::Path) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .reveal_item_in_dir(path)
        .map_err(|error| error.to_string())
}
