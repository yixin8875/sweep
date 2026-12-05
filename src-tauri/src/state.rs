use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tokio::sync::watch;

use crate::{
    cli,
    types::{AppStats, UninstallApp},
};

#[derive(Default, Serialize, Deserialize)]
struct StateFile {
    #[serde(default)]
    stats: AppStats,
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
    pub last_apps: Mutex<Vec<UninstallApp>>,
    pub clean_preview_cancel: Mutex<Option<watch::Sender<bool>>>,
    pub clean_cancel: Mutex<Option<watch::Sender<bool>>>,
    pub optimize_cancel: Mutex<Option<watch::Sender<bool>>>,
    pub status_cancel: Mutex<Option<watch::Sender<bool>>>,
    pub gpu_cancel: Mutex<Option<watch::Sender<bool>>>,
    pub quitting: AtomicBool,
    pub keep_awake: Mutex<KeepAwake>,
}

impl AppState {
    pub fn new(app: &AppHandle) -> Self {
        let stats = load_stats(app);
        Self {
            cli: cli::discover(app),
            stats: Mutex::new(stats),
            last_apps: Mutex::new(Vec::new()),
            clean_preview_cancel: Mutex::new(None),
            clean_cancel: Mutex::new(None),
            optimize_cancel: Mutex::new(None),
            status_cancel: Mutex::new(None),
            gpu_cancel: Mutex::new(None),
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
        if let Ok(mut stats) = self.stats.lock() {
            stats.cleaned_bytes = stats.cleaned_bytes.saturating_add(bytes);
            save_stats(app, &stats);
        }
    }

    pub fn add_uninstalled(&self, app: &AppHandle) {
        if let Ok(mut stats) = self.stats.lock() {
            stats.uninstalled = stats.uninstalled.saturating_add(1);
            save_stats(app, &stats);
        }
    }

    pub fn add_optimized(&self, app: &AppHandle) {
        if let Ok(mut stats) = self.stats.lock() {
            stats.optimized = stats.optimized.saturating_add(1);
            save_stats(app, &stats);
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
    Some(current.parent()?.join("local.mole.pc.clone").join("state.json"))
}

fn load_stats(app: &AppHandle) -> AppStats {
    let text = std::fs::read_to_string(stats_path(app))
        .ok()
        .or_else(|| legacy_stats_path(app).and_then(|path| std::fs::read_to_string(path).ok()));
    let Some(text) = text else {
        return AppStats::default();
    };
    serde_json::from_str::<StateFile>(&text)
        .map(|file| file.stats)
        .unwrap_or_default()
}

fn save_stats(app: &AppHandle, stats: &AppStats) {
    let path = stats_path(app);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = StateFile { stats: stats.clone() };
    if let Ok(text) = serde_json::to_string_pretty(&file) {
        let _ = std::fs::write(path, text);
    }
}
