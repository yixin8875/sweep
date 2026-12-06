use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStats {
    pub cleaned_bytes: u64,
    pub uninstalled: u64,
    pub optimized: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanItem {
    pub name: String,
    pub size_bytes: u64,
    pub count: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanSection {
    pub name: String,
    pub items: Vec<CleanItem>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanPreview {
    pub run_id: u64,
    pub sections: Vec<CleanSection>,
    pub total_bytes: u64,
    pub item_count: u64,
    pub free_bytes: Option<u64>,
    /// Still scanning; the totals below are not final yet.
    pub partial: bool,
    /// Some directories were skipped because of permissions.
    pub permission_limited: bool,
    pub done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskResult {
    pub ok: bool,
    pub status: String,
    pub exit_code: Option<i32>,
    pub freed_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub output_tail: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct OutputEvent {
    pub stream: &'static str,
    pub line: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Set by uninstall to tell the UI whether the app is already gone
    /// (`Some(true)`) or its interactive uninstaller was only launched
    /// (`Some(false)`). Other commands leave this unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<bool>,
}

impl RunResult {
    pub fn ok() -> Self {
        Self {
            ok: true,
            message: None,
            removed: None,
        }
    }

    pub fn removed(message: impl Into<String>) -> Self {
        Self {
            ok: true,
            message: Some(message.into()),
            removed: Some(true),
        }
    }

    pub fn launched(message: impl Into<String>) -> Self {
        Self {
            ok: true,
            message: Some(message.into()),
            removed: Some(false),
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            message: Some(message.into()),
            removed: None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct TrashResult {
    pub path: String,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DiskUsage {
    pub total: u64,
    pub free: u64,
    pub used: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuSample {
    pub usage: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_used_mb: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_total_mb: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HardwareExtra {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu_clock_ghz: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_usage: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_memory_used_mb: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_memory_total_mb: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliInfo {
    pub root: Option<String>,
    pub mole_script: Option<String>,
    pub status_bin: Option<String>,
    pub analyze_bin: Option<String>,
    pub version: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UninstallApp {
    pub name: String,
    pub id: String,
    pub source: String,
    pub version: Option<String>,
    pub publisher: Option<String>,
    pub path: Option<String>,
    pub size: Option<String>,
    #[serde(rename = "size_bytes")]
    pub size_bytes: Option<u64>,
    pub icon: Option<String>,
    #[serde(rename = "uninstallString", skip_serializing_if = "Option::is_none")]
    pub uninstall_string: Option<String>,
    #[serde(rename = "iconSource", skip_serializing_if = "Option::is_none")]
    pub icon_source: Option<String>,
    /// Present when Sweep can list the app but cannot start its uninstaller.
    #[serde(
        default,
        rename = "unsupportedReason",
        skip_serializing_if = "Option::is_none"
    )]
    pub unsupported_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UpdateItem {
    pub name: String,
    pub id: String,
    pub current: String,
    pub available: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatesPayload {
    pub items: Vec<UpdateItem>,
    pub tool: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IconPayload {
    pub id: String,
    pub icon: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ProcessRef {
    pub pid: u32,
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CleanOptions {
    pub system: bool,
    pub game_media: bool,
    pub gpu_shaders: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub clean: CleanOptions,
    pub sample_interval: String,
    pub autostart: bool,
    pub notify: bool,
    pub sfc_policy: String,
    pub language: String,
    pub onboarded: bool,
    /// Opt-in: scan and clean registry keys left by uninstalled apps.
    pub registry_leftovers: bool,
    /// Check GitHub Releases for a newer version on launch.
    pub auto_check_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            clean: CleanOptions::default(),
            sample_interval: "1s".to_string(),
            autostart: false,
            notify: true,
            sfc_policy: "skip".to_string(),
            language: "zh".to_string(),
            onboarded: false,
            registry_leftovers: false,
            auto_check_updates: true,
        }
    }
}

impl Settings {
    /// Keep only values the rest of the app knows how to act on.
    pub fn sanitized(mut self) -> Self {
        if !matches!(self.sample_interval.as_str(), "1s" | "2s" | "5s" | "off") {
            self.sample_interval = "1s".to_string();
        }
        if !matches!(self.sfc_policy.as_str(), "skip" | "ask") {
            self.sfc_policy = "skip".to_string();
        }
        if self.language != "zh" {
            self.language = "zh".to_string();
        }
        self
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WhitelistData {
    pub path: String,
    pub entries: Vec<String>,
    pub exists: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionsInfo {
    pub is_admin: bool,
    /// `None` when the platform has no equivalent check.
    pub full_disk_access: Option<bool>,
    pub cli_found: bool,
    pub cli_version: Option<String>,
    pub platform: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeProgress {
    pub id: String,
    pub name: String,
    pub index: usize,
    pub total: usize,
    /// running | succeeded | failed | cancelled | skipped
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub needs_restart: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeItemResult {
    pub id: String,
    pub name: String,
    pub ok: bool,
    /// succeeded | failed | cancelled | skipped
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub needs_restart: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradePayload {
    pub ok: bool,
    pub cancelled: bool,
    pub items: Vec<UpgradeItemResult>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    /// downloading | installing
    pub phase: String,
    pub downloaded: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeftoverItem {
    pub path: String,
    pub size_bytes: u64,
    /// file | registry
    pub source: String,
    /// cache | support | preferences | state | logs | registry
    pub kind: String,
    /// high | medium
    pub confidence: String,
    pub needs_admin: bool,
    pub trashable: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeftoverPayload {
    pub app: String,
    pub items: Vec<LeftoverItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registry_error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowPlacement {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsInfo {
    pub app_version: String,
    pub platform: String,
    pub arch: String,
    pub cli: CliInfo,
    pub data_dir: Option<String>,
    pub log_dir: Option<String>,
    pub whitelist_path: String,
    pub settings: Settings,
}
