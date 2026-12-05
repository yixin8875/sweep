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
    pub sections: Vec<CleanSection>,
    pub total_bytes: u64,
    pub item_count: u64,
    pub free_bytes: Option<u64>,
    pub partial: bool,
    pub done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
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
}

impl RunResult {
    pub fn ok() -> Self {
        Self { ok: true, message: None }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self { ok: false, message: Some(message.into()) }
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
pub struct IconPayload {
    pub id: String,
    pub icon: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ProcessRef {
    pub pid: u32,
    pub name: String,
}

