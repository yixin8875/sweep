use std::{
    collections::{HashMap, HashSet},
    env,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Mutex,
    time::Duration,
};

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

use crate::paths::{self, strip_verbatim};
use crate::types::{
    CleanItem, CleanOptions, CleanPreview, CleanSection, CliInfo, DiskUsage, HardwareExtra,
    IconPayload, OutputEvent, ProcessRef, RunResult, TrashResult, UninstallApp, UpdateItem,
    UpdatesPayload, UpgradeItemResult, UpgradeProgress,
};

static ANSI_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\x1B\[[0-9;?]*[ -/]*[@-~]|\x1B\][^\x07]*\x07").expect("ansi regex"));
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
static FREE_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)Free space:\s*([\d.]+)\s*([KMGT]?B)").expect("free regex"));
static SIZE_TAIL_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)([\d.]+)\s*([KMGT]?B)\s*$").expect("size tail regex"));
static COUNT_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)(\d+)\s+(?:items?|files?|dirs?|directories|projects?)").expect("count regex")
});
static MAC_WOULD_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^\s*(.*?)\s*·\s*would (?:free|clean)\s+(?:about\s+)?([\d.]+)\s*([KMGT]?B)")
        .expect("mac would regex")
});
#[cfg(target_os = "macos")]
static SIZE_TEXT_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)([\d.]+)\s*([KMGT]?B)").expect("size text regex"));
static COLS_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s{2,}").expect("column split regex"));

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

/// Orphan items (macOS dry lines, or Windows items before any header) all
/// share one synthetic "其他" section instead of creating a new one each time.
fn orphan_section(sections: &mut Vec<CleanSection>, current: &mut Option<usize>) -> usize {
    if let Some(index) = *current {
        return index;
    }
    let index = sections
        .iter()
        .position(|section| section.name == "其他")
        .unwrap_or_else(|| {
            sections.push(CleanSection {
                name: "其他".into(),
                items: Vec::new(),
            });
            sections.len() - 1
        });
    *current = Some(index);
    index
}

pub fn parse_clean_preview(
    text: &str,
    done: bool,
    error: Option<String>,
    run_id: u64,
) -> CleanPreview {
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
            let name = if label.is_empty() {
                "缓存".to_string()
            } else {
                label
            };
            let bytes = size_to_bytes(
                capture.get(3).map(|m| m.as_str()).unwrap_or("0"),
                capture.get(4).map(|m| m.as_str()).unwrap_or("B"),
            );
            let count = capture
                .get(2)
                .and_then(|m| m.as_str().parse::<u64>().ok())
                .unwrap_or(1);
            let index = orphan_section(&mut sections, &mut current);
            sections[index].items.push(CleanItem {
                name,
                size_bytes: bytes,
                count,
            });
            item_count += count;
            computed += bytes;
            continue;
        }

        if let Some((name, bytes, count)) = mac_dry_line(line) {
            let index = orphan_section(&mut sections, &mut current);
            sections[index].items.push(CleanItem {
                name,
                size_bytes: bytes,
                count,
            });
            item_count += count.max(1);
            computed += bytes;
            continue;
        }

        if !raw
            .chars()
            .next()
            .map(|c| c.is_whitespace())
            .unwrap_or(true)
        {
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
                sections.push(CleanSection {
                    name: label,
                    items: Vec::new(),
                });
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
            CleanSection {
                name: section.name,
                items,
            }
        })
        .collect::<Vec<_>>();

    let failed = error.is_some();
    let lower = clean.to_lowercase();
    let permission_limited = [
        "permission denied",
        "access denied",
        "requires administrator",
        "需要管理员",
        "权限不足",
        "无法访问",
    ]
    .iter()
    .any(|needle| lower.contains(needle));
    CleanPreview {
        run_id,
        sections: merged,
        total_bytes: if failed { 0 } else { total_bytes },
        item_count: if failed { 0 } else { summary_count },
        free_bytes,
        partial: !done,
        permission_limited,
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
        Some(CliPaths {
            root,
            mole_script,
            status_bin,
            analyze_bin,
            version,
        })
    }

    #[cfg(target_os = "macos")]
    {
        let arch = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "x64"
        };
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

pub(crate) fn ps_quote(value: &str) -> String {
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
        let quoted = args
            .iter()
            .map(|arg| ps_quote(arg))
            .collect::<Vec<_>>()
            .join(" ");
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
        // Give the CLI its own process group so cancellation can signal the
        // whole tree with kill(-pid).
        use std::os::unix::process::CommandExt;
        command.as_std_mut().process_group(0);
        return command.spawn();
    }

    #[allow(unreachable_code)]
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "unsupported platform",
    ))
}

fn spawn_status(cli: &CliPaths, interval: &str) -> std::io::Result<Child> {
    let mut command = Command::new(&cli.status_bin);
    let interval = format!("--interval={interval}");
    command
        .args(["--watch", interval.as_str()])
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

/// Finder-launched apps inherit a minimal PATH that usually does not include
/// Homebrew, so resolve the standard install locations explicitly.
#[cfg(target_os = "macos")]
fn brew_command() -> String {
    for candidate in ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"] {
        if Path::new(candidate).exists() {
            return candidate.to_string();
        }
    }
    "brew".to_string()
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

pub(crate) async fn run_powershell(script: &str, timeout_ms: u64) -> Result<String, String> {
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
        let stderr = strip_ansi(&String::from_utf8_lossy(&output.stderr))
            .trim()
            .to_string();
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
    // Windows canonicalization returns `\\?\C:\...`, which never starts with
    // the `C:\` mount point reported by sysinfo. Normalize before comparing.
    let canonical = strip_verbatim(
        wanted
            .canonicalize()
            .unwrap_or_else(|_| wanted.to_path_buf()),
    );
    let mut best: Option<&sysinfo::Disk> = None;
    for disk in disks.list() {
        let mount = strip_verbatim(disk.mount_point().to_path_buf());
        if canonical.starts_with(&mount)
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
    Some(size_to_bytes(
        capture.get(1)?.as_str(),
        capture.get(2)?.as_str(),
    ))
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
    let trimmed = clean.trim();
    // The bundled CLIs print one complete JSON document, but some outputs carry
    // a log line first. Prefer the whole document: an object that contains a
    // single array (for example `analyze --json`) otherwise gets truncated to
    // that array by the bracket scan below.
    if !trimmed.is_empty() {
        if let Ok(parsed) = serde_json::from_str::<Value>(trimmed) {
            return Some(parsed);
        }
    }
    for (open, close) in [('{', '}'), ('[', ']')] {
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
fn normalize_registry_key(value: &str) -> String {
    value.trim().replace('/', "\\").to_lowercase()
}

/// The Mole CLI identifies a registry app with `registry:<full key>`.
#[cfg(windows)]
fn registry_id_key(id: &str) -> Option<String> {
    let key = id.strip_prefix("registry:")?.trim();
    if key.is_empty() {
        None
    } else {
        Some(normalize_registry_key(key))
    }
}

/// PowerShell reports `Microsoft.PowerShell.Core\Registry::HKEY_...` in PSPath.
#[cfg(windows)]
fn registry_key_from_pspath(value: &str) -> Option<String> {
    let (_, key) = value.split_once("::")?;
    let key = key.trim();
    if key.is_empty() {
        None
    } else {
        Some(normalize_registry_key(key))
    }
}

#[cfg(windows)]
fn is_packaged_app(source: &str, id: &str) -> bool {
    let source = source.to_lowercase();
    source.contains("appx")
        || source.contains("store")
        || id.starts_with("appx:")
        || id.starts_with("package:")
}

#[cfg(windows)]
fn package_full_name(id: &str) -> Option<&str> {
    id.strip_prefix("package:")
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

#[cfg(windows)]
async fn uninstall_packaged_app(package: &str) -> RunResult {
    let script = format!(
        "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; \
         $ErrorActionPreference='Stop'; \
         Remove-AppxPackage -Package {} -ErrorAction Stop",
        ps_quote(package)
    );
    match run_powershell(&script, 180_000).await {
        Ok(_) => RunResult::removed("应用包已移除"),
        Err(error) => RunResult::error(format!("无法卸载应用包（MSIX/Appx）：{error}")),
    }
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
          key = [string]$_.PSPath;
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

pub async fn list_apps(cli: &CliPaths, force: bool) -> Result<Vec<UninstallApp>, String> {
    let mut list_args = vec!["uninstall", "--list"];
    if force {
        list_args.push("--rescan");
    }

    #[cfg(windows)]
    {
        let output = run_cli_capture(cli, &list_args, 240_000).await?;
        let items = json_array(&output).ok_or_else(|| "Mole CLI 未返回软件列表".to_string())?;
        let registry = registry_apps().await;
        // Match the CLI's `registry:<key>` id first. Falling back to a display
        // name match can pick another product or another install scope when
        // two entries share a name.
        let mut by_key: HashMap<String, usize> = HashMap::new();
        let mut by_name: HashMap<String, usize> = HashMap::new();
        for (index, entry) in registry.iter().enumerate() {
            if let Some(key) =
                value_string(entry, "key").and_then(|value| registry_key_from_pspath(&value))
            {
                by_key.entry(key).or_insert(index);
            }
            if let Some(name) = value_string(entry, "name") {
                by_name.entry(normalize_name(&name)).or_insert(index);
            }
        }

        let mut apps = Vec::new();
        for item in items {
            let Some(name) = value_string(&item, "name") else {
                continue;
            };
            let id = value_string(&item, "id").unwrap_or_default();
            let registry_item = registry_id_key(&id)
                .and_then(|key| by_key.get(&key).copied())
                .or_else(|| by_name.get(&normalize_name(&name)).copied())
                .and_then(|index| registry.get(index));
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
            let source = value_string(&item, "source").unwrap_or_default();
            let unsupported_reason =
                if uninstall_string.is_some() || package_full_name(&id).is_some() {
                    None
                } else if is_packaged_app(&source, &id) {
                    Some("MSIX/Appx 应用缺少包标识，请在 Windows 设置中卸载".to_string())
                } else {
                    Some("未找到该应用的卸载程序".to_string())
                };
            apps.push(UninstallApp {
                name,
                id,
                source,
                version: value_string(&item, "version"),
                publisher,
                path: value_string(&item, "path"),
                size: value_string(&item, "size"),
                size_bytes: item.get("size_bytes").and_then(Value::as_u64),
                icon: value_string(&item, "icon"),
                uninstall_string,
                icon_source,
                unsupported_reason,
            });
        }
        return Ok(apps);
    }

    #[cfg(target_os = "macos")]
    {
        let output = run_cli_capture(cli, &list_args, 240_000).await?;
        let items = json_array(&output).ok_or_else(|| "Mole CLI 未返回软件列表".to_string())?;
        let mut apps = Vec::new();
        for item in items {
            let Some(name) = value_string(&item, "name") else {
                continue;
            };
            let path = value_string(&item, "path");
            let bundle_id = value_string(&item, "bundle_id");
            let size = value_string(&item, "size");
            let unsupported_reason = match path.as_deref() {
                None => Some("未找到应用位置".to_string()),
                Some(value) if !Path::new(value).exists() => {
                    Some("应用已不存在，请刷新列表".to_string())
                }
                _ => None,
            };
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
                unsupported_reason,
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
        if path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.eq_ignore_ascii_case("exe"))
            != Some(true)
        {
            continue;
        }
        let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
        exes.push((path, size));
    }
    exes.sort_by_key(|a| std::cmp::Reverse(a.1));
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
    let source = candidates
        .into_iter()
        .find(|candidate| candidate.exists())?;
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
                    IconPayload {
                        id: item.id,
                        icon: Some(icon),
                    },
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
                    IconPayload {
                        id: item.id,
                        icon: Some(icon),
                    },
                );
            }
        });
    }
    while tasks.join_next().await.is_some() {}
}

pub async fn uninstall_app(cli: &CliPaths, app: &UninstallApp) -> RunResult {
    if let Some(reason) = app.unsupported_reason.as_deref() {
        return RunResult::error(reason);
    }

    #[cfg(windows)]
    {
        let _ = cli;
        if let Some(package) = package_full_name(&app.id) {
            return uninstall_packaged_app(package).await;
        }
        if is_packaged_app(&app.source, &app.id) {
            return RunResult::error("该 MSIX/Appx 应用缺少包标识，请在 Windows 设置中卸载");
        }
        let Some(command) = app
            .uninstall_string
            .as_deref()
            .map(str::trim)
            .filter(|command| !command.is_empty())
        else {
            return RunResult::error("没有找到该软件的卸载程序");
        };
        // cmd.exe does not understand the `\"` escaping that std/tokio apply
        // to a normal argument. Pass the command verbatim, wrapped in one extra
        // pair of quotes so `/s` strips only the outer pair and a quoted
        // executable path such as "C:\Program Files\App\un.exe" survives.
        let raw = format!("\"{command}\"");
        let mut process = Command::new("cmd.exe");
        process
            .args(["/d", "/s", "/c"])
            .raw_arg(raw)
            .stdin(Stdio::null());
        match process.spawn() {
            Ok(mut child) => {
                // Catch a command that fails immediately (bad path, broken
                // quoting) instead of reporting every successful spawn as a
                // completed uninstall. Interactive uninstallers keep running.
                tokio::time::sleep(Duration::from_millis(800)).await;
                match child.try_wait() {
                    Ok(Some(status)) if !status.success() => RunResult::error(format!(
                        "卸载程序未能启动（退出码 {}）",
                        status
                            .code()
                            .map(|code| code.to_string())
                            .unwrap_or_else(|| "未知".to_string())
                    )),
                    _ => RunResult::launched("已启动卸载程序，请在弹出窗口中完成卸载"),
                }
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
            Ok(()) => RunResult::removed("已移入废纸篓"),
            Err(error) => RunResult::error(error.to_string()),
        }
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (cli, app);
        RunResult::error("unsupported platform")
    }
}

pub async fn list_updates() -> UpdatesPayload {
    #[cfg(windows)]
    {
        if run_program("winget", &["--version"], 10_000).await.is_err() {
            return UpdatesPayload {
                items: Vec::new(),
                tool: "missing".into(),
                error: Some("未检测到 winget".into()),
            };
        }
        let output = match run_program(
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
        {
            Ok(output) => output,
            Err(error) => {
                return UpdatesPayload {
                    items: Vec::new(),
                    tool: "winget".into(),
                    error: Some(error),
                };
            }
        };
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
            let lower = clean.to_lowercase();
            let message = if lower.contains("no installed package")
                || lower.contains("no applicable upgrade")
                || clean.contains("没有")
            {
                None
            } else {
                Some("无法解析 winget 输出".to_string())
            };
            return UpdatesPayload {
                items: Vec::new(),
                tool: "winget".into(),
                error: message,
            };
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
            let parsed = match columns.len() {
                0..=3 => None,
                4 => Some(UpdateItem {
                    name: columns[0].to_string(),
                    id: columns[1].to_string(),
                    current: columns[2].to_string(),
                    available: columns[3].to_string(),
                }),
                len => {
                    let id_at = len - 4;
                    Some(UpdateItem {
                        name: columns[..id_at].join(" "),
                        id: columns[id_at].to_string(),
                        current: columns[id_at + 1].to_string(),
                        available: columns[id_at + 2].to_string(),
                    })
                }
            };
            if let Some(item) = parsed {
                if !item.id.is_empty() {
                    items.push(item);
                }
            }
        }
        return UpdatesPayload {
            items: items.into_iter().take(60).collect(),
            tool: "winget".into(),
            error: None,
        };
    }

    #[cfg(target_os = "macos")]
    {
        let brew = brew_command();
        if run_program(&brew, &["--version"], 10_000).await.is_err() {
            return UpdatesPayload {
                items: Vec::new(),
                tool: "missing".into(),
                error: Some("未检测到 Homebrew".into()),
            };
        }
        let output = match run_program(&brew, &["outdated", "--json=v2"], 90_000).await {
            Ok(output) => output,
            Err(error) => {
                return UpdatesPayload {
                    items: Vec::new(),
                    tool: "brew".into(),
                    error: Some(error),
                };
            }
        };
        let value = match serde_json::from_str::<Value>(&output) {
            Ok(value) => value,
            Err(error) => {
                return UpdatesPayload {
                    items: Vec::new(),
                    tool: "brew".into(),
                    error: Some(format!("无法解析 brew 输出：{error}")),
                };
            }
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
        return UpdatesPayload {
            items,
            tool: "brew".into(),
            error: None,
        };
    }

    #[allow(unreachable_code)]
    UpdatesPayload {
        items: Vec::new(),
        tool: "missing".into(),
        error: Some("当前平台不支持更新检查".into()),
    }
}

fn spawn_upgrade(item: &UpdateItem) -> std::io::Result<Child> {
    #[cfg(windows)]
    {
        let mut command = Command::new("winget");
        command
            .args([
                "upgrade",
                "--id",
                &item.id,
                "--exact",
                "--silent",
                "--accept-package-agreements",
                "--accept-source-agreements",
                "--disable-interactivity",
            ])
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .creation_flags(0x08000000);
        return command.spawn();
    }

    #[cfg(target_os = "macos")]
    {
        let mut command = Command::new(brew_command());
        command
            .args(["upgrade", &item.id])
            .env("HOMEBREW_NO_AUTO_UPDATE", "1")
            .env("HOMEBREW_NO_ENV_HINTS", "1")
            .env("NONINTERACTIVE", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        return command.spawn();
    }

    #[allow(unreachable_code)]
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "unsupported platform",
    ))
}

/// Upgrade each item in turn, streaming progress. A cancelled batch stops the
/// running installer and marks the rest as skipped; one failure does not stop
/// the remaining upgrades.
pub async fn upgrade_items<F>(
    items: &[UpdateItem],
    cancel: &mut tokio::sync::watch::Receiver<bool>,
    mut on_progress: F,
) -> Vec<UpgradeItemResult>
where
    F: FnMut(UpgradeProgress),
{
    let total = items.len();
    let mut results = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if *cancel.borrow() {
            results.push(UpgradeItemResult {
                id: item.id.clone(),
                name: item.name.clone(),
                ok: false,
                status: "skipped".into(),
                message: Some("已取消".into()),
                needs_restart: false,
            });
            on_progress(UpgradeProgress {
                id: item.id.clone(),
                name: item.name.clone(),
                index,
                total,
                status: "skipped".into(),
                line: None,
                message: Some("已取消".into()),
                needs_restart: false,
            });
            continue;
        }

        on_progress(UpgradeProgress {
            id: item.id.clone(),
            name: item.name.clone(),
            index,
            total,
            status: "running".into(),
            line: None,
            message: None,
            needs_restart: false,
        });

        let mut child = match spawn_upgrade(item) {
            Ok(child) => child,
            Err(error) => {
                let message = format!("无法启动升级程序: {error}");
                results.push(UpgradeItemResult {
                    id: item.id.clone(),
                    name: item.name.clone(),
                    ok: false,
                    status: "failed".into(),
                    message: Some(message.clone()),
                    needs_restart: false,
                });
                on_progress(UpgradeProgress {
                    id: item.id.clone(),
                    name: item.name.clone(),
                    index,
                    total,
                    status: "failed".into(),
                    line: None,
                    message: Some(message),
                    needs_restart: false,
                });
                continue;
            }
        };

        let Some(stdout) = child.stdout.take() else {
            continue;
        };
        let Some(stderr) = child.stderr.take() else {
            continue;
        };
        let mut out_lines = BufReader::new(stdout).lines();
        let mut err_lines = BufReader::new(stderr).lines();
        let mut out_done = false;
        let mut err_done = false;
        let mut text = String::new();
        let mut err_text = String::new();
        let deadline = tokio::time::Instant::now() + crate::task::UPGRADE_TIMEOUT;
        let mut cancelled = false;
        let mut timed_out = false;

        loop {
            if out_done && err_done {
                break;
            }
            tokio::select! {
                _ = cancel.changed() => {
                    crate::task::kill_child_tree(&mut child).await;
                    cancelled = true;
                    break;
                }
                _ = tokio::time::sleep_until(deadline) => {
                    crate::task::kill_child_tree(&mut child).await;
                    timed_out = true;
                    break;
                }
                line = out_lines.next_line(), if !out_done => {
                    match line {
                        Ok(Some(line)) => {
                            for part in strip_ansi(&line).split('\r') {
                                let part = part.trim();
                                if part.is_empty() {
                                    continue;
                                }
                                text.push_str(part);
                                text.push('\n');
                                on_progress(UpgradeProgress {
                                    id: item.id.clone(),
                                    name: item.name.clone(),
                                    index,
                                    total,
                                    status: "running".into(),
                                    line: Some(part.to_string()),
                                    message: None,
                                    needs_restart: false,
                                });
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
                                let part = part.trim();
                                if part.is_empty() {
                                    continue;
                                }
                                err_text.push_str(part);
                                err_text.push('\n');
                                on_progress(UpgradeProgress {
                                    id: item.id.clone(),
                                    name: item.name.clone(),
                                    index,
                                    total,
                                    status: "running".into(),
                                    line: Some(part.to_string()),
                                    message: None,
                                    needs_restart: false,
                                });
                            }
                        }
                        Ok(None) => err_done = true,
                        Err(_) => err_done = true,
                    }
                }
            }
        }

        let status = if cancelled || timed_out {
            None
        } else {
            match timeout(Duration::from_secs(10), child.wait()).await {
                Ok(Ok(status)) => Some(status),
                Ok(Err(_)) => None,
                Err(_) => {
                    crate::task::kill_child_tree(&mut child).await;
                    None
                }
            }
        };

        let outcome = if cancelled {
            UpgradeItemResult {
                id: item.id.clone(),
                name: item.name.clone(),
                ok: false,
                status: "cancelled".into(),
                message: Some("已取消".into()),
                needs_restart: false,
            }
        } else if timed_out {
            UpgradeItemResult {
                id: item.id.clone(),
                name: item.name.clone(),
                ok: false,
                status: "failed".into(),
                message: Some("升级超过 20 分钟仍未结束".into()),
                needs_restart: false,
            }
        } else {
            let success = status.map(|status| status.success()).unwrap_or(false);
            let needs_restart = success
                && (text.to_lowercase().contains("restart")
                    || text.contains("重启")
                    || text.contains("重新启动"));
            let detail = err_text
                .lines()
                .rev()
                .chain(text.lines().rev())
                .find(|line| !line.trim().is_empty())
                .unwrap_or("")
                .trim()
                .to_string();
            UpgradeItemResult {
                id: item.id.clone(),
                name: item.name.clone(),
                ok: success,
                status: if success { "succeeded" } else { "failed" }.into(),
                message: if success || detail.is_empty() {
                    None
                } else {
                    Some(detail)
                },
                needs_restart,
            }
        };
        on_progress(UpgradeProgress {
            id: outcome.id.clone(),
            name: outcome.name.clone(),
            index,
            total,
            status: outcome.status.clone(),
            line: None,
            message: outcome.message.clone(),
            needs_restart: outcome.needs_restart,
        });
        results.push(outcome);
    }
    results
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
          $items += [pscustomobject]@{ id=('win:reg|' + $h.path + '|' + $name); name=$name; command=[string]$key.GetValue($name); source='registry'; hive=$h.path; scope=$h.scope; enabled=$true; needs_admin=($h.hive -ne 'HKCU'); origin='registry' }
        }
      }
    }
    $folders = @(
      @{ path=[Environment]::GetFolderPath('Startup'); scope='user'; admin=$false },
      @{ path=[Environment]::GetFolderPath('CommonStartup'); scope='system'; admin=$true }
    );
    foreach ($folder in $folders) {
      if (Test-Path $folder.path) {
        Get-ChildItem $folder.path -File -ErrorAction SilentlyContinue | ForEach-Object {
          $items += [pscustomobject]@{ id=('win:folder|' + $_.FullName); name=$_.BaseName; command=$_.FullName; source='folder'; hive=''; scope=$folder.scope; enabled=$true; needs_admin=$folder.admin; origin='folder'; path=$_.FullName }
        }
      }
    }
    $backupDir = Join-Path $env:APPDATA 'sweep-desktop';
    if (Test-Path $backupDir) {
      Get-ChildItem $backupDir -Filter 'startup-*.json' -File -ErrorAction SilentlyContinue | ForEach-Object {
        try {
          $b = Get-Content -LiteralPath $_.FullName -Raw -ErrorAction Stop | ConvertFrom-Json;
          if ($b -and $b.name) {
            $origin = if ($b.origin) { [string]$b.origin } elseif ($b.hive) { 'registry' } else { 'folder' };
            $hive = [string]$b.hive;
            $scope = if ($b.scope) { [string]$b.scope } elseif ($hive -like 'HKLM*') { 'system' } else { 'user' };
            $cmd = if ($origin -eq 'registry') { [string]$b.value } else { [string]$b.path };
            $items += [pscustomobject]@{ id=('win:disabled|' + $_.Name); name=[string]$b.name; command=$cmd; source='disabled'; origin=$origin; hive=$hive; scope=$scope; enabled=$false; needs_admin=(($hive -like 'HKLM*') -or ($scope -eq 'system')); path=[string]$b.path; backup=$_.Name }
          }
        } catch {}
      }
    }
    ConvertTo-Json -InputObject @($items) -Compress -Depth 3"#;
        let output = run_powershell(script, 30_000).await.unwrap_or_default();
        let mut items = match json_value_from_text(&output) {
            Some(Value::Array(items)) => items,
            Some(item @ Value::Object(_)) => vec![item],
            _ => Vec::new(),
        };
        // A backup is only shown while its entry is absent from the live lists;
        // once the item is restored (or re-created by the app itself) the backup
        // must not appear a second time.
        let live: HashSet<(String, String)> = items
            .iter()
            .filter(|item| item.get("source").and_then(Value::as_str) != Some("disabled"))
            .map(|item| {
                let origin = item.get("origin").and_then(Value::as_str).unwrap_or("");
                let key = if origin == "folder"
                    || item.get("source").and_then(Value::as_str) == Some("folder")
                {
                    item.get("path")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string()
                } else {
                    format!(
                        "{}|{}",
                        item.get("hive").and_then(Value::as_str).unwrap_or(""),
                        item.get("name").and_then(Value::as_str).unwrap_or("")
                    )
                };
                (origin.to_string(), key)
            })
            .collect();
        items.retain(|item| {
            if item.get("source").and_then(Value::as_str) != Some("disabled") {
                return true;
            }
            let origin = item.get("origin").and_then(Value::as_str).unwrap_or("");
            let key = if origin == "folder" {
                item.get("path")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            } else {
                format!(
                    "{}|{}",
                    item.get("hive").and_then(Value::as_str).unwrap_or(""),
                    item.get("name").and_then(Value::as_str).unwrap_or("")
                )
            };
            !live.contains(&(origin.to_string(), key))
        });
        return items;
    }

    #[cfg(target_os = "macos")]
    {
        let loaded = run_program("launchctl", &["list"], 10_000)
            .await
            .map(|output| {
                output
                    .lines()
                    .skip(1)
                    // Columns are PID, exit status, label. Labels never contain
                    // spaces, so the last field is the service name.
                    .filter_map(|line| line.split_whitespace().last())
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
                    .or_else(|| {
                        value
                            .get("Program")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned)
                    })
                    .unwrap_or_default();
                let disabled = value
                    .get("Disabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let path_text = path.to_string_lossy().to_string();
                items.push(json!({
                    "id": format!("mac:plist|{path_text}"),
                    "name": label,
                    "command": command,
                    "source": "folder",
                    "origin": "folder",
                    "scope": scope,
                    "enabled": !disabled && loaded.contains(&label),
                    "needs_admin": scope == "system",
                    "path": path_text.clone(),
                    "label": label,
                }));
            }
        }
        return items;
    }

    #[allow(unreachable_code)]
    Vec::new()
}

#[cfg(windows)]
fn startup_backup_name(seed: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    seed.hash(&mut hasher);
    format!("startup-{:016x}.json", hasher.finish())
}

/// Only the three Run keys shown by `list_startups` may be edited.
#[cfg(windows)]
fn valid_run_key(hive: &str) -> bool {
    let normalized = hive.trim().replace('/', "\\").to_ascii_lowercase();
    matches!(
        normalized.as_str(),
        "hkcu:\\software\\microsoft\\windows\\currentversion\\run"
            | "hklm:\\software\\microsoft\\windows\\currentversion\\run"
            | "hklm:\\software\\wow6432node\\microsoft\\windows\\currentversion\\run"
    )
}

/// A startup file must sit directly inside the user's or the machine's
/// Startup folder; the renderer must not be able to move arbitrary files.
/// Returns the scope derived from the real folder rather than trusting the
/// renderer's `scope` field.
#[cfg(windows)]
fn startup_file_scope(path: &str) -> Option<&'static str> {
    let canonical = Path::new(path).canonicalize().ok()?;
    if !canonical.is_file() {
        return None;
    }
    for (variable, scope) in [("APPDATA", "user"), ("PROGRAMDATA", "system")] {
        let Ok(base) = std::env::var(variable) else {
            continue;
        };
        let root = Path::new(&base)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Startup");
        if root
            .canonicalize()
            .map(|root| canonical.parent() == Some(root.as_path()))
            .unwrap_or(false)
        {
            return Some(scope);
        }
    }
    None
}

/// Substitute `__KEY__` placeholders in one pass. Sequential `str::replace`
/// calls can substitute placeholders that appear inside an earlier value.
#[cfg(windows)]
fn render_script(template: &str, values: &[(&str, String)]) -> String {
    let mut output = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("__") {
        output.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("__") else {
            output.push_str(&rest[start..]);
            return output;
        };
        let key = &after[..end];
        match values.iter().find(|(name, _)| *name == key) {
            Some((_, value)) => output.push_str(value),
            None => {
                output.push_str("__");
                output.push_str(key);
                output.push_str("__");
            }
        }
        rest = &after[end + 2..];
    }
    output.push_str(rest);
    output
}

#[cfg(windows)]
fn startup_script_result(output: Result<String, String>) -> RunResult {
    let text = match output {
        Ok(text) => text,
        Err(error) => {
            return if error.contains("NEED_ADMIN") {
                RunResult::error("需要管理员权限：请以管理员身份运行 Sweep 后重试")
            } else {
                RunResult::error(format!("修改启动项失败：{error}"))
            }
        }
    };
    let trimmed = text.trim();
    if let Some(message) = trimmed.strip_prefix("ERROR:") {
        let message = message.trim();
        if message.contains("NEED_ADMIN") {
            return RunResult::error("需要管理员权限：请以管理员身份运行 Sweep 后重试");
        }
        return RunResult::error(format!("修改启动项失败：{message}"));
    }
    RunResult::ok()
}

pub async fn set_startup_enabled(item: &Value, enabled: bool) -> RunResult {
    let name = item.get("name").and_then(Value::as_str).unwrap_or("");
    if name.is_empty() {
        return RunResult::error("无效的启动项");
    }

    #[cfg(windows)]
    {
        let source = item.get("source").and_then(Value::as_str).unwrap_or("");
        let origin = item
            .get("origin")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .unwrap_or(if source == "folder" {
                "folder"
            } else {
                "registry"
            });
        let hive = item.get("hive").and_then(Value::as_str).unwrap_or("");
        let scope =
            item.get("scope")
                .and_then(Value::as_str)
                .unwrap_or(if hive.starts_with("HKLM") {
                    "system"
                } else {
                    "user"
                });
        let path = item.get("path").and_then(Value::as_str).unwrap_or("");
        let backup = item
            .get("backup")
            .and_then(Value::as_str)
            .and_then(|value| Path::new(value).file_name())
            .and_then(|value| value.to_str())
            .unwrap_or("");

        // Never let the renderer redirect a startup edit outside the Run keys
        // or the Startup folders that `list_startups` actually reports.
        if (source == "registry" || (source == "disabled" && origin == "registry"))
            && !valid_run_key(hive)
        {
            return RunResult::error("启动项注册表位置无效，请刷新后重试");
        }
        let folder_scope = startup_file_scope(path);
        if source == "folder" && folder_scope.is_none() {
            return RunResult::error("启动项不在启动文件夹中，已拒绝修改");
        }

        if !enabled {
            return match source {
                "registry" if !hive.is_empty() => {
                    let backup_name = startup_backup_name(&format!("registry|{hive}|{name}"));
                    let script = r#"$ErrorActionPreference='Stop';
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator);
try {
  if (-not $admin -and __HIVE__ -like 'HKLM*') { throw 'NEED_ADMIN' }
  $key = Get-Item -LiteralPath __HIVE__ -ErrorAction Stop;
  $value = [string]$key.GetValue(__NAME__);
  if ($value -eq '') { throw '找不到启动项的值' }
  $dir = Join-Path $env:APPDATA 'sweep-desktop';
  if (-not (Test-Path $dir)) { New-Item -ItemType Directory -Path $dir | Out-Null }
  [pscustomobject]@{ origin='registry'; hive=__HIVE__; name=__NAME__; scope=__SCOPE__; value=$value; disabled_at=(Get-Date).ToString('o') } | ConvertTo-Json -Compress | Set-Content -LiteralPath (Join-Path $dir __BACKUP__) -Encoding UTF8;
  Remove-ItemProperty -LiteralPath __HIVE__ -Name __NAME__ -ErrorAction Stop;
  'OK'
} catch { 'ERROR:' + ($_.Exception.Message -replace "`r?`n", ' ') }"#;
                    let script = render_script(
                        script,
                        &[
                            ("HIVE", ps_quote(hive)),
                            ("NAME", ps_quote(name)),
                            ("SCOPE", ps_quote(scope)),
                            ("BACKUP", ps_quote(&backup_name)),
                        ],
                    );
                    startup_script_result(run_powershell(&script, 30_000).await)
                }
                "folder" if !path.is_empty() => {
                    let scope = folder_scope.unwrap_or(scope);
                    let backup_name = startup_backup_name(&format!("folder|{path}"));
                    let script = r#"$ErrorActionPreference='Stop';
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator);
$path = __PATH__;
try {
  if (-not $admin -and __SCOPE__ -eq 'system') { throw 'NEED_ADMIN' }
  if (-not (Test-Path -LiteralPath $path)) { throw '启动项文件不存在' }
  $dir = Join-Path $env:APPDATA 'sweep-desktop';
  $filesDir = Join-Path $dir 'startup-files';
  if (-not (Test-Path $filesDir)) { New-Item -ItemType Directory -Path $filesDir | Out-Null }
  $leaf = Split-Path -Leaf $path;
  $stored = Join-Path $filesDir (__BACKUP__ + '-' + $leaf);
  Move-Item -LiteralPath $path -Destination $stored -Force;
  try {
    [pscustomobject]@{ origin='folder'; name=__NAME__; scope=__SCOPE__; path=$path; stored=$stored; disabled_at=(Get-Date).ToString('o') } | ConvertTo-Json -Compress | Set-Content -LiteralPath (Join-Path $dir __BACKUP__) -Encoding UTF8;
  } catch {
    Move-Item -LiteralPath $stored -Destination $path -Force;
    throw
  }
  'OK'
} catch { 'ERROR:' + ($_.Exception.Message -replace "`r?`n", ' ') }"#;
                    let script = render_script(
                        script,
                        &[
                            ("PATH", ps_quote(path)),
                            ("NAME", ps_quote(name)),
                            ("SCOPE", ps_quote(scope)),
                            ("BACKUP", ps_quote(&backup_name)),
                        ],
                    );
                    startup_script_result(run_powershell(&script, 30_000).await)
                }
                "disabled" => RunResult::ok(),
                _ => RunResult::error("启动项位置无效，请刷新后重试"),
            };
        }

        if source != "disabled" {
            // It is already enabled; keep the toggle idempotent.
            return RunResult::ok();
        }

        return match origin {
            "folder" => {
                let script = r#"$ErrorActionPreference='Stop';
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator);
try {
  $file = __BACKUP__;
  $dir = Join-Path $env:APPDATA 'sweep-desktop';
  if ([string]::IsNullOrEmpty($file)) {
    $found = Get-ChildItem $dir -Filter 'startup-*.json' -File -ErrorAction SilentlyContinue | Where-Object { try { $j = Get-Content -LiteralPath $_.FullName -Raw -ErrorAction Stop | ConvertFrom-Json; (([string]$j.path) -eq __PATH__) } catch { $false } } | Select-Object -First 1;
    if (-not $found) { throw '找不到启动项备份' }
    $file = $found.Name
  }
  $backupPath = Join-Path $dir $file;
  $b = Get-Content -LiteralPath $backupPath -Raw -ErrorAction Stop | ConvertFrom-Json;
  if (-not $admin -and ([string]$b.scope) -eq 'system') { throw 'NEED_ADMIN' }
  $dest = [string]$b.path;
  if ([string]::IsNullOrEmpty($dest)) { throw '备份缺少原始位置' }
  $stored = [string]$b.stored;
  if ([string]::IsNullOrEmpty($stored) -or -not (Test-Path -LiteralPath $stored)) { throw '备份文件缺失' }
  $destDir = Split-Path -Parent $dest;
  $roots = @([Environment]::GetFolderPath('Startup'), [Environment]::GetFolderPath('CommonStartup'));
  $inside = $false;
  foreach ($root in $roots) {
    if ($root -and $destDir -and ($destDir.TrimEnd('\') -ieq $root.TrimEnd('\'))) { $inside = $true }
  }
  if (-not $inside) { throw '备份位置不在启动文件夹中' }
  if (-not (Test-Path -LiteralPath $destDir)) { New-Item -ItemType Directory -Path $destDir | Out-Null }
  if (Test-Path -LiteralPath $dest) { throw '目标位置已有同名文件' }
  Move-Item -LiteralPath $stored -Destination $dest;
  Remove-Item -LiteralPath $backupPath -Force;
  'OK'
} catch { 'ERROR:' + ($_.Exception.Message -replace "`r?`n", ' ') }"#;
                let script = render_script(
                    script,
                    &[("PATH", ps_quote(path)), ("BACKUP", ps_quote(backup))],
                );
                startup_script_result(run_powershell(&script, 30_000).await)
            }
            _ => {
                let script = r#"$ErrorActionPreference='Stop';
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator);
try {
  $file = __BACKUP__;
  $dir = Join-Path $env:APPDATA 'sweep-desktop';
  if ([string]::IsNullOrEmpty($file)) {
    $found = Get-ChildItem $dir -Filter 'startup-*.json' -File -ErrorAction SilentlyContinue | Where-Object { try { $j = Get-Content -LiteralPath $_.FullName -Raw -ErrorAction Stop | ConvertFrom-Json; (([string]$j.hive) -eq __HIVE__) -and (([string]$j.name) -eq __NAME__) } catch { $false } } | Select-Object -First 1;
    if (-not $found) { throw '找不到启动项备份' }
    $file = $found.Name
  }
  $backupPath = Join-Path $dir $file;
  $b = Get-Content -LiteralPath $backupPath -Raw -ErrorAction Stop | ConvertFrom-Json;
  $runKeys = @('HKCU:\Software\Microsoft\Windows\CurrentVersion\Run','HKLM:\Software\Microsoft\Windows\CurrentVersion\Run','HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run');
  if ($runKeys -notcontains [string]$b.hive) { throw '备份中的注册表位置无效' }
  if ([string]::IsNullOrEmpty([string]$b.name)) { throw '备份缺少名称' }
  if (-not $admin -and ([string]$b.hive) -like 'HKLM*') { throw 'NEED_ADMIN' }
  if (-not (Test-Path -LiteralPath ([string]$b.hive))) { throw '注册表位置不存在' }
  $existing = Get-ItemProperty -LiteralPath ([string]$b.hive) -Name ([string]$b.name) -ErrorAction SilentlyContinue;
  if ($null -ne $existing) { throw '同名启动项已存在' }
  Set-ItemProperty -LiteralPath ([string]$b.hive) -Name ([string]$b.name) -Value ([string]$b.value);
  Remove-Item -LiteralPath $backupPath -Force;
  'OK'
} catch { 'ERROR:' + ($_.Exception.Message -replace "`r?`n", ' ') }"#;
                let script = render_script(
                    script,
                    &[
                        ("HIVE", ps_quote(hive)),
                        ("NAME", ps_quote(name)),
                        ("BACKUP", ps_quote(backup)),
                    ],
                );
                startup_script_result(run_powershell(&script, 30_000).await)
            }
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
                if let Err(error) =
                    run_program("launchctl", &["bootstrap", &domain, path], 15_000).await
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
        let gpu_name = run_program("system_profiler", &["SPDisplaysDataType", "-json"], 20_000)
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
                let icon =
                    match run_program("ps", &["-p", &item.pid.to_string(), "-o", "comm="], 5_000)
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
        result.insert(item.pid.to_string(), icon);
    }
    result
}

async fn read_child_stream<R>(stream: R) -> String
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut reader = BufReader::new(stream);
    let mut text = String::new();
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line).await {
            Ok(0) | Err(_) => break,
            Ok(_) => text.push_str(&line),
        }
    }
    text
}

pub async fn analyze_disk(
    cli: &CliPaths,
    target: Option<&str>,
    cancel: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<Value, String> {
    let mut child = spawn_analyze(cli, target).map_err(|error| error.to_string())?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out_task = stdout.map(|stream| tokio::spawn(read_child_stream(stream)));
    let err_task = stderr.map(|stream| tokio::spawn(read_child_stream(stream)));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15 * 60);
    let status = tokio::select! {
        _ = cancel.changed() => {
            crate::task::kill_child_tree(&mut child).await;
            return Err("已取消分析".into());
        }
        _ = tokio::time::sleep_until(deadline) => {
            crate::task::kill_child_tree(&mut child).await;
            return Err("磁盘分析超时".into());
        }
        status = child.wait() => status.map_err(|error| error.to_string())?,
    };
    let stdout = match out_task {
        Some(task) => task.await.unwrap_or_default(),
        None => String::new(),
    };
    let stderr = match err_task {
        Some(task) => task.await.unwrap_or_default(),
        None => String::new(),
    };
    if !status.success() {
        let stderr = strip_ansi(&stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "磁盘分析失败".to_string()
        } else {
            stderr
        });
    }
    json_value_from_text(&stdout).ok_or_else(|| "无法解析磁盘分析结果".to_string())
}

/// Reasons a process must never be force-killed from the UI. Critical system
/// processes and Sweep's own process tree are protected regardless of how the
/// renderer was reached.
pub fn kill_block_reason(pid: u32) -> Option<String> {
    const PROTECTED: &[&str] = &[
        "system",
        "idle",
        "registry",
        "memcompression",
        "memory compression",
        "csrss",
        "wininit",
        "winlogon",
        "services",
        "lsass",
        "smss",
        "svchost",
        "dwm",
        "explorer",
        "sweep",
        "launchd",
        "kernel_task",
        "windowserver",
    ];

    if pid <= 4 {
        return Some("系统关键进程不允许结束。".to_string());
    }
    let own_pid = std::process::id();
    if pid == own_pid {
        return Some("不能结束 Sweep 自身。".to_string());
    }

    let mut system = sysinfo::System::new();
    system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);

    let mut protected = std::collections::HashSet::new();
    protected.insert(own_pid);
    loop {
        let mut changed = false;
        for (child_pid, process) in system.processes() {
            if let Some(parent) = process.parent() {
                if protected.contains(&parent.as_u32()) && protected.insert(child_pid.as_u32()) {
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    if protected.contains(&pid) {
        return Some("不能结束 Sweep 自身或它启动的进程。".to_string());
    }

    if let Some(process) = system.process(sysinfo::Pid::from_u32(pid)) {
        let raw = process.name().to_string_lossy().to_ascii_lowercase();
        let name = raw.strip_suffix(".exe").unwrap_or(&raw).trim().to_string();
        if PROTECTED.contains(&name.as_str()) {
            return Some(format!(
                "{} 是系统关键进程，不能结束。",
                process.name().to_string_lossy()
            ));
        }
    }
    None
}

pub async fn kill_process(pid: u32) -> RunResult {
    if let Some(reason) = kill_block_reason(pid) {
        return RunResult::error(reason);
    }

    #[cfg(windows)]
    {
        return match run_program("taskkill", &["/PID", &pid.to_string(), "/T", "/F"], 10_000).await
        {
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

pub async fn trash_paths(targets: Vec<String>) -> Vec<TrashResult> {
    trash_paths_with(targets, is_trashable_path).await
}

/// Paths from the leftover panel, already checked against that scan's
/// allowlist. They may include reviewed `ProgramData\<app>` folders.
pub async fn trash_leftover_paths(targets: Vec<String>) -> Vec<TrashResult> {
    trash_paths_with(targets, paths::is_trashable_leftover_path).await
}

async fn trash_paths_with(
    targets: Vec<String>,
    validate: fn(&str) -> Result<(), String>,
) -> Vec<TrashResult> {
    let mut results = Vec::new();
    for path in targets {
        if let Err(reason) = validate(&path) {
            results.push(TrashResult {
                path,
                ok: false,
                error: Some(reason),
            });
            continue;
        }
        match trash::delete(&path) {
            Ok(()) => results.push(TrashResult {
                path,
                ok: true,
                error: None,
            }),
            Err(error) => results.push(TrashResult {
                path,
                ok: false,
                error: Some(error.to_string()),
            }),
        }
    }
    results
}

/// Delete registry keys after exporting each one to `backup_dir`.
///
/// Every key is validated again here, and a key is only deleted when its
/// `.reg` backup was written successfully. Callers must pass a per-run
/// backup directory; it is created when missing.
pub async fn remove_registry_keys(keys: Vec<String>, backup_dir: &Path) -> Vec<TrashResult> {
    let mut results = Vec::new();
    if keys.is_empty() {
        return results;
    }
    if let Err(error) = std::fs::create_dir_all(backup_dir) {
        let message = format!("无法创建注册表备份目录：{error}");
        return keys
            .into_iter()
            .map(|path| TrashResult {
                path,
                ok: false,
                error: Some(message.clone()),
            })
            .collect();
    }

    for (index, key) in keys.into_iter().enumerate() {
        if !crate::leftovers::is_safe_registry_key(&key) {
            results.push(TrashResult {
                path: key,
                ok: false,
                error: Some("注册表路径不受支持，已跳过".to_string()),
            });
            continue;
        }
        if let Some(error) = registry_delete_error(&key, backup_dir, index).await {
            results.push(TrashResult {
                path: key,
                ok: false,
                error: Some(error),
            });
        } else {
            results.push(TrashResult {
                path: key,
                ok: true,
                error: None,
            });
        }
    }
    results
}

#[cfg(windows)]
async fn registry_delete_error(key: &str, backup_dir: &Path, index: usize) -> Option<String> {
    use std::hash::{Hash, Hasher};

    let safe_name: String = key
        .chars()
        .take(80)
        .map(|character| match character {
            '\\' | '/' | ':' => '_',
            other => other,
        })
        .collect();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    let digest = hasher.finish();
    let backup = backup_dir.join(format!("{index:02}-{safe_name}-{digest:016x}.reg"));
    let backup_text = backup.to_string_lossy().into_owned();
    if let Err(error) = run_program("reg.exe", &["export", key, &backup_text, "/y"], 20_000).await {
        return Some(format!("无法备份注册表项，已跳过：{error}"));
    }
    if !backup.exists() {
        return Some("注册表备份未生成，已跳过".to_string());
    }
    match run_program("reg.exe", &["delete", key, "/f"], 20_000).await {
        Ok(_) => None,
        Err(error) => Some(format!("删除注册表项失败：{error}")),
    }
}

#[cfg(not(windows))]
async fn registry_delete_error(_key: &str, _backup_dir: &Path, _index: usize) -> Option<String> {
    Some("仅 Windows 支持注册表清理".to_string())
}

pub fn is_viewable_path(target: &str) -> bool {
    paths::is_viewable_path(target)
}

pub fn is_openable_path(target: &str) -> bool {
    paths::is_openable_path(target)
}

pub fn is_trashable_path(target: &str) -> Result<(), String> {
    paths::is_trashable_path(target)
}

pub fn preview_error(message: impl Into<String>, run_id: u64) -> CleanPreview {
    CleanPreview {
        run_id,
        sections: Vec::new(),
        total_bytes: 0,
        item_count: 0,
        free_bytes: None,
        partial: false,
        permission_limited: false,
        done: true,
        error: Some(message.into()),
    }
}

fn clean_args<'a>(options: &CleanOptions, base: &'a [&'a str]) -> Vec<&'a str> {
    let mut args = base.to_vec();
    // These switches only exist in the Windows CLI. macOS decides system
    // cleanup through the sudo session, and has no game-media/shaders pass.
    #[cfg(windows)]
    {
        if options.system {
            args.push("--system");
        }
        if options.game_media {
            args.push("--game-media");
        }
        if options.gpu_shaders {
            args.push("--gpu-shaders");
        }
    }
    #[cfg(not(windows))]
    {
        let _ = options;
    }
    args
}

pub async fn run_clean_stream<F>(
    cli: &CliPaths,
    options: &CleanOptions,
    mut on_output: F,
    cancel: &mut tokio::sync::watch::Receiver<bool>,
) -> crate::task::TaskOutcome
where
    F: FnMut(OutputEvent),
{
    let before = home_free_bytes();
    let args = clean_args(options, &["clean"]);
    let mut child = match spawn_mole(cli, &args, false) {
        Ok(child) => child,
        Err(error) => return crate::task::TaskOutcome::failed(error.to_string(), None, Vec::new()),
    };
    let Some(stdout) = child.stdout.take() else {
        return crate::task::TaskOutcome::failed("无法读取清理输出", None, Vec::new());
    };
    let Some(stderr) = child.stderr.take() else {
        return crate::task::TaskOutcome::failed("无法读取清理输出", None, Vec::new());
    };
    let mut out_lines = BufReader::new(stdout).lines();
    let mut err_lines = BufReader::new(stderr).lines();
    let mut out_done = false;
    let mut err_done = false;
    let mut tail = Vec::new();
    let mut text = String::new();
    let mut err_text = String::new();
    let deadline = tokio::time::Instant::now() + crate::task::CLEAN_TIMEOUT;

    loop {
        if out_done && err_done {
            break;
        }
        tokio::select! {
            _ = cancel.changed() => {
                crate::task::kill_child_tree(&mut child).await;
                return crate::task::TaskOutcome::cancelled(tail);
            }
            _ = tokio::time::sleep_until(deadline) => {
                crate::task::kill_child_tree(&mut child).await;
                return crate::task::TaskOutcome::timed_out(crate::task::CLEAN_TIMEOUT, tail);
            }
            line = out_lines.next_line(), if !out_done => {
                match line {
                    Ok(Some(line)) => {
                        for part in strip_ansi(&line).split('\r') {
                            let part = part.trim();
                            if !part.is_empty() {
                                text.push_str(part);
                                text.push('\n');
                                crate::task::push_tail(&mut tail, part);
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
                            let part = part.trim();
                            if !part.is_empty() {
                                err_text.push_str(part);
                                err_text.push('\n');
                                crate::task::push_tail(&mut tail, part);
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

    let mut hung = false;
    let status = match timeout(Duration::from_secs(10), child.wait()).await {
        Ok(Ok(status)) => Some(status),
        Ok(Err(_)) => None,
        Err(_) => {
            hung = true;
            crate::task::kill_child_tree(&mut child).await;
            None
        }
    };
    let code = status.as_ref().and_then(|status| status.code());
    let success = status.map(|status| status.success()).unwrap_or(false);
    let (summary, summary_bytes) = crate::task::parse_clean_summary(&text);
    let freed = summary_bytes.filter(|bytes| *bytes > 0).unwrap_or_else(|| {
        match (before, home_free_bytes()) {
            (Some(before), Some(after)) => after.saturating_sub(before),
            _ => 0,
        }
    });
    if !success {
        let detail = err_text
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
            .trim()
            .to_string();
        let message = if hung {
            "Mole CLI 在输出结束后仍未退出，已强制终止".to_string()
        } else if detail.is_empty() {
            format!("Mole CLI 退出码 {code:?}")
        } else {
            detail
        };
        return crate::task::TaskOutcome::failed(message, code, tail);
    }
    crate::task::TaskOutcome::completed(freed, summary, tail)
}

pub async fn run_optimize_stream<F>(
    cli: &CliPaths,
    run_sfc: bool,
    mut on_output: F,
    cancel: &mut tokio::sync::watch::Receiver<bool>,
) -> crate::task::TaskOutcome
where
    F: FnMut(OutputEvent),
{
    #[cfg(windows)]
    let mut child = match spawn_mole(cli, &["optimize"], true) {
        Ok(child) => child,
        Err(error) => return crate::task::TaskOutcome::failed(error.to_string(), None, Vec::new()),
    };
    #[cfg(not(windows))]
    let mut child = match spawn_mole(cli, &["optimize"], false) {
        Ok(child) => child,
        Err(error) => return crate::task::TaskOutcome::failed(error.to_string(), None, Vec::new()),
    };

    let Some(stdout) = child.stdout.take() else {
        return crate::task::TaskOutcome::failed("无法读取优化输出", None, Vec::new());
    };
    let Some(stderr) = child.stderr.take() else {
        return crate::task::TaskOutcome::failed("无法读取优化输出", None, Vec::new());
    };
    let mut out_lines = BufReader::new(stdout).lines();
    let mut err_lines = BufReader::new(stderr).lines();
    #[cfg(windows)]
    {
        // optimize.ps1 asks an administrator about the System File Checker
        // through Read-Host. With piped stdio the prompt never reaches stdout
        // (it only appears on an interactive console), so waiting for the text
        // deadlocks until the task timeout. stdin is accepted before the prompt
        // is shown, so queue the answer now. Read-Host consumes it when it gets
        // there; a non-admin run never reads stdin and ignores the extra line.
        use tokio::io::AsyncWriteExt;
        if let Some(mut stdin) = child.stdin.take() {
            let answer: &[u8] = if run_sfc { b"y\r\n" } else { b"n\r\n" };
            let _ = stdin.write_all(answer).await;
            let _ = stdin.flush().await;
        }
    }
    let mut out_done = false;
    let mut err_done = false;
    let mut tail = Vec::new();
    let mut err_text = String::new();
    let deadline = tokio::time::Instant::now() + crate::task::OPTIMIZE_TIMEOUT;

    loop {
        if out_done && err_done {
            break;
        }
        tokio::select! {
            _ = cancel.changed() => {
                crate::task::kill_child_tree(&mut child).await;
                return crate::task::TaskOutcome::cancelled(tail);
            }
            _ = tokio::time::sleep_until(deadline) => {
                crate::task::kill_child_tree(&mut child).await;
                return crate::task::TaskOutcome::timed_out(crate::task::OPTIMIZE_TIMEOUT, tail);
            }
            line = out_lines.next_line(), if !out_done => {
                match line {
                    Ok(Some(line)) => {
                        let clean = strip_ansi(&line);
                        let clean = clean.trim().to_string();
                        if !clean.is_empty() {
                            crate::task::push_tail(&mut tail, &clean);
                            on_output(OutputEvent { stream: "out", line: clean.clone() });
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
                        let clean = clean.trim().to_string();
                        if !clean.is_empty() {
                            err_text.push_str(&clean);
                            err_text.push('\n');
                            crate::task::push_tail(&mut tail, &clean);
                            on_output(OutputEvent { stream: "err", line: clean });
                        }
                    }
                    Ok(None) => err_done = true,
                    Err(_) => err_done = true,
                }
            }
        }
    }

    let mut hung = false;
    let status = match timeout(Duration::from_secs(10), child.wait()).await {
        Ok(Ok(status)) => Some(status),
        Ok(Err(_)) => None,
        Err(_) => {
            hung = true;
            crate::task::kill_child_tree(&mut child).await;
            None
        }
    };
    let code = status.as_ref().and_then(|status| status.code());
    let success = status.map(|status| status.success()).unwrap_or(false);
    if success {
        crate::task::TaskOutcome::completed(0, None, tail)
    } else {
        let detail = err_text
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
            .trim()
            .to_string();
        let message = if hung {
            "Mole CLI 在输出结束后仍未退出，已强制终止".to_string()
        } else if detail.is_empty() {
            format!("Mole CLI 退出码 {code:?}")
        } else {
            detail
        };
        crate::task::TaskOutcome::failed(message, code, tail)
    }
}

pub async fn run_clean_preview<F>(
    cli: &CliPaths,
    options: &CleanOptions,
    mut on_update: F,
    cancel: &mut tokio::sync::watch::Receiver<bool>,
    run_id: u64,
) -> CleanPreview
where
    F: FnMut(CleanPreview),
{
    let args = clean_args(options, &["clean", "--dry-run"]);
    let mut child = match spawn_mole(cli, &args, false) {
        Ok(child) => child,
        Err(error) => {
            let preview = preview_error(error.to_string(), run_id);
            on_update(preview.clone());
            return preview;
        }
    };
    let Some(stdout) = child.stdout.take() else {
        let preview = preview_error("无法读取预览输出", run_id);
        on_update(preview.clone());
        return preview;
    };
    let Some(stderr) = child.stderr.take() else {
        let preview = preview_error("无法读取预览输出", run_id);
        on_update(preview.clone());
        return preview;
    };
    let mut out_lines = BufReader::new(stdout).lines();
    let mut err_lines = BufReader::new(stderr).lines();
    let mut buffer = String::new();
    let mut stderr_buffer = String::new();
    let mut last_emit = std::time::Instant::now();
    let mut out_done = false;
    let mut err_done = false;
    let deadline = tokio::time::Instant::now() + crate::task::PREVIEW_TIMEOUT;

    loop {
        if out_done && err_done {
            break;
        }
        tokio::select! {
            _ = cancel.changed() => {
                crate::task::kill_child_tree(&mut child).await;
                let preview = parse_clean_preview(&buffer, true, Some("已取消预览".into()), run_id);
                on_update(preview.clone());
                return preview;
            }
            _ = tokio::time::sleep_until(deadline) => {
                crate::task::kill_child_tree(&mut child).await;
                let preview = parse_clean_preview(
                    &buffer,
                    true,
                    Some("扫描超过 10 分钟仍未完成，已停止".into()),
                    run_id,
                );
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
                            on_update(parse_clean_preview(&buffer, false, None, run_id));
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

    let status = match timeout(Duration::from_secs(10), child.wait()).await {
        Ok(Ok(status)) => Some(status),
        Ok(Err(_)) => None,
        Err(_) => {
            crate::task::kill_child_tree(&mut child).await;
            None
        }
    };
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
    let preview = parse_clean_preview(&buffer, true, error, run_id);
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
        Some(crate::types::GpuSample {
            usage,
            memory_used_mb: memory_used,
            memory_total_mb: memory_total,
        })
    }

    #[cfg(not(windows))]
    {
        None
    }
}

pub fn status_stream(cli: &CliPaths, interval: &str) -> std::io::Result<Child> {
    spawn_status(cli, interval)
}

/// Read the CLI's local operation log. The JSON is small (at most 200 rows)
/// and a healthy CLI answers in well under a second, so one bounded call is
/// enough; a stuck CLI is killed rather than blocking the settings panel.
pub async fn run_history(cli: &CliPaths, limit: u32) -> Result<Value, String> {
    let limit = limit.clamp(1, 200);
    let limit_arg = limit.to_string();
    let mut child = spawn_mole(cli, &["history", "--json", "--limit", &limit_arg], false)
        .map_err(|error| error.to_string())?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out_task = stdout.map(|stream| tokio::spawn(read_child_stream(stream)));
    let err_task = stderr.map(|stream| tokio::spawn(read_child_stream(stream)));
    let status = match timeout(Duration::from_secs(20), child.wait()).await {
        Ok(Ok(status)) => status,
        Ok(Err(error)) => return Err(error.to_string()),
        Err(_) => {
            crate::task::kill_child_tree(&mut child).await;
            return Err("读取历史记录超时".into());
        }
    };
    let stdout = match out_task {
        Some(task) => task.await.unwrap_or_default(),
        None => String::new(),
    };
    let stderr = match err_task {
        Some(task) => task.await.unwrap_or_default(),
        None => String::new(),
    };
    if !status.success() {
        let detail = strip_ansi(&stderr).trim().to_string();
        return Err(if detail.is_empty() {
            "无法读取历史记录".to_string()
        } else {
            detail
        });
    }
    let mut value = json_value_from_text(&stdout).ok_or_else(|| "无法解析历史记录".to_string())?;
    if let Value::Object(ref mut map) = value {
        map.entry("limit")
            .or_insert_with(|| serde_json::json!(limit));
    }
    Ok(value)
}

/// True when the app can already perform administrator-only actions.
#[cfg(windows)]
pub async fn is_admin() -> bool {
    run_program("net", &["session"], 5_000).await.is_ok()
}

#[cfg(not(windows))]
pub async fn is_admin() -> bool {
    false
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn parses_object_that_contains_a_single_array() {
        let text = r#"{"scan_status":"ok","path":"C:\\","entries":[{"path":"C:\\x","size":1}],"total_size":1}"#;
        let parsed = json_value_from_text(text).expect("parse");
        assert!(parsed.is_object());
        assert_eq!(parsed["entries"].as_array().map(Vec::len), Some(1));
    }

    #[test]
    fn parses_array_when_only_an_array_is_printed() {
        let parsed = json_value_from_text(r#"[{"name":"App"}]"#).expect("parse");
        assert!(parsed.is_array());
    }

    #[test]
    fn parses_json_after_a_log_line() {
        let parsed =
            json_value_from_text("warning: cache stale\n{\"entries\":[1,2]}").expect("parse");
        assert_eq!(parsed["entries"].as_array().map(Vec::len), Some(2));
    }

    #[test]
    fn renders_script_values_once() {
        let script = render_script(
            "__A__ __B__",
            &[("A", "'__B__'".to_string()), ("B", "'x'".to_string())],
        );
        assert_eq!(script, "'__B__' 'x'");
    }

    #[test]
    fn only_run_keys_are_editable() {
        assert!(valid_run_key(
            "HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run"
        ));
        assert!(valid_run_key(
            "hklm:\\software\\wow6432node\\microsoft\\windows\\currentversion\\run"
        ));
        assert!(!valid_run_key(
            "HKLM:\\Software\\Google\\Update\\ClientState"
        ));
        assert!(!valid_run_key(""));
    }

    #[test]
    fn matches_registry_ids_to_pspath_keys() {
        assert_eq!(
            registry_id_key(r"registry:HKEY_LOCAL_MACHINE\SOFTWARE\Example").as_deref(),
            Some(r"hkey_local_machine\software\example")
        );
        assert_eq!(
            registry_key_from_pspath(
                r"Microsoft.PowerShell.Core\Registry::HKEY_LOCAL_MACHINE\SOFTWARE\Example"
            )
            .as_deref(),
            Some(r"hkey_local_machine\software\example")
        );
        assert!(registry_id_key("package:App_1.0_x64__abc").is_none());
    }

    fn fake_cli(name: &str, body: &str) -> (PathBuf, CliPaths) {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("sweep-cli-{name}-{stamp}"));
        std::fs::create_dir_all(&dir).expect("fake cli dir");
        let script = dir.join("mole.ps1");
        std::fs::write(&script, body).expect("fake cli script");
        let cli = CliPaths {
            root: dir.clone(),
            mole_script: script,
            status_bin: dir.join("status.exe"),
            analyze_bin: dir.join("analyze.exe"),
            version: None,
        };
        (dir, cli)
    }

    #[cfg(windows)]
    #[test]
    fn extracts_package_full_names() {
        assert_eq!(
            package_full_name("package:OpenAI.Codex_26.1117.4957.0_x64__2p2nqsd0c76g0"),
            Some("OpenAI.Codex_26.1117.4957.0_x64__2p2nqsd0c76g0")
        );
        assert_eq!(
            package_full_name("registry:HKEY_LOCAL_MACHINE\\Software"),
            None
        );
        assert_eq!(package_full_name("package:"), None);
    }

    #[cfg(windows)]
    #[test]
    fn packaged_apps_are_detected_from_source_or_id() {
        assert!(is_packaged_app(
            "WindowsStore",
            "package:OpenAI.Codex_1.0_x64__abc"
        ));
        assert!(is_packaged_app("Appx", "anything"));
        assert!(is_packaged_app("Registry", "appx:foo"));
        assert!(!is_packaged_app(
            "Registry",
            "registry:HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft"
        ));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cancel_kills_a_hung_clean_cli() {
        let (dir, cli) = fake_cli(
            "cancel",
            "Write-Output 'Removed: 1.0MB | Items: 2'\nStart-Sleep -Seconds 60\n",
        );
        let (sender, mut receiver) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(async move {
            run_clean_stream(&cli, &CleanOptions::default(), |_| {}, &mut receiver).await
        });
        tokio::time::sleep(Duration::from_millis(900)).await;
        let _ = sender.send(true);
        let outcome = timeout(Duration::from_secs(10), task)
            .await
            .expect("cancel should finish promptly")
            .expect("clean task join");
        assert_eq!(outcome.status, crate::task::TaskStatus::Cancelled);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "writes to a disposable HKCU key; run manually with --ignored"]
    async fn startup_disable_enable_round_trip() {
        use serde_json::json;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or(0);
        let key_path = format!("HKCU:\\Software\\SweepStartupTest{stamp}");
        let script = format!(
            "$ErrorActionPreference='Stop'; New-Item -Path {} -Force | Out-Null; Set-ItemProperty -Path {} -Name 'SweepEntry' -Value 'C:\\Windows\\notepad.exe'",
            ps_quote(&key_path),
            ps_quote(&key_path)
        );
        run_powershell(&script, 30_000).await.expect("seed key");

        let backup_dir = std::env::temp_dir().join(format!("sweep-startup-{stamp}"));
        std::fs::create_dir_all(&backup_dir).expect("backup dir");
        let previous_appdata = std::env::var("APPDATA").ok();
        std::env::set_var("APPDATA", &backup_dir);

        let item = json!({
            "name": "SweepEntry",
            "source": "registry",
            "origin": "registry",
            "hive": key_path,
            "scope": "user",
        });
        let disable = set_startup_enabled(&item, false).await;
        assert!(disable.ok, "disable failed: {:?}", disable.message);

        let disabled = json!({
            "name": "SweepEntry",
            "source": "disabled",
            "origin": "registry",
            "hive": key_path,
            "scope": "user",
        });
        let enable = set_startup_enabled(&disabled, true).await;
        assert!(enable.ok, "enable failed: {:?}", enable.message);

        let check = format!(
            "(Get-ItemProperty -Path {} -Name 'SweepEntry' -ErrorAction Stop).SweepEntry",
            ps_quote(&key_path)
        );
        let value = run_powershell(&check, 30_000).await.expect("read value");
        assert!(value.contains("notepad.exe"), "unexpected value: {value}");

        let cleanup = format!(
            "Remove-Item -Path {} -Recurse -Force -ErrorAction SilentlyContinue",
            ps_quote(&key_path)
        );
        let _ = run_powershell(&cleanup, 30_000).await;
        if let Some(value) = previous_appdata {
            std::env::set_var("APPDATA", value);
        } else {
            std::env::remove_var("APPDATA");
        }
        let _ = std::fs::remove_dir_all(backup_dir);
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "moves a disposable shortcut; run manually with --ignored"]
    async fn startup_folder_disable_enable_round_trip() {
        use serde_json::json;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or(0);
        let startup = std::env::temp_dir().join(format!("sweep-startup-folder-{stamp}"));
        std::fs::create_dir_all(&startup).expect("startup dir");
        let shortcut = startup.join("SweepTest.lnk");
        std::fs::write(&shortcut, b"fake shortcut").expect("shortcut");

        let backup_dir = std::env::temp_dir().join(format!("sweep-startup-backup-{stamp}"));
        std::fs::create_dir_all(&backup_dir).expect("backup dir");
        let previous_appdata = std::env::var("APPDATA").ok();
        std::env::set_var("APPDATA", &backup_dir);

        let item = json!({
            "name": "SweepTest",
            "source": "folder",
            "origin": "folder",
            "scope": "user",
            "path": shortcut.to_string_lossy(),
        });
        let disable = set_startup_enabled(&item, false).await;
        assert!(disable.ok, "disable failed: {:?}", disable.message);
        assert!(!shortcut.exists(), "shortcut should have been moved away");

        let disabled = json!({
            "name": "SweepTest",
            "source": "disabled",
            "origin": "folder",
            "scope": "user",
            "path": shortcut.to_string_lossy(),
        });
        let enable = set_startup_enabled(&disabled, true).await;
        assert!(enable.ok, "enable failed: {:?}", enable.message);
        assert_eq!(
            std::fs::read(&shortcut).unwrap_or_default(),
            b"fake shortcut",
            "shortcut content should be restored"
        );

        if let Some(value) = previous_appdata {
            std::env::set_var("APPDATA", value);
        } else {
            std::env::remove_var("APPDATA");
        }
        let _ = std::fs::remove_dir_all(startup);
        let _ = std::fs::remove_dir_all(backup_dir);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn clean_uses_cli_summary_for_freed_bytes() {
        let (dir, cli) = fake_cli(
            "summary",
            "Write-Output 'Removed: 2.0MB | Items: 3'\nexit 0\n",
        );
        let (_sender, mut receiver) = tokio::sync::watch::channel(false);
        let outcome = timeout(
            Duration::from_secs(20),
            run_clean_stream(&cli, &CleanOptions::default(), |_| {}, &mut receiver),
        )
        .await
        .expect("clean should finish");
        assert_eq!(outcome.status, crate::task::TaskStatus::Completed);
        assert_eq!(outcome.freed_bytes, 2 * 1024 * 1024);
        assert!(outcome
            .summary
            .as_deref()
            .unwrap_or("")
            .contains("Removed: 2.0MB"));
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod parse_tests {
    use super::*;

    #[test]
    fn parses_windows_preview_items_and_totals() {
        let text = "Caches\n  Chrome (12 items, 1.5 GB dry)\n  Temp (3 items, 500 MB dry)\nPotential space: 2 GB | Items: 15\nFree space: 100 GB\n";
        let preview = parse_clean_preview(text, true, None, 7);
        assert!(preview.done);
        assert!(!preview.partial);
        assert_eq!(preview.run_id, 7);
        assert_eq!(preview.sections.len(), 1);
        assert_eq!(preview.sections[0].name, "Caches");
        assert_eq!(preview.sections[0].items.len(), 2);
        assert_eq!(preview.sections[0].items[0].name, "Chrome");
        assert_eq!(preview.sections[0].items[0].count, 12);
        assert_eq!(preview.sections[0].items[0].size_bytes, 1_610_612_736);
        assert_eq!(preview.total_bytes, 2_147_483_648);
        assert_eq!(preview.item_count, 15);
        assert_eq!(preview.free_bytes, Some(107_374_182_400));
    }

    #[test]
    fn parses_mac_preview_lines() {
        let text = "Caches · 1.2 GB dry\nLogs · 300 MB dry\nPotential space: 1.5 GB\n";
        let preview = parse_clean_preview(text, false, None, 1);
        assert!(preview.partial);
        // Lines without a category header land in the synthetic "其他" section.
        assert_eq!(preview.sections.len(), 1);
        assert_eq!(preview.sections[0].name, "其他");
        assert_eq!(preview.sections[0].items.len(), 2);
        assert_eq!(preview.total_bytes, 1_610_612_736);
    }

    #[test]
    fn errors_clear_totals_and_flag_permission_limits() {
        let preview = parse_clean_preview(
            "Caches\n  Chrome (1 items, 10 MB dry)\nAccess denied\n",
            false,
            Some("失败".to_string()),
            2,
        );
        assert_eq!(preview.total_bytes, 0);
        assert_eq!(preview.item_count, 0);
        assert!(preview.permission_limited);
        assert_eq!(preview.error.as_deref(), Some("失败"));
    }

    #[test]
    fn strips_ansi_sequences() {
        assert_eq!(strip_ansi("\u{1b}[31mred\u{1b}[0m"), "red");
    }

    #[test]
    fn blocks_critical_and_self_pids() {
        assert!(kill_block_reason(0).is_some());
        assert!(kill_block_reason(4).is_some());
        assert!(kill_block_reason(std::process::id()).is_some());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn parses_mac_size_text() {
        assert_eq!(parse_size_text("1.5 GB"), Some(1_610_612_736));
        assert_eq!(parse_size_text("512 KB"), Some(524_288));
        assert_eq!(parse_size_text("n/a"), None);
    }
}
