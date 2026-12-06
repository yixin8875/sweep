use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::watch;

use crate::{
    cli, task,
    types::{AppStats, Settings, UninstallApp, UpdateItem, WindowPlacement},
};

const STATE_VERSION: u32 = 2;

#[derive(Serialize, Deserialize)]
struct StateFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    stats: AppStats,
    #[serde(default)]
    settings: Settings,
    #[serde(default)]
    window: Option<WindowPlacement>,
}

pub enum KeepAwake {
    Off,
    #[cfg(windows)]
    Windows,
    #[cfg(target_os = "macos")]
    Mac(std::process::Child),
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS};
            let _ = SetThreadExecutionState(ES_CONTINUOUS);
        }
        #[cfg(target_os = "macos")]
        if let KeepAwake::Mac(child) = self {
            let _ = child.kill();
        }
    }
}

pub struct AppState {
    pub cli: Option<cli::CliPaths>,
    pub stats: Mutex<AppStats>,
    pub settings: Mutex<Settings>,
    pub last_updates: Mutex<Vec<UpdateItem>>,
    window: Mutex<Option<WindowPlacement>>,
    last_window_save: AtomicU64,
    pub last_apps: Mutex<Vec<UninstallApp>>,
    /// Apps whose uninstaller was started but that are still present in the
    /// list. They only count once a later refresh can no longer find them.
    pending_uninstalls: Mutex<Vec<(String, String)>>,
    /// Registry keys from the most recent leftover scan. Deletion only accepts
    /// keys the user was actually shown, so a compromised renderer cannot ask
    /// the backend to remove an arbitrary registry subtree.
    registry_candidates: Mutex<HashSet<String>>,
    /// File paths from the most recent leftover scan, used the same way.
    leftover_candidates: Mutex<HashSet<String>>,
    pub analyze_cancel: Mutex<Option<watch::Sender<bool>>>,
    pub clean_preview_cancel: Mutex<Option<watch::Sender<bool>>>,
    pub clean_cancel: Mutex<Option<watch::Sender<bool>>>,
    pub optimize_cancel: Mutex<Option<watch::Sender<bool>>>,
    pub upgrade_cancel: Mutex<Option<watch::Sender<bool>>>,
    pub status_cancel: Mutex<Option<watch::Sender<bool>>>,
    pub gpu_cancel: Mutex<Option<watch::Sender<bool>>>,
    /// How many visible surfaces currently want live status sampling.
    status_refs: AtomicUsize,
    /// Bumped on every acquire so a pending delayed stop can be cancelled.
    status_epoch: AtomicU64,
    status_running: AtomicBool,
    /// 0 = unknown, 1 = GPU sampling supported, 2 = no supported GPU.
    gpu_state: AtomicU8,
    pub tasks: Arc<task::TaskManager>,
    preview_seq: AtomicU64,
    pub quitting: AtomicBool,
    pub keep_awake: Mutex<KeepAwake>,
}

impl AppState {
    pub fn new(app: &AppHandle) -> Self {
        let (stats, settings, window) = load_state(app);
        Self {
            cli: cli::discover(app),
            stats: Mutex::new(stats),
            settings: Mutex::new(settings),
            last_updates: Mutex::new(Vec::new()),
            window: Mutex::new(window),
            last_window_save: AtomicU64::new(0),
            last_apps: Mutex::new(Vec::new()),
            pending_uninstalls: Mutex::new(Vec::new()),
            registry_candidates: Mutex::new(HashSet::new()),
            leftover_candidates: Mutex::new(HashSet::new()),
            analyze_cancel: Mutex::new(None),
            clean_preview_cancel: Mutex::new(None),
            clean_cancel: Mutex::new(None),
            optimize_cancel: Mutex::new(None),
            upgrade_cancel: Mutex::new(None),
            status_cancel: Mutex::new(None),
            gpu_cancel: Mutex::new(None),
            status_refs: AtomicUsize::new(0),
            status_epoch: AtomicU64::new(0),
            status_running: AtomicBool::new(false),
            gpu_state: AtomicU8::new(0),
            tasks: Arc::new(task::TaskManager::new()),
            preview_seq: AtomicU64::new(0),
            quitting: AtomicBool::new(false),
            keep_awake: Mutex::new(KeepAwake::Off),
        }
    }

    pub fn cli(&self) -> Result<&cli::CliPaths, String> {
        self.cli.as_ref().ok_or_else(|| {
            "找不到 Mole CLI。请确认 resources/mole-cli 或 resources/mole-cli-macos 已随应用打包。"
                .to_string()
        })
    }

    pub fn next_preview_id(&self) -> u64 {
        self.preview_seq.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn settings(&self) -> Settings {
        self.settings
            .lock()
            .map(|settings| settings.clone())
            .unwrap_or_default()
    }

    /// Persist settings together with the current stats so neither save
    /// overwrites the other. Returns the sanitized settings actually stored.
    pub fn save_settings(&self, app: &AppHandle, settings: Settings) -> Settings {
        let settings = settings.sanitized();
        if let Ok(mut guard) = self.settings.lock() {
            *guard = settings.clone();
        }
        let stats = self
            .stats
            .lock()
            .map(|stats| stats.clone())
            .unwrap_or_default();
        save_state(app, &stats, &settings, &self.window_placement());
        let _ = app.emit("settings:updated", &settings);
        settings
    }

    pub fn window_placement(&self) -> Option<WindowPlacement> {
        self.window.lock().ok().and_then(|guard| guard.clone())
    }

    /// Remember the main window geometry. Moves and resizes fire often while
    /// dragging, so non-forced saves are limited to one per second.
    pub fn save_window(&self, app: &AppHandle, placement: WindowPlacement, force: bool) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or(0);
        let last = self.last_window_save.load(Ordering::Relaxed);
        if !force && now.saturating_sub(last) < 1_000 {
            return;
        }
        self.last_window_save.store(now, Ordering::Relaxed);
        if let Ok(mut guard) = self.window.lock() {
            *guard = Some(placement.clone());
        }
        let stats = self
            .stats
            .lock()
            .map(|stats| stats.clone())
            .unwrap_or_default();
        save_state(app, &stats, &self.settings(), &Some(placement));
    }

    /// Register a visible surface that needs live status samples. Returns the
    /// new reference count.
    pub fn acquire_status(&self) -> usize {
        self.status_epoch.fetch_add(1, Ordering::SeqCst);
        self.status_refs.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Unregister a surface. Returns the remaining reference count.
    pub fn release_status(&self) -> usize {
        let mut current = self.status_refs.load(Ordering::SeqCst);
        loop {
            if current == 0 {
                return 0;
            }
            match self.status_refs.compare_exchange(
                current,
                current - 1,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => return current - 1,
                Err(next) => current = next,
            }
        }
    }

    pub fn status_refs(&self) -> usize {
        self.status_refs.load(Ordering::SeqCst)
    }

    pub fn status_epoch(&self) -> u64 {
        self.status_epoch.load(Ordering::SeqCst)
    }

    pub fn status_running(&self) -> bool {
        self.status_running.load(Ordering::SeqCst)
    }

    pub fn set_status_running(&self, running: bool) {
        self.status_running.store(running, Ordering::SeqCst);
    }

    /// 0 = unknown, 1 = supported, 2 = unsupported. Probed once per app run.
    pub fn gpu_state(&self) -> u8 {
        self.gpu_state.load(Ordering::SeqCst)
    }

    pub fn set_gpu_state(&self, state: u8) {
        self.gpu_state.store(state, Ordering::SeqCst);
    }

    pub fn set_quitting(&self) {
        self.quitting.store(true, Ordering::SeqCst);
    }

    pub fn is_quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }

    pub fn set_keep_awake(&self, on: bool) -> bool {
        let mut guard = match self.keep_awake.lock() {
            Ok(guard) => guard,
            Err(_) => return false,
        };
        if on {
            if !matches!(*guard, KeepAwake::Off) {
                return true;
            }
            *guard = start_keep_awake();
            !matches!(*guard, KeepAwake::Off)
        } else {
            *guard = KeepAwake::Off;
            true
        }
    }

    pub fn keep_awake_enabled(&self) -> bool {
        self.keep_awake
            .lock()
            .map(|guard| !matches!(*guard, KeepAwake::Off))
            .unwrap_or(false)
    }

    pub fn add_cleaned(&self, app: &AppHandle, bytes: u64) {
        self.update_stats(app, |stats| {
            stats.cleaned_bytes = stats.cleaned_bytes.saturating_add(bytes);
        });
    }

    pub fn add_uninstalled(&self, app: &AppHandle, count: u64) {
        self.update_stats(app, |stats| {
            stats.uninstalled = stats.uninstalled.saturating_add(count);
        });
    }

    pub fn add_optimized(&self, app: &AppHandle) {
        self.update_stats(app, |stats| {
            stats.optimized = stats.optimized.saturating_add(1);
        });
    }

    /// Remember an app whose uninstaller was launched. The counter only moves
    /// once `reconcile_uninstalls` can no longer find it in a fresh list, so
    /// cancelling the vendor uninstaller does not inflate the total.
    pub fn mark_uninstall_pending(&self, app: &UninstallApp) {
        if let Ok(mut pending) = self.pending_uninstalls.lock() {
            if !pending.iter().any(|(id, name)| {
                (!app.id.is_empty() && id == &app.id) || name.eq_ignore_ascii_case(&app.name)
            }) {
                pending.push((app.id.clone(), app.name.clone()));
            }
        }
    }

    pub fn reconcile_uninstalls(&self, app: &AppHandle, apps: &[UninstallApp]) {
        let removed = {
            let Ok(mut pending) = self.pending_uninstalls.lock() else {
                return;
            };
            let mut removed = 0u64;
            pending.retain(|(id, name)| {
                let still_present = apps.iter().any(|entry| {
                    (!id.is_empty() && &entry.id == id) || entry.name.eq_ignore_ascii_case(name)
                });
                if !still_present {
                    removed += 1;
                }
                still_present
            });
            removed
        };
        if removed > 0 {
            self.add_uninstalled(app, removed);
        }
    }

    /// Remember the registry keys returned by the latest leftover scan.
    pub fn set_registry_candidates(&self, keys: impl IntoIterator<Item = String>) {
        let keys = keys.into_iter().map(|key| registry_key_id(&key)).collect();
        if let Ok(mut guard) = self.registry_candidates.lock() {
            *guard = keys;
        }
    }

    /// Split requested keys into the ones from the latest scan and everything
    /// else. Registry deletion must never range beyond what the user saw.
    pub fn take_registry_candidates(&self, keys: Vec<String>) -> (Vec<String>, Vec<String>) {
        let Ok(guard) = self.registry_candidates.lock() else {
            return (Vec::new(), keys);
        };
        let mut allowed = Vec::new();
        let mut rejected = Vec::new();
        for key in keys {
            if guard.contains(&registry_key_id(&key)) {
                allowed.push(key);
            } else {
                rejected.push(key);
            }
        }
        (allowed, rejected)
    }

    /// Remember the file paths returned by the latest leftover scan.
    pub fn set_leftover_candidates(&self, paths: impl IntoIterator<Item = String>) {
        let paths = paths.into_iter().map(|path| path_id(&path)).collect();
        if let Ok(mut guard) = self.leftover_candidates.lock() {
            *guard = paths;
        }
    }

    /// Split requested paths into the ones from the latest scan and everything
    /// else, so leftovers can only trash what the user reviewed.
    pub fn take_leftover_candidates(&self, paths: Vec<String>) -> (Vec<String>, Vec<String>) {
        let Ok(guard) = self.leftover_candidates.lock() else {
            return (Vec::new(), paths);
        };
        let mut allowed = Vec::new();
        let mut rejected = Vec::new();
        for path in paths {
            if guard.contains(&path_id(&path)) {
                allowed.push(path);
            } else {
                rejected.push(path);
            }
        }
        (allowed, rejected)
    }

    fn update_stats(&self, app: &AppHandle, update: impl FnOnce(&mut AppStats)) {
        let snapshot = match self.stats.lock() {
            Ok(mut stats) => {
                update(&mut stats);
                Some(stats.clone())
            }
            Err(_) => None,
        };
        if let Some(stats) = snapshot {
            save_state(app, &stats, &self.settings(), &self.window_placement());
            let _ = app.emit("stats:updated", stats);
        }
    }
}

fn start_keep_awake() -> KeepAwake {
    #[cfg(windows)]
    {
        use windows::Win32::System::Power::{
            SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
        };
        let flags = ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED;
        let previous = unsafe { SetThreadExecutionState(flags) };
        if previous.0 == 0 {
            KeepAwake::Off
        } else {
            KeepAwake::Windows
        }
    }

    #[cfg(target_os = "macos")]
    {
        use std::process::{Command, Stdio};
        match Command::new("caffeinate")
            .args(["-dimsu"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => KeepAwake::Mac(child),
            Err(_) => KeepAwake::Off,
        }
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        KeepAwake::Off
    }
}

pub fn cancel_slot(slot: &Mutex<Option<watch::Sender<bool>>>) {
    if let Ok(mut guard) = slot.lock() {
        if let Some(sender) = guard.take() {
            let _ = sender.send(true);
        }
    }
}

pub fn start_cancel(slot: &Mutex<Option<watch::Sender<bool>>>) -> watch::Receiver<bool> {
    cancel_slot(slot);
    let (sender, receiver) = watch::channel(false);
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(sender);
    }
    receiver
}

fn stats_path(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("state.json")
}

/// Stats used to live under the old "Mole" identifier. Read them once so the
/// rename does not reset the user's totals; the next save writes the new path.
fn legacy_stats_path(app: &AppHandle) -> Option<PathBuf> {
    let current = app.path().app_data_dir().ok()?;
    Some(
        current
            .parent()?
            .join("local.mole.pc.clone")
            .join("state.json"),
    )
}

fn load_state(app: &AppHandle) -> (AppStats, Settings, Option<WindowPlacement>) {
    let text = std::fs::read_to_string(stats_path(app))
        .ok()
        .or_else(|| legacy_stats_path(app).and_then(|path| std::fs::read_to_string(path).ok()));
    let Some(text) = text else {
        return (AppStats::default(), Settings::default(), None);
    };
    serde_json::from_str::<StateFile>(&text)
        .map(|file| (file.stats, file.settings.sanitized(), file.window))
        .unwrap_or_default()
}

fn save_state(
    app: &AppHandle,
    stats: &AppStats,
    settings: &Settings,
    window: &Option<WindowPlacement>,
) {
    let path = stats_path(app);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = StateFile {
        version: STATE_VERSION,
        stats: stats.clone(),
        settings: settings.clone(),
        window: window.clone(),
    };
    if let Ok(text) = serde_json::to_string_pretty(&file) {
        let _ = write_atomic(&path, text.as_bytes());
    }
}

/// Write through a sibling temp file so a crash mid-write cannot leave a
/// truncated state/whitelist file behind.
pub fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, bytes)?;
    if let Err(error) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(error);
    }
    Ok(())
}

fn registry_key_id(key: &str) -> String {
    key.trim().replace('/', "\\").to_ascii_lowercase()
}

fn path_id(path: &str) -> String {
    let trimmed = path.trim().trim_end_matches(['\\', '/']);
    #[cfg(windows)]
    {
        trimmed.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        trimmed.to_string()
    }
}
