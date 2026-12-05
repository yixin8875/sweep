use std::{
    collections::HashMap,
    env,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Mutex,
    time::Duration,
};

#[cfg(target_os = "macos")]
use std::collections::HashSet;
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicU64, Ordering};

use base64::{engine::general_purpose::STANDARD, Engine};
use once_cell::sync::Lazy;
use regex::Regex;
#[cfg(target_os = "macos")]
use serde_json::json;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command},
    time::timeout,
};

use crate::types::{
    CliInfo, CleanItem, CleanPreview, CleanSection, DiskUsage, HardwareExtra, IconPayload,
    OutputEvent, ProcessRef, RunResult, TrashResult, UninstallApp, UpdateItem,
};

static ANSI_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"\x1B\[[0-9;?]*[ -/]*[@-~]|\x1B\][^\x07]*\x07").expect("ansi regex")
});
static WIN_ITEM_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^\s*(.*?)\s*\((?:(\d+)\s+items?,\s*)?([\d.]+)\s*([KMGT]?B)\s+dry\)")
        .expect("windows dry item regex")
});
static POTENTIAL_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)Potential space:\s*([\d.]+)\s*([KMGT]?B)(?:\+)?(?:\s*(?:\||·)\s*(?:Items:\s*)?(\d+)\s*(?:items?)?)?",
    )
    .expect("potential regex")
});
static FREE_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)Free space:\s*([\d.]+)\s*([KMGT]?B)").expect("free regex")
});
static SIZE_TAIL_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)([\d.]+)\s*([KMGT]?B)\s*$").expect("size tail regex"));
static COUNT_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)(\d+)\s+(?:items?|files?|dirs?|directories|projects?)")
        .expect("count regex")
});
static MAC_WOULD_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^\s*(.*?)\s*·\s*would (?:free|clean)\s+(?:about\s+)?([\d.]+)\s*([KMGT]?B)")
        .expect("mac would regex")
});
#[cfg(target_os = "macos")]
static SIZE_TEXT_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)([\d.]+)\s*([KMGT]?B)").expect("size text regex"));
static COLS_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\s{2,}").expect("column split regex"));

static APP_ICON_CACHE: Lazy<Mutex<HashMap<String, Option<String>>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));
static PROCESS_ICON_CACHE: Lazy<Mutex<HashMap<String, Option<String>>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));
static HARDWARE_CACHE: Lazy<Mutex<Option<HardwareExtra>>> = Lazy::new(|| Mutex::new(None));
#[cfg(target_os = "macos")]
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

const PRELUDE: &str = "$ProgressPreference='SilentlyContinue';[Console]::OutputEncoding=[System.Text.Encoding]::UTF8;$OutputEncoding=[System.Text.Encoding]::UTF8;";

#[derive(Clone, Debug)]
pub struct CliPaths {
    pub root: PathBuf,
    pub mole_script: PathBuf,
    pub status_bin: PathBuf,
    pub analyze_bin: PathBuf,
    pub version: Option<String>,
}

pub fn strip_ansi(text: &str) -> String {
    ANSI_RE.replace_all(text, "").into_owned()
}

fn size_to_bytes(value: &str, unit: &str) -> u64 {
    let n: f64 = value.parse().unwrap_or(0.0);
    let factor = match unit.to_uppercase().as_str() {
        "KB" => 1024_f64,
        "MB" => 1024_f64 * 1024.0,
        "GB" => 1024_f64 * 1024.0 * 1024.0,
        "TB" => 1024_f64 * 1024.0 * 1024.0 * 1024.0,
        _ => 1.0,
    };
    (n * factor).round() as u64
}

fn clean_label(raw: &str) -> String {
    let mut s = strip_ansi(raw)
        .trim()
        .trim_start_matches('\u{feff}')
        .trim()
        .to_string();
    while let Some(ch) = s.chars().next() {
        if !ch.is_alphanumeric() && ch != '~' && ch != '/' && ch != '.' {
            s = s[ch.len_utf8()..].to_string();
        } else {
            break;
        }
    }
    s.trim().to_string()
}

fn is_noise(label: &str) -> bool {
    label.contains('<')
        || label.contains('>')
        || label.contains('"')
        || label.contains("N=")
        || label.contains("RefId=")
        || label.contains("BackgroundColor")
}

fn is_meta(label: &str) -> bool {
    let lower = label.to_lowercase();
    [
        "clean your windows",
        "clean your mac",
        "dry run mode",
        "microsoft windows",
        "potential space",
        "detailed file list",
        "free space",
        "dry run complete",
        "cleanup complete",
        "removed:",
        "no significant",
        "no additional",
        "nothing to tidy",
        "running in non-interactive",
        "system-level cleanup",
        "user-level cleanup",
        "admin access",
        "summary",
        "categories",
        "items:",
        "would apply",
        "optimization",
        "system optimization",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
}

fn mac_dry_line(raw: &str) -> Option<(String, u64, u64)> {
    let lower = raw.to_lowercase();
    if let Some(pos) = lower.rfind(" dry") {
        let prefix = raw[..pos].trim_end();
        if !prefix.contains('·') {
            return None;
        }
        let capture = SIZE_TAIL_RE.captures(prefix)?;
        let size = size_to_bytes(capture.get(1)?.as_str(), capture.get(2)?.as_str());
        let before = &prefix[..capture.get(0)?.start()];
        let label = clean_label(before.split('·').next()?.trim());
        if label.is_empty() || is_meta(&label) || is_noise(&label) {
            return None;
        }
        let count = COUNT_RE
            .captures(before)
            .and_then(|c| c.get(1))
            .and_then(|m| m.as_str().parse::<u64>().ok())
            .unwrap_or(0);
        return Some((label, size, count));
    }

    let capture = MAC_WOULD_RE.captures(raw)?;
    let label = clean_label(capture.get(1)?.as_str());
    if label.is_empty() || is_meta(&label) || is_noise(&label) {
        return None;
    }
    let size = size_to_bytes(capture.get(2)?.as_str(), capture.get(3)?.as_str());
    Some((label, size, 0))
}

pub fn parse_clean_preview(text: &str, done: bool, error: Option<String>) -> CleanPreview {
    let clean = strip_ansi(text).replace('\r', "");
    let mut sections: Vec<CleanSection> = Vec::new();
    let mut current: Option<usize> = None;
    let mut item_count = 0_u64;
    let mut computed = 0_u64;
    let mut free_bytes: Option<u64> = None;

    for raw in clean.split('\n') {
        let line = raw.trim_end();
        if line.trim().is_empty() {
            continue;
        }

        if let Some(capture) = FREE_RE.captures(line) {
            free_bytes = Some(size_to_bytes(
                capture.get(1).map(|m| m.as_str()).unwrap_or("0"),
                capture.get(2).map(|m| m.as_str()).unwrap_or("B"),
            ));
        }

        if let Some(capture) = WIN_ITEM_RE.captures(line) {
            let label = clean_label(capture.get(1).map(|m| m.as_str()).unwrap_or(""));
            if is_noise(&label) {
                continue;
            }
            let name = if label.is_empty() { "缓存".to_string() } else { label };
            let bytes = size_to_bytes(
                capture.get(3).map(|m| m.as_str()).unwrap_or("0"),
                capture.get(4).map(|m| m.as_str()).unwrap_or("B"),
            );
            let count = capture
                .get(2)
                .and_then(|m| m.as_str().parse::<u64>().ok())
                .unwrap_or(1);
            let index = current.unwrap_or_else(|| {
                sections.push(CleanSection { name: "其他".into(), items: Vec::new() });
                sections.len() - 1
            });
            sections[index].items.push(CleanItem { name, size_bytes: bytes, count });
            item_count += count;
            computed += bytes;
            continue;
        }

        if let Some((name, bytes, count)) = mac_dry_line(line) {
            let index = current.unwrap_or_else(|| {
                sections.push(CleanSection { name: "其他".into(), items: Vec::new() });
                sections.len() - 1
            });
            sections[index].items.push(CleanItem { name, size_bytes: bytes, count });
            item_count += count.max(1);
            computed += bytes;
            continue;
        }

        if !raw.chars().next().map(|c| c.is_whitespace()).unwrap_or(true) {
            let label = clean_label(raw);
            if !label.is_empty()
                && !is_meta(&label)
                && !is_noise(&label)
                && label.chars().count() <= 70
                && !label.contains('|')
                && !label.contains('(')
                && !label.contains('·')
                && !label.starts_with('#')
                && !label.starts_with('=')
            {
                sections.push(CleanSection { name: label, items: Vec::new() });
                current = Some(sections.len() - 1);
            }
        }
    }

    let mut total_bytes = computed;
    let mut summary_count = item_count;
    if let Some(capture) = POTENTIAL_RE.captures(&clean) {
        total_bytes = size_to_bytes(
            capture.get(1).map(|m| m.as_str()).unwrap_or("0"),
            capture.get(2).map(|m| m.as_str()).unwrap_or("B"),
        );
        if let Some(count) = capture.get(3) {
            summary_count = count.as_str().parse::<u64>().unwrap_or(summary_count);
        }
    }

    let merged = sections
        .into_iter()
        .filter(|section| !section.items.is_empty())
        .map(|section| {
            let mut order: Vec<String> = Vec::new();
            let mut by_name: HashMap<String, CleanItem> = HashMap::new();
            for item in section.items {
                if let Some(existing) = by_name.get_mut(&item.name) {
                    existing.size_bytes += item.size_bytes;
                    existing.count += item.count;
                } else {
                    order.push(item.name.clone());
                    by_name.insert(item.name.clone(), item);
                }
            }
            let items = order
                .into_iter()
                .filter_map(|name| by_name.remove(&name))
                .collect();
            CleanSection { name: section.name, items }
        })
        .collect::<Vec<_>>();

    let failed = error.is_some();
    CleanPreview {
        sections: merged,
        total_bytes: if failed { 0 } else { total_bytes },
        item_count: if failed { 0 } else { summary_count },
        free_bytes,
        partial: !done,
        done,
        error,
    }
}

pub fn resources_dir(app: &AppHandle) -> PathBuf {
    if let Ok(value) = env::var("MOLE_RESOURCES") {
        return strip_verbatim(PathBuf::from(value));
    }
    if cfg!(debug_assertions) {
        if let Some(root) = Path::new(env!("CARGO_MANIFEST_DIR")).parent() {
            return root.join("resources");
        }
    }
    strip_verbatim(
        app.path()
            .resource_dir()
            .unwrap_or_else(|_| PathBuf::from(".")),
    )
}

/// Tauri returns canonical Windows paths prefixed with `\\?\`. PowerShell's
/// Join-Path (used by mole.ps1 to locate its bin directory) rejects those,
/// so hand the CLI a plain drive path.
fn strip_verbatim(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path
}

pub fn discover(app: &AppHandle) -> Option<CliPaths> {
    let resources = resources_dir(app);

    #[cfg(windows)]
    {
        let root = resources.join("mole-cli");
        let mole_script = root.join("mole.ps1");
        if !mole_script.exists() {
            return None;
        }
        let status_bin = root.join("bin").join("status.exe");
        let analyze_bin = root.join("bin").join("analyze.exe");
        let version = std::fs::read_to_string(root.join("VERSION")).ok();
        return Some(CliPaths {
            root,
            mole_script,
            status_bin,
            analyze_bin,
            version,
        });
    }

    #[cfg(target_os = "macos")]
    {
        let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
        let root = resources.join("mole-cli-macos").join(arch);
        let mole_script = root.join("mole");
        if !mole_script.exists() {
            return None;
        }
        ensure_macos_exec(&root);
        let status_bin = root.join("bin").join("status-go");
        let analyze_bin = root.join("bin").join("analyze-go");
        let version = std::fs::read_to_string(root.join("VERSION")).ok();
        return Some(CliPaths {
            root,
            mole_script,
            status_bin,
            analyze_bin,
            version,
        });
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = resources;
        None
    }
}

impl CliPaths {
    pub fn info(&self) -> CliInfo {
        CliInfo {
            root: Some(self.root.to_string_lossy().into_owned()),
            mole_script: Some(self.mole_script.to_string_lossy().into_owned()),
            status_bin: if self.status_bin.exists() {
                Some(self.status_bin.to_string_lossy().into_owned())
            } else {
                None
            },
            analyze_bin: if self.analyze_bin.exists() {
                Some(self.analyze_bin.to_string_lossy().into_owned())
            } else {
                None
            },
            version: self.version.clone(),
        }
    }
}

#[cfg(target_os = "macos")]
fn ensure_macos_exec(root: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut targets = vec![root.join("mole"), root.join("mo")];
    if let Ok(entries) = std::fs::read_dir(root.join("bin")) {
        for entry in entries.flatten() {
            targets.push(entry.path());
        }
    }
    for target in targets {
        if let Ok(meta) = std::fs::metadata(&target) {
            let mut permissions = meta.permissions();
            permissions.set_mode(0o755);
            let _ = std::fs::set_permissions(&target, permissions);
        }
    }
}

fn ps_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn encode_ps(script: &str) -> String {
    let full = format!("{PRELUDE}{script}");
    let mut bytes = Vec::with_capacity(full.len() * 2);
    for unit in full.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    STANDARD.encode(bytes)
}

fn spawn_mole(cli: &CliPaths, args: &[&str], piped_stdin: bool) -> std::io::Result<Child> {
    #[cfg(windows)]
    {
        let quoted = args.iter().map(|arg| ps_quote(arg)).collect::<Vec<_>>().join(" ");
        let script = format!(
            "& {} {}; exit $LASTEXITCODE",
            ps_quote(&cli.mole_script.to_string_lossy()),
            quoted
        );
        let encoded = encode_ps(&script);
        let mut command = Command::new("powershell.exe");
        command
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-EncodedCommand",
                &encoded,
            ])
            .current_dir(&cli.root)
            .env("MOLE_NO_UPDATE_CHECK", "1")
            .env("NO_COLOR", "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if piped_stdin {
            command.stdin(Stdio::piped());
        } else {
            command.stdin(Stdio::null());
        }
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        return command.spawn();
    }

    #[cfg(target_os = "macos")]
    {
        let mut command = Command::new("/bin/bash");
        command
            .arg(&cli.mole_script)
            .args(args)
            .current_dir(&cli.root)
            .env("MOLE_NO_UPDATE_CHECK", "1")
            .env("NO_COLOR", "1")
            .env("TERM", "dumb")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if piped_stdin {
            command.stdin(Stdio::piped());
        } else {
            command.stdin(Stdio::null());
        }
        return command.spawn();
    }

    #[allow(unreachable_code)]
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "unsupported platform",
    ))
}

fn spawn_status(cli: &CliPaths) -> std::io::Result<Child> {
    let mut command = Command::new(&cli.status_bin);
    command
        .args(["--watch", "--interval=1s"])
        .current_dir(&cli.root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    command.spawn()
}

fn spawn_analyze(cli: &CliPaths, target: Option<&str>) -> std::io::Result<Child> {
    let mut command = Command::new(&cli.analyze_bin);
    command.arg("--json");
    if let Some(target) = target {
        command.arg(target);
    }
    command
        .current_dir(&cli.root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    command.spawn()
}

async fn run_program(program: &str, args: &[&str], timeout_ms: u64) -> Result<String, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let output = timeout(Duration::from_millis(timeout_ms), command.output())
        .await
        .map_err(|_| format!("{program} timed out"))?
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if stderr.is_empty() {
            format!("{program} exited with {:?}", output.status.code())
        } else {
            stderr
        })
    }
}

async fn run_powershell(script: &str, timeout_ms: u64) -> Result<String, String> {
    let encoded = encode_ps(script);
    run_program(
        "powershell.exe",
        &[
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &encoded,
        ],
        timeout_ms,
    )
    .await
}

async fn run_cli_capture(cli: &CliPaths, args: &[&str], timeout_ms: u64) -> Result<String, String> {
    let child = spawn_mole(cli, args, false).map_err(|error| error.to_string())?;
    let output = timeout(Duration::from_millis(timeout_ms), child.wait_with_output())
        .await
        .map_err(|_| "Mole CLI timed out".to_string())?
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let stderr = strip_ansi(&String::from_utf8_lossy(&output.stderr)).trim().to_string();
        Err(if stderr.is_empty() {
            "Mole CLI failed".to_string()
        } else {
            stderr
        })
    }
}

pub fn disk_usage(target: &str) -> Option<DiskUsage> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let wanted = Path::new(target);
    let canonical = wanted.canonicalize().unwrap_or_else(|_| wanted.to_path_buf());
    let mut best: Option<&sysinfo::Disk> = None;
    for disk in disks.list() {
        let mount = disk.mount_point();
        if canonical.starts_with(mount)
            && best
                .map(|current| mount.as_os_str().len() > current.mount_point().as_os_str().len())
                .unwrap_or(true)
        {
            best = Some(disk);
        }
    }
    let disk = best.or_else(|| disks.list().iter().max_by_key(|disk| disk.total_space()))?;
    let total = disk.total_space();
    let free = disk.available_space();
    Some(DiskUsage {
        total,
        free,
        used: total.saturating_sub(free),
    })
}

fn home_free_bytes() -> Option<u64> {
    let home = dirs::home_dir()?;
    disk_usage(&home.to_string_lossy()).map(|usage| usage.free)
}

#[cfg(target_os = "macos")]
fn parse_size_text(text: &str) -> Option<u64> {
    let value = text.trim().replace(',', "");
    if value.is_empty()
        || value.eq_ignore_ascii_case("n/a")
        || value.eq_ignore_ascii_case("unknown")
    {
        return None;
    }
    let capture = SIZE_TEXT_RE.captures(&value)?;
    Some(size_to_bytes(capture.get(1)?.as_str(), capture.get(2)?.as_str()))
}

fn json_array(value: &str) -> Option<Vec<Value>> {
    let clean = strip_ansi(value).replace('\u{feff}', "");
    let start = clean.find('[')?;
    let end = clean.rfind(']')?;
    if end <= start {
        return None;
    }
    serde_json::from_str::<Vec<Value>>(&clean[start..=end]).ok()
}

fn json_value_from_text(value: &str) -> Option<Value> {
    let clean = strip_ansi(value).replace('\u{feff}', "");
    for (open, close) in [('[', ']'), ('{', '}')] {
        if let (Some(start), Some(end)) = (clean.find(open), clean.rfind(close)) {
            if end > start {
                if let Ok(parsed) = serde_json::from_str::<Value>(&clean[start..=end]) {
                    return Some(parsed);
                }
            }
        }
    }
    None
}

fn value_string(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(ToOwned::to_owned)
}

fn normalize_name(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[cfg(windows)]
async fn registry_apps() -> Vec<Value> {
    let script = r#"$ErrorActionPreference='SilentlyContinue';
    $roots = @(
      'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*',
      'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*',
      'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*'
    );
    $items = @();
    foreach ($root in $roots) {
      Get-ItemProperty $root -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName } | ForEach-Object {
        $items += [pscustomobject]@{
          name = [string]$_.DisplayName;
          icon = [Environment]::ExpandEnvironmentVariables([string]$_.DisplayIcon);
          location = [Environment]::ExpandEnvironmentVariables([string]$_.InstallLocation);
          uninstall = [string]$_.UninstallString;
          quiet = [string]$_.QuietUninstallString
        }
      }
    }
    ConvertTo-Json -InputObject @($items) -Compress -Depth 3"#;
    let output = run_powershell(script, 60_000).await.unwrap_or_default();
    match json_value_from_text(&output) {
        Some(Value::Array(items)) => items,
        Some(item @ Value::Object(_)) => vec![item],
        _ => Vec::new(),
    }
}

pub async fn list_apps(cli: &CliPaths, _force: bool) -> Result<Vec<UninstallApp>, String> {
    #[cfg(windows)]
    {
        let output = run_cli_capture(cli, &["uninstall", "--list"], 240_000).await?;
        let items = json_array(&output).ok_or_else(|| "Mole CLI 未返回软件列表".to_string())?;
        let registry = registry_apps().await;
        let mut by_name: HashMap<String, Value> = HashMap::new();
        for entry in registry {
            if let Some(name) = value_string(&entry, "name") {
                by_name.entry(normalize_name(&name)).or_insert(entry);
            }
        }

        let mut apps = Vec::new();
        for item in items {
            let Some(name) = value_string(&item, "name") else {
                continue;
            };
            let registry_item = by_name.get(&normalize_name(&name));
            let publisher = value_string(&item, "publisher").map(|publisher| {
                if publisher.to_uppercase().starts_with("CN=") {
                    "Microsoft Store".to_string()
                } else {
                    publisher
                }
            });
            let uninstall_string = registry_item
                .and_then(|entry| value_string(entry, "uninstall"))
                .or_else(|| registry_item.and_then(|entry| value_string(entry, "quiet")));
            let icon_source = registry_item
                .and_then(|entry| value_string(entry, "icon"))
                .or_else(|| registry_item.and_then(|entry| value_string(entry, "location")))
                .or_else(|| value_string(&item, "path"));
            apps.push(UninstallApp {
                name,
                id: value_string(&item, "id").unwrap_or_default(),
                source: value_string(&item, "source").unwrap_or_default(),
                version: value_string(&item, "version"),
                publisher,
                path: value_string(&item, "path"),
                size: value_string(&item, "size"),
                size_bytes: item.get("size_bytes").and_then(Value::as_u64),
                icon: value_string(&item, "icon"),
                uninstall_string,
                icon_source,
            });
        }
        return Ok(apps);
    }

    #[cfg(target_os = "macos")]
    {
        let output = run_cli_capture(cli, &["uninstall", "--list"], 240_000).await?;
        let items = json_array(&output).ok_or_else(|| "Mole CLI 未返回软件列表".to_string())?;
        let mut apps = Vec::new();
        for item in items {
            let Some(name) = value_string(&item, "name") else {
                continue;
            };
            let path = value_string(&item, "path");
            let bundle_id = value_string(&item, "bundle_id");
            let size = value_string(&item, "size");
            apps.push(UninstallApp {
                name,
                id: bundle_id.or_else(|| path.clone()).unwrap_or_default(),
                source: value_string(&item, "source").unwrap_or_else(|| "App".into()),
                version: None,
                publisher: None,
                path: path.clone(),
                size_bytes: size.as_deref().and_then(parse_size_text),
                size,
                icon: None,
                uninstall_string: path.clone(),
                icon_source: path,
            });
        }
        return Ok(apps);
    }

    #[allow(unreachable_code)]
    Err("unsupported platform".into())
}

fn find_exe(dir: &Path, app_name: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let wanted = app_name
        .to_lowercase()
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect::<String>();
    let mut exes: Vec<(PathBuf, u64)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()).map(|ext| ext.eq_ignore_ascii_case("exe"))
            != Some(true)
        {
            continue;
        }
        let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
        exes.push((path, size));
    }
    exes.sort_by(|a, b| b.1.cmp(&a.1));
    let named = exes.iter().find(|(path, _)| {
        let base = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("")
            .to_lowercase()
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric())
            .collect::<String>();
        !wanted.is_empty()
            && (base.starts_with(&wanted[..wanted.len().min(8)])
                || wanted.starts_with(&base[..base.len().min(8)]))
    });
    named.or_else(|| exes.first()).map(|(path, _)| path.clone())
}

fn clean_icon_path(raw: &str) -> String {
    let mut value = raw.trim().trim_matches('"').to_string();
    if let Some(pos) = value.rfind(',') {
        if value[pos + 1..].trim().parse::<i32>().is_ok() {
            value.truncate(pos);
        }
    }
    value.trim().to_string()
}

async fn extract_icon_windows(path: &Path) -> Option<String> {
    let clean = clean_icon_path(&path.to_string_lossy());
    if clean.is_empty() || !Path::new(&clean).exists() {
        return None;
    }
    let script = format!(
        r#"$ErrorActionPreference='SilentlyContinue';
Add-Type -AssemblyName System.Drawing;
$p = {};
$b = '';
try {{
  $icon = [System.Drawing.Icon]::ExtractAssociatedIcon($p);
  if ($icon) {{
    $bmp = New-Object System.Drawing.Bitmap 64,64;
    $graphics = [System.Drawing.Graphics]::FromImage($bmp);
    $graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic;
    $graphics.DrawImage($icon.ToBitmap(), 0, 0, 64, 64);
    $stream = New-Object System.IO.MemoryStream;
    $bmp.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png);
    $b = [Convert]::ToBase64String($stream.ToArray());
    $graphics.Dispose(); $bmp.Dispose(); $icon.Dispose(); $stream.Dispose();
  }}
}} catch {{}}
[Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($b))"#,
        ps_quote(&clean)
    );
    let output = run_powershell(&script, 20_000).await.ok()?;
    let inner = String::from_utf8(STANDARD.decode(output.trim()).ok()?).ok()?;
    if inner.is_empty() {
        None
    } else {
        Some(format!("data:image/png;base64,{inner}"))
    }
}

#[cfg(target_os = "macos")]
fn app_bundle_from_path(path: &Path) -> Option<PathBuf> {
    let text = path.to_string_lossy();
    let index = text.find(".app/")?;
    Some(PathBuf::from(&text[..index + 4]))
}

#[cfg(target_os = "macos")]
async fn extract_icon_macos(path: &Path) -> Option<String> {
    let bundle = if path.extension().and_then(|ext| ext.to_str()) == Some("app") {
        path.to_path_buf()
    } else {
        app_bundle_from_path(path)?
    };
    let plist = bundle.join("Contents").join("Info.plist");
    let resources = bundle.join("Contents").join("Resources");

    let mut candidates: Vec<PathBuf> = Vec::new();
    if plist.exists() {
        if let Ok(output) = run_program(
            "plutil",
            &["-convert", "json", "-o", "-", &plist.to_string_lossy()],
            5_000,
        )
        .await
        {
            if let Ok(value) = serde_json::from_str::<Value>(&output) {
                if let Some(name) = value.get("CFBundleIconFile").and_then(Value::as_str) {
                    let name = name.trim_end_matches(".icns");
                    candidates.push(resources.join(format!("{name}.icns")));
                    candidates.push(resources.join(name));
                }
            }
        }
    }
    if candidates.iter().all(|candidate| !candidate.exists()) {
        if let Ok(entries) = std::fs::read_dir(&resources) {
            let mut icons = entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|entry| entry.extension().and_then(|ext| ext.to_str()) == Some("icns"))
                .collect::<Vec<_>>();
            icons.sort();
            if let Some(icon) = icons.into_iter().next() {
                candidates.push(icon);
            }
        }
    }
    let source = candidates.into_iter().find(|candidate| candidate.exists())?;
    let temp = env::temp_dir().join(format!(
        "mole-icon-{}-{}.png",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let output = run_program(
        "sips",
        &[
            "-s",
            "format",
            "png",
            "-z",
            "64",
            "64",
            &source.to_string_lossy(),
            "--out",
            &temp.to_string_lossy(),
        ],
        10_000,
    )
    .await;
    if output.is_err() {
        let _ = std::fs::remove_file(&temp);
        return None;
    }
    let bytes = std::fs::read(&temp).ok();
    let _ = std::fs::remove_file(&temp);
    bytes.map(|bytes| format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}

async fn icon_for_app(app: &UninstallApp) -> Option<String> {
    #[cfg(windows)]
    {
        let source = app
            .icon_source
            .as_deref()
            .or(app.path.as_deref())
            .map(PathBuf::from);
        if let Some(source) = source {
            if source.is_dir() {
                if let Some(exe) = find_exe(&source, &app.name) {
                    return extract_icon_windows(&exe).await;
                }
            } else {
                return extract_icon_windows(&source).await;
            }
        }
        None
    }

    #[cfg(target_os = "macos")]
    {
        let path = app.path.as_deref().or(app.icon_source.as_deref())?;
        extract_icon_macos(Path::new(path)).await
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = app;
        None
    }
}

pub async fn resolve_app_icons(app: AppHandle, apps: Vec<UninstallApp>) {
    let limit = std::sync::Arc::new(tokio::sync::Semaphore::new(5));
    let mut tasks = tokio::task::JoinSet::new();
    for item in apps {
        let cached = APP_ICON_CACHE
            .lock()
            .ok()
            .and_then(|cache| cache.get(&item.id).cloned());
        if let Some(cached) = cached {
            if let Some(icon) = cached {
                let _ = app.emit(
                    "software:icon",
                    IconPayload { id: item.id, icon: Some(icon) },
                );
            }
            continue;
        }
        let permit = limit.clone().acquire_owned().await;
        let app = app.clone();
        tasks.spawn(async move {
            let _permit = permit;
            let icon = icon_for_app(&item).await;
            if let Ok(mut cache) = APP_ICON_CACHE.lock() {
                cache.insert(item.id.clone(), icon.clone());
            }
            if let Some(icon) = icon {
                let _ = app.emit(
                    "software:icon",
                    IconPayload { id: item.id, icon: Some(icon) },
                );
            }
        });
    }
    while tasks.join_next().await.is_some() {}
}

pub async fn uninstall_app(cli: &CliPaths, app: &UninstallApp) -> RunResult {
    #[cfg(windows)]
    {
        let _ = cli;
        if app.source.to_lowercase().contains("appx") || app.id.starts_with("appx:") {
            return RunResult::error("商店应用请使用 mo uninstall 或 Windows 设置卸载");
        }
        let Some(command) = app.uninstall_string.as_deref() else {
            return RunResult::error("没有找到该软件的卸载程序");
        };
        match Command::new("cmd.exe")
            .args(["/d", "/s", "/c", command])
            .stdin(Stdio::null())
            .spawn()
        {
            Ok(child) => {
                drop(child);
                RunResult::ok()
            }
            Err(error) => RunResult::error(error.to_string()),
        }
    }

    #[cfg(target_os = "macos")]
    {
        let _ = cli;
        let Some(path) = app.path.as_deref() else {
            return RunResult::error("没有找到该应用");
        };
        match trash::delete(path) {
            Ok(()) => RunResult::ok(),
            Err(error) => RunResult::error(error.to_string()),
        }
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (cli, app);
        RunResult::error("unsupported platform")
    }
}

pub async fn list_updates() -> Vec<UpdateItem> {
    #[cfg(windows)]
    {
        let output = run_program(
            "winget",
            &[
                "upgrade",
                "--include-unknown",
                "--accept-source-agreements",
                "--disable-interactivity",
            ],
            90_000,
        )
        .await
        .unwrap_or_default();
        let clean = strip_ansi(&output).replace('\r', "");
        let lines = clean.split('\n').collect::<Vec<_>>();
        let mut start = None;
        for (index, line) in lines.iter().enumerate() {
            if line.trim().chars().filter(|ch| *ch == '-').count() >= 5 {
                start = Some(index + 1);
                break;
            }
        }
        let Some(start) = start else {
            return Vec::new();
        };
        let mut items = Vec::new();
        for line in lines.iter().skip(start) {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.chars().filter(|ch| *ch == '-').count() >= 5 {
                continue;
            }
            if trimmed.to_lowercase().contains("upgrades available")
                || trimmed.contains("package(s)")
                || trimmed.contains("可用")
            {
                continue;
            }
            let columns = COLS_RE
                .split(trimmed)
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>();
            if columns.len() >= 4 {
                items.push(UpdateItem {
                    name: columns[0].to_string(),
                    id: columns[1].to_string(),
                    current: columns[2].to_string(),
                    available: columns[3].to_string(),
                });
            }
        }
        return items.into_iter().take(60).collect();
    }

    #[cfg(target_os = "macos")]
    {
        let Ok(output) = run_program("brew", &["outdated", "--json=v2"], 90_000).await else {
            return Vec::new();
        };
        let Ok(value) = serde_json::from_str::<Value>(&output) else {
            return Vec::new();
        };
        let mut items = Vec::new();
        for key in ["formulae", "casks"] {
            if let Some(list) = value.get(key).and_then(Value::as_array) {
                for entry in list {
                    let name = entry
                        .get("name")
                        .or_else(|| entry.get("token"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if name.is_empty() {
                        continue;
                    }
                    let current = entry
                        .get("installed_versions")
                        .and_then(Value::as_array)
                        .and_then(|versions| versions.first())
                        .and_then(Value::as_str)
                        .unwrap_or("—");
                    let available = entry
                        .get("current_version")
                        .and_then(Value::as_str)
                        .unwrap_or("—");
                    items.push(UpdateItem {
                        name: name.to_string(),
                        id: name.to_string(),
                        current: current.to_string(),
                        available: available.to_string(),
                    });
                }
            }
        }
        items.truncate(60);
        return items;
    }

    #[allow(unreachable_code)]
    Vec::new()
}

pub async fn list_startups() -> Vec<Value> {
    #[cfg(windows)]
    {
        let script = r#"$ErrorActionPreference='SilentlyContinue';
    $items = @();
    $hives = @(
      @{ path='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'; scope='user'; hive='HKCU' },
      @{ path='HKLM:\Software\Microsoft\Windows\CurrentVersion\Run'; scope='system'; hive='HKLM' },
      @{ path='HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run'; scope='system'; hive='HKLM32' }
    );
    foreach ($h in $hives) {
      if (Test-Path $h.path) {
        $key = Get-Item $h.path;
        foreach ($name in $key.GetValueNames()) {
          $items += [pscustomobject]@{ name=$name; command=[string]$key.GetValue($name); source='registry'; hive=$h.path; scope=$h.scope; enabled=$true }
        }
      }
    }
    $folders = @([Environment]::GetFolderPath('Startup'), [Environment]::GetFolderPath('CommonStartup'));
    foreach ($folder in $folders) {
      if (Test-Path $folder) {
        Get-ChildItem $folder -File -ErrorAction SilentlyContinue | ForEach-Object {
          $items += [pscustomobject]@{ name=$_.BaseName; command=$_.FullName; source='folder'; hive=''; scope='user'; enabled=$true; path=$_.FullName }
        }
      }
    }
    ConvertTo-Json -InputObject @($items) -Compress -Depth 3"#;
        let output = run_powershell(script, 30_000).await.unwrap_or_default();
        return match json_value_from_text(&output) {
            Some(Value::Array(items)) => items,
            Some(item @ Value::Object(_)) => vec![item],
            _ => Vec::new(),
        };
    }

    #[cfg(target_os = "macos")]
    {
        let loaded = run_program("launchctl", &["list"], 10_000)
            .await
            .map(|output| {
                output
                    .lines()
                    .skip(1)
                    .filter_map(|line| line.split_whitespace().next())
                    .map(ToOwned::to_owned)
                    .collect::<HashSet<_>>()
            })
            .unwrap_or_default();
        let home = dirs::home_dir();
        let mut folders: Vec<(PathBuf, &str)> = Vec::new();
        if let Some(home) = home.as_ref() {
            folders.push((home.join("Library/LaunchAgents"), "user"));
        }
        folders.push((PathBuf::from("/Library/LaunchAgents"), "system"));
        folders.push((PathBuf::from("/Library/LaunchDaemons"), "system"));

        let mut items = Vec::new();
        for (folder, scope) in folders {
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|ext| ext.to_str()) != Some("plist") {
                    continue;
                }
                let Ok(output) = run_program(
                    "plutil",
                    &["-convert", "json", "-o", "-", &path.to_string_lossy()],
                    5_000,
                )
                .await
                else {
                    continue;
                };
                let Ok(value) = serde_json::from_str::<Value>(&output) else {
                    continue;
                };
                let label = value
                    .get("Label")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| {
                        path.file_stem()
                            .and_then(|stem| stem.to_str())
                            .unwrap_or("")
                            .to_string()
                    });
                if label.is_empty() {
                    continue;
                }
                let command = value
                    .get("ProgramArguments")
                    .and_then(Value::as_array)
                    .map(|args| {
                        args.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .or_else(|| value.get("Program").and_then(Value::as_str).map(ToOwned::to_owned))
                    .unwrap_or_default();
                let disabled = value.get("Disabled").and_then(Value::as_bool).unwrap_or(false);
                items.push(json!({
                    "name": label,
                    "command": command,
                    "source": "folder",
                    "scope": scope,
                    "enabled": !disabled && loaded.contains(&label),
                    "path": path.to_string_lossy(),
                    "label": label,
                }));
            }
        }
        return items;
    }

    #[allow(unreachable_code)]
    Vec::new()
}

pub async fn set_startup_enabled(item: &Value, enabled: bool) -> RunResult {
    let name = item.get("name").and_then(Value::as_str).unwrap_or("");
    if name.is_empty() {
        return RunResult::error("无效的启动项");
    }

    #[cfg(windows)]
    {
        let hive = item.get("hive").and_then(Value::as_str).unwrap_or("");
        let source = item.get("source").and_then(Value::as_str).unwrap_or("");
        if hive.is_empty() || source != "registry" {
            return RunResult::error("启动文件夹项目前仅支持查看");
        }
        let safe_name = name
            .chars()
            .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
            .collect::<String>();
        let script = if enabled {
            format!(
                r#"$ErrorActionPreference='Stop';
$path = {};
$backup = Join-Path (Join-Path $env:APPDATA 'mole-pc-clone') 'startup-{}.json';
if (Test-Path $backup) {{
  $value = (Get-Content $backup -Raw | ConvertFrom-Json).value;
  Set-ItemProperty -Path $path -Name {} -Value $value
}} elseif (-not (Get-ItemProperty -Path $path -Name {} -ErrorAction SilentlyContinue)) {{
  throw '找不到备份的启动项'
}}"#,
                ps_quote(hive),
                safe_name,
                ps_quote(name),
                ps_quote(name)
            )
        } else {
            format!(
                r#"$ErrorActionPreference='Stop';
$path = {};
$key = Get-Item $path;
$value = [string]$key.GetValue({});
$dir = Join-Path $env:APPDATA 'mole-pc-clone';
if (-not (Test-Path $dir)) {{ New-Item -ItemType Directory -Path $dir | Out-Null }}
[pscustomobject]@{{ value=$value; hive={}; name={} }} | ConvertTo-Json -Compress | Set-Content -Path (Join-Path $dir 'startup-{}.json') -Encoding UTF8;
Remove-ItemProperty -Path $path -Name {} -ErrorAction Stop"#,
                ps_quote(hive),
                ps_quote(name),
                ps_quote(hive),
                ps_quote(name),
                safe_name,
                ps_quote(name)
            )
        };
        return match run_powershell(&script, 30_000).await {
            Ok(_) => RunResult::ok(),
            Err(error) => RunResult::error(error),
        };
    }

    #[cfg(target_os = "macos")]
    {
        let scope = item.get("scope").and_then(Value::as_str).unwrap_or("user");
        if scope != "user" {
            return RunResult::error("系统启动项需要管理员权限，请在系统设置中修改");
        }
        let label = item.get("label").and_then(Value::as_str).unwrap_or(name);
        let path = item.get("path").and_then(Value::as_str).unwrap_or("");
        let uid = run_program("id", &["-u"], 5_000)
            .await
            .map(|value| value.trim().to_string())
            .unwrap_or_default();
        if uid.is_empty() {
            return RunResult::error("无法读取当前用户");
        }
        let domain = format!("gui/{uid}");
        if enabled {
            let target = format!("{domain}/{label}");
            let _ = run_program("launchctl", &["enable", &target], 10_000).await;
            if !path.is_empty() {
                if let Err(error) = run_program("launchctl", &["bootstrap", &domain, path], 15_000).await
                {
                    return RunResult::error(error);
                }
            }
        } else {
            let target = format!("{domain}/{label}");
            let _ = run_program("launchctl", &["bootout", &target], 10_000).await;
            if let Err(error) = run_program("launchctl", &["disable", &target], 10_000).await {
                return RunResult::error(error);
            }
        }
        return RunResult::ok();
    }

    #[allow(unreachable_code)]
    RunResult::error("unsupported platform")
}

pub async fn probe_hardware() -> HardwareExtra {
    if let Ok(cache) = HARDWARE_CACHE.lock() {
        if let Some(value) = cache.as_ref() {
            return value.clone();
        }
    }

    #[cfg(windows)]
    {
        let script = r#"$ErrorActionPreference='SilentlyContinue';
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1;
$gpu = Get-CimInstance Win32_VideoController | Where-Object { $_.Name -notmatch 'Microsoft Basic|Remote' } | Select-Object -First 1;
[pscustomobject]@{
  cpuName = $cpu.Name;
  cpuClockGHz = [math]::Round($cpu.MaxClockSpeed / 1000, 2);
  gpuName = $gpu.Name
} | ConvertTo-Json -Compress"#;
        let value = run_powershell(script, 30_000)
            .await
            .ok()
            .and_then(|output| serde_json::from_str::<HardwareExtra>(&output).ok())
            .unwrap_or_default();
        if let Ok(mut cache) = HARDWARE_CACHE.lock() {
            *cache = Some(value.clone());
        }
        return value;
    }

    #[cfg(target_os = "macos")]
    {
        let cpu_name = run_program("sysctl", &["-n", "machdep.cpu.brand_string"], 5_000)
            .await
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .or_else(|| {
                if cfg!(target_arch = "aarch64") {
                    Some("Apple Silicon".to_string())
                } else {
                    None
                }
            });
        let cpu_clock = run_program("sysctl", &["-n", "hw.cpufrequency"], 5_000)
            .await
            .ok()
            .and_then(|value| value.trim().parse::<f64>().ok())
            .map(|value| (value / 1_000_000_000.0 * 100.0).round() / 100.0);
        let gpu_name = run_program(
            "system_profiler",
            &["SPDisplaysDataType", "-json"],
            20_000,
        )
        .await
        .ok()
        .and_then(|output| serde_json::from_str::<Value>(&output).ok())
        .and_then(|value| {
            value
                .get("SPDisplaysDataType")
                .and_then(Value::as_array)
                .and_then(|items| items.first())
                .and_then(|item| {
                    item.get("sppci_model")
                        .or_else(|| item.get("_name"))
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                })
        });
        let value = HardwareExtra {
            cpu_name,
            cpu_clock_ghz: cpu_clock,
            gpu_name,
            ..Default::default()
        };
        if let Ok(mut cache) = HARDWARE_CACHE.lock() {
            *cache = Some(value.clone());
        }
        return value;
    }

    #[allow(unreachable_code)]
    HardwareExtra::default()
}

pub async fn process_icons(items: Vec<ProcessRef>) -> HashMap<String, Option<String>> {
    let mut result = HashMap::new();
    let missing = items
        .iter()
        .filter(|item| {
            PROCESS_ICON_CACHE
                .lock()
                .map(|cache| !cache.contains_key(&item.name.to_lowercase()))
                .unwrap_or(true)
        })
        .cloned()
        .collect::<Vec<_>>();

    if !missing.is_empty() {
        #[cfg(windows)]
        {
            let ids = missing
                .iter()
                .map(|item| item.pid.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let script = format!(
                r#"$ErrorActionPreference='SilentlyContinue';
Add-Type -AssemblyName System.Drawing;
$out = @();
Get-Process -Id @({ids}) | ForEach-Object {{
  $p = $_.Path; $b = '';
  if ($p -and (Test-Path $p)) {{
    try {{
      $icon = [System.Drawing.Icon]::ExtractAssociatedIcon($p);
      if ($icon) {{
        $bmp = New-Object System.Drawing.Bitmap 64,64;
        $graphics = [System.Drawing.Graphics]::FromImage($bmp);
        $graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic;
        $graphics.DrawImage($icon.ToBitmap(), 0, 0, 64, 64);
        $stream = New-Object System.IO.MemoryStream;
        $bmp.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png);
        $b = [Convert]::ToBase64String($stream.ToArray());
        $graphics.Dispose(); $bmp.Dispose(); $icon.Dispose(); $stream.Dispose();
      }}
    }} catch {{}}
  }}
  $out += [pscustomobject]@{{ name=$_.ProcessName; icon=$b }}
}}
ConvertTo-Json -InputObject @($out) -Compress"#,
                ids = ids
            );
            if let Ok(output) = run_powershell(&script, 20_000).await {
                if let Some(value) = json_value_from_text(&output) {
                    let list = match value {
                        Value::Array(items) => items,
                        item @ Value::Object(_) => vec![item],
                        _ => Vec::new(),
                    };
                    if let Ok(mut cache) = PROCESS_ICON_CACHE.lock() {
                        for entry in list {
                            let name = entry
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_lowercase();
                            let icon = entry
                                .get("icon")
                                .and_then(Value::as_str)
                                .filter(|value| !value.is_empty())
                                .map(|value| format!("data:image/png;base64,{value}"));
                            if !name.is_empty() {
                                cache.insert(name, icon);
                            }
                        }
                    }
                }
            }
        }

        #[cfg(target_os = "macos")]
        {
            for item in &missing {
                let key = item.name.to_lowercase();
                let icon = match run_program(
                    "ps",
                    &["-p", &item.pid.to_string(), "-o", "comm="],
                    5_000,
                )
                .await
                {
                    Ok(path) => {
                        let path = path.trim().to_string();
                        if path.is_empty() {
                            None
                        } else {
                            extract_icon_macos(Path::new(&path)).await
                        }
                    }
                    Err(_) => None,
                };
                if let Ok(mut cache) = PROCESS_ICON_CACHE.lock() {
                    cache.insert(key, icon);
                }
            }
        }
    }

    for item in items {
        let key = item.name.to_lowercase();
        let icon = PROCESS_ICON_CACHE
            .lock()
            .ok()
            .and_then(|cache| cache.get(&key).cloned())
            .flatten();
        result.insert(item.name, icon);
    }
    result
}

pub async fn analyze_disk(cli: &CliPaths, target: Option<&str>) -> Result<Value, String> {
    let child = spawn_analyze(cli, target).map_err(|error| error.to_string())?;
    let output = timeout(Duration::from_secs(15 * 60), child.wait_with_output())
        .await
        .map_err(|_| "磁盘分析超时".to_string())?
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        let stderr = strip_ansi(&String::from_utf8_lossy(&output.stderr)).trim().to_string();
        return Err(if stderr.is_empty() {
            "磁盘分析失败".to_string()
        } else {
            stderr
        });
    }
    json_value_from_text(&String::from_utf8_lossy(&output.stdout))
        .ok_or_else(|| "无法解析磁盘分析结果".to_string())
}

pub async fn kill_process(pid: u32) -> RunResult {
    #[cfg(windows)]
    {
        return match run_program("taskkill", &["/PID", &pid.to_string(), "/T", "/F"], 10_000).await {
            Ok(_) => RunResult::ok(),
            Err(error) => RunResult::error(error),
        };
    }

    #[cfg(target_os = "macos")]
    {
        let pid = pid.to_string();
        if run_program("kill", &["-TERM", &pid], 5_000).await.is_ok() {
            return RunResult::ok();
        }
        return match run_program("kill", &["-KILL", &pid], 5_000).await {
            Ok(_) => RunResult::ok(),
            Err(error) => RunResult::error(error),
        };
    }

    #[allow(unreachable_code)]
    RunResult::error("unsupported platform")
}

pub async fn trash_paths(paths: Vec<String>) -> Vec<TrashResult> {
    let mut results = Vec::new();
    for path in paths {
        if !is_safe_path(&path) {
            results.push(TrashResult {
                path,
                ok: false,
                error: Some("受保护的路径，已跳过".into()),
            });
            continue;
        }
        match trash::delete(&path) {
            Ok(()) => results.push(TrashResult { path, ok: true, error: None }),
            Err(error) => results.push(TrashResult {
                path,
                ok: false,
                error: Some(error.to_string()),
            }),
        }
    }
    results
}

pub fn is_safe_path(target: &str) -> bool {
    let path = Path::new(target);
    if target.trim().is_empty() || !path.exists() {
        return false;
    }
    let canonical = match path.canonicalize() {
        Ok(value) => value,
        Err(_) => return false,
    };

    #[cfg(windows)]
    {
        let normalized = canonical.to_string_lossy().to_lowercase();
        if normalized.trim_end_matches('\\').ends_with(':') {
            return false;
        }
        if let Some(home) = dirs::home_dir() {
            let home = home.to_string_lossy().to_lowercase();
            if normalized.trim_end_matches('\\') == home.trim_end_matches('\\') {
                return false;
            }
        }
        if normalized.starts_with("c:\\windows")
            || normalized.starts_with("c:\\program files")
            || normalized.starts_with("c:\\programdata")
        {
            return false;
        }
    }

    #[cfg(target_os = "macos")]
    {
        let normalized = canonical.to_string_lossy();
        if normalized == "/" {
            return false;
        }
        for protected in ["/System", "/Library", "/usr", "/bin", "/sbin", "/private", "/Applications"] {
            if normalized == protected {
                return false;
            }
        }
        if let Some(home) = dirs::home_dir() {
            if normalized == home.to_string_lossy() {
                return false;
            }
        }
    }

    true
}

pub fn preview_error(message: impl Into<String>) -> CleanPreview {
    CleanPreview {
        sections: Vec::new(),
        total_bytes: 0,
        item_count: 0,
        free_bytes: None,
        partial: false,
        done: true,
        error: Some(message.into()),
    }
}

pub async fn run_clean_stream<F>(
    cli: &CliPaths,
    mut on_output: F,
    cancel: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<u64, String>
where
    F: FnMut(OutputEvent),
{
    let before = home_free_bytes();
    let mut child = spawn_mole(cli, &["clean"], false).map_err(|error| error.to_string())?;
    let stdout = child.stdout.take().ok_or_else(|| "无法读取清理输出".to_string())?;
    let stderr = child.stderr.take().ok_or_else(|| "无法读取清理输出".to_string())?;
    let mut out_lines = BufReader::new(stdout).lines();
    let mut err_lines = BufReader::new(stderr).lines();
    let mut out_done = false;
    let mut err_done = false;

    loop {
        if out_done && err_done {
            break;
        }
        tokio::select! {
            _ = cancel.changed() => {
                let _ = child.kill().await;
                return Err("已停止清理".into());
            }
            line = out_lines.next_line(), if !out_done => {
                match line {
                    Ok(Some(line)) => {
                        for part in strip_ansi(&line).split('\r') {
                            if !part.trim().is_empty() {
                                on_output(OutputEvent { stream: "out", line: part.to_string() });
                            }
                        }
                    }
                    Ok(None) => out_done = true,
                    Err(_) => out_done = true,
                }
            }
            line = err_lines.next_line(), if !err_done => {
                match line {
                    Ok(Some(line)) => {
                        for part in strip_ansi(&line).split('\r') {
                            if !part.trim().is_empty() {
                                on_output(OutputEvent { stream: "err", line: part.to_string() });
                            }
                        }
                    }
                    Ok(None) => err_done = true,
                    Err(_) => err_done = true,
                }
            }
        }
    }

    let status = child.wait().await.map_err(|error| error.to_string())?;
    if !status.success() {
        return Err(format!("Mole CLI exited with code {:?}", status.code()));
    }
    let after = home_free_bytes();
    let freed = match (before, after) {
        (Some(before), Some(after)) => after.saturating_sub(before),
        _ => 0,
    };
    Ok(freed)
}

pub async fn run_optimize_stream<F>(
    cli: &CliPaths,
    mut on_output: F,
    cancel: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<(), String>
where
    F: FnMut(OutputEvent),
{
    #[cfg(windows)]
    let mut child = spawn_mole(cli, &["optimize"], true).map_err(|error| error.to_string())?;
    #[cfg(not(windows))]
    let mut child = spawn_mole(cli, &["optimize"], false).map_err(|error| error.to_string())?;

    let stdout = child.stdout.take().ok_or_else(|| "无法读取优化输出".to_string())?;
    let stderr = child.stderr.take().ok_or_else(|| "无法读取优化输出".to_string())?;
    let mut out_lines = BufReader::new(stdout).lines();
    let mut err_lines = BufReader::new(stderr).lines();
    #[cfg(windows)]
    let mut stdin = child.stdin.take();
    let mut answered_sfc = false;
    let mut out_done = false;
    let mut err_done = false;

    loop {
        if out_done && err_done {
            break;
        }
        tokio::select! {
            _ = cancel.changed() => {
                let _ = child.kill().await;
                return Err("已停止优化".into());
            }
            line = out_lines.next_line(), if !out_done => {
                match line {
                    Ok(Some(line)) => {
                        let clean = strip_ansi(&line);
                        if !clean.trim().is_empty() {
                            on_output(OutputEvent { stream: "out", line: clean.clone() });
                        }
                        #[cfg(windows)]
                        if !answered_sfc && (clean.contains("System File Checker") || clean.contains("SFC")) {
                            answered_sfc = true;
                            if let Some(stdin) = stdin.as_mut() {
                                use tokio::io::AsyncWriteExt;
                                let _ = stdin.write_all(b"n\r\n").await;
                                let _ = stdin.flush().await;
                            }
                        }
                    }
                    Ok(None) => out_done = true,
                    Err(_) => out_done = true,
                }
            }
            line = err_lines.next_line(), if !err_done => {
                match line {
                    Ok(Some(line)) => {
                        let clean = strip_ansi(&line);
                        if !clean.trim().is_empty() {
                            on_output(OutputEvent { stream: "err", line: clean });
                        }
                    }
                    Ok(None) => err_done = true,
                    Err(_) => err_done = true,
                }
            }
        }
    }

    let status = child.wait().await.map_err(|error| error.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("Mole CLI exited with code {:?}", status.code()))
    }
}

pub async fn run_clean_preview<F>(
    cli: &CliPaths,
    mut on_update: F,
    cancel: &mut tokio::sync::watch::Receiver<bool>,
) -> CleanPreview
where
    F: FnMut(CleanPreview),
{
    let mut child = match spawn_mole(cli, &["clean", "--dry-run"], false) {
        Ok(child) => child,
        Err(error) => {
            let preview = preview_error(error.to_string());
            on_update(preview.clone());
            return preview;
        }
    };
    let Some(stdout) = child.stdout.take() else {
        return preview_error("无法读取预览输出");
    };
    let Some(stderr) = child.stderr.take() else {
        return preview_error("无法读取预览输出");
    };
    let mut out_lines = BufReader::new(stdout).lines();
    let mut err_lines = BufReader::new(stderr).lines();
    let mut buffer = String::new();
    let mut stderr_buffer = String::new();
    let mut last_emit = std::time::Instant::now();
    let mut out_done = false;
    let mut err_done = false;

    loop {
        if out_done && err_done {
            break;
        }
        tokio::select! {
            _ = cancel.changed() => {
                let _ = child.kill().await;
                let preview = parse_clean_preview(&buffer, true, Some("已取消预览".into()));
                on_update(preview.clone());
                return preview;
            }
            line = out_lines.next_line(), if !out_done => {
                match line {
                    Ok(Some(line)) => {
                        buffer.push_str(&line);
                        buffer.push('\n');
                        if last_emit.elapsed() >= Duration::from_millis(400) {
                            last_emit = std::time::Instant::now();
                            on_update(parse_clean_preview(&buffer, false, None));
                        }
                    }
                    Ok(None) => out_done = true,
                    Err(_) => out_done = true,
                }
            }
            line = err_lines.next_line(), if !err_done => {
                match line {
                    Ok(Some(line)) => {
                        stderr_buffer.push_str(&strip_ansi(&line));
                        stderr_buffer.push('\n');
                    }
                    Ok(None) => err_done = true,
                    Err(_) => err_done = true,
                }
            }
        }
    }

    let status = child.wait().await.ok();
    let failed = status.map(|status| !status.success()).unwrap_or(true);
    let error = if failed {
        let message = stderr_buffer.trim();
        Some(if message.is_empty() {
            "Mole CLI 预览失败".to_string()
        } else {
            message.to_string()
        })
    } else {
        None
    };
    let preview = parse_clean_preview(&buffer, true, error);
    on_update(preview.clone());
    preview
}

pub async fn gpu_sample() -> Option<crate::types::GpuSample> {
    #[cfg(windows)]
    {
        let output = run_program(
            "nvidia-smi",
            &[
                "--query-gpu=utilization.gpu,memory.used,memory.total",
                "--format=csv,noheader,nounits",
            ],
            4_000,
        )
        .await
        .ok()?;
        let line = output.lines().next()?;
        let parts = line.split(',').map(str::trim).collect::<Vec<_>>();
        if parts.len() < 3 {
            return None;
        }
        let usage = parts[0].parse::<f64>().ok();
        let memory_used = parts[1].parse::<f64>().ok();
        let memory_total = parts[2].parse::<f64>().ok();
        if usage.is_none() && memory_used.is_none() {
            return None;
        }
        return Some(crate::types::GpuSample {
            usage,
            memory_used_mb: memory_used,
            memory_total_mb: memory_total,
        });
    }

    #[cfg(not(windows))]
    {
        None
    }
}

pub fn status_stream(cli: &CliPaths) -> std::io::Result<Child> {
    spawn_status(cli)
}
