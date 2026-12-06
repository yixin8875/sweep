//! Candidate residue left behind by an uninstalled app.
//!
//! This is deliberately conservative: only directories that exactly match the
//! app's own name (or, on macOS, its bundle identifier) are offered, and every
//! candidate is checked against the same path guard used by the analyzer.

use std::path::{Path, PathBuf};

use crate::{
    cli, paths,
    types::{LeftoverItem, UninstallApp},
};

const SIZE_ENTRY_CAP: usize = 5_000;

/// Publishers whose name matches directories shared by many products.
const GENERIC_PUBLISHERS: &[&str] = &[
    "apple",
    "apple inc.",
    "adobe",
    "google",
    "google llc",
    "intel",
    "microsoft",
    "microsoft corporation",
    "mozilla",
    "nvidia",
    "oracle",
    "realtek",
    "valve",
    "valve corporation",
    "python software foundation",
    "github",
    "jetbrains",
    "steam",
];

pub fn find_leftovers(app: &UninstallApp) -> Vec<LeftoverItem> {
    let mut items = Vec::new();
    #[cfg(windows)]
    windows_candidates(app, &mut items);
    #[cfg(target_os = "macos")]
    macos_candidates(app, &mut items);

    items.sort_by_key(|item| std::cmp::Reverse(item.size_bytes));
    items.dedup_by(|left, right| {
        if cfg!(windows) {
            left.path.eq_ignore_ascii_case(&right.path)
        } else {
            left.path == right.path
        }
    });
    items
}

fn push_candidate(
    output: &mut Vec<LeftoverItem>,
    path: PathBuf,
    root: &Path,
    kind: &str,
    confidence: &str,
    needs_admin: bool,
) {
    let path = paths::strip_verbatim(path);
    let Ok(metadata) = std::fs::symlink_metadata(&path) else {
        return;
    };
    if metadata.file_type().is_symlink() {
        return;
    }
    if !(metadata.is_dir() || metadata.is_file()) {
        return;
    }
    // App metadata comes from uninstall entries and Info.plist files. A value
    // such as `..` or an absolute bundle id would otherwise escape the
    // directory the candidate is supposed to live in, so require the resolved
    // candidate to be a direct child of the resolved root.
    let Ok(canonical) = std::fs::canonicalize(&path) else {
        return;
    };
    let canonical = paths::strip_verbatim(canonical);
    let Ok(root_canonical) = std::fs::canonicalize(root) else {
        return;
    };
    let root_canonical = paths::strip_verbatim(root_canonical);
    if canonical.parent() != Some(root_canonical.as_path()) {
        return;
    }
    let text = path.to_string_lossy().into_owned();
    // Leftover cleanup may include reviewed per-machine folders such as
    // `C:\ProgramData\<app>`; the trash command re-checks the scan allowlist.
    let trashable = paths::is_trashable_leftover_path(&text).is_ok();
    output.push(LeftoverItem {
        path: text,
        size_bytes: if metadata.is_file() {
            metadata.len()
        } else {
            path_size(&path)
        },
        source: "file".to_string(),
        kind: kind.to_string(),
        confidence: confidence.to_string(),
        needs_admin,
        trashable,
    });
}

fn path_size(path: &Path) -> u64 {
    let mut total = 0u64;
    let mut seen = 0usize;
    let mut stack = vec![path.to_path_buf()];
    while let Some(current) = stack.pop() {
        if seen >= SIZE_ENTRY_CAP {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen >= SIZE_ENTRY_CAP {
                break;
            }
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                stack.push(entry.path());
            } else {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    total
}

/// A single file-name segment derived from app metadata. Rejects separators,
/// relative jumps, reserved device names, and names Windows cannot store.
fn safe_segment(value: &str) -> Option<&str> {
    let value = value.trim();
    if value.len() < 2 {
        return None;
    }
    if value.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|', '\0']) {
        return None;
    }
    if value.chars().any(char::is_control) {
        return None;
    }
    if value.ends_with('.') || value.ends_with(' ') {
        return None;
    }
    const RESERVED: &[&str] = &[
        "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
        "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
    ];
    let stem = value.split('.').next().unwrap_or(value);
    if RESERVED
        .iter()
        .any(|reserved| stem.eq_ignore_ascii_case(reserved))
    {
        return None;
    }
    Some(value)
}

#[cfg(any(target_os = "macos", test))]
fn valid_bundle_id(value: &str) -> bool {
    let value = value.trim();
    !value.is_empty()
        && value.len() <= 255
        && value.contains('.')
        && !value.starts_with('.')
        && !value.ends_with('.')
        && !value.split('.').any(str::is_empty)
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_')
        })
}

#[cfg(windows)]
fn windows_candidates(app: &UninstallApp, output: &mut Vec<LeftoverItem>) {
    let names = candidate_names(app);
    for (variable, kind, needs_admin) in [
        ("LOCALAPPDATA", "cache", false),
        ("APPDATA", "support", false),
        ("PROGRAMDATA", "support", true),
    ] {
        let Ok(root) = std::env::var(variable) else {
            continue;
        };
        if root.trim().is_empty() {
            continue;
        }
        let root = PathBuf::from(root);
        for (name, confidence) in &names {
            push_candidate(
                output,
                root.join(name),
                &root,
                kind,
                confidence,
                needs_admin,
            );
        }
    }
}

#[cfg(windows)]
fn candidate_names(app: &UninstallApp) -> Vec<(String, &'static str)> {
    let mut names: Vec<(String, &'static str)> = Vec::new();
    let mut push = |value: &str, confidence: &'static str| {
        let Some(value) = safe_segment(value) else {
            return;
        };
        if names
            .iter()
            .any(|(existing, _)| existing.eq_ignore_ascii_case(value))
        {
            return;
        }
        names.push((value.to_string(), confidence));
    };
    push(&app.name, "high");
    let compact = app.name.replace(' ', "");
    if compact.len() >= 3 && compact != app.name {
        push(&compact, "medium");
    }
    if let Some(publisher) = app.publisher.as_deref() {
        let lower = publisher.trim().to_lowercase();
        if !GENERIC_PUBLISHERS.contains(&lower.as_str()) {
            push(publisher, "medium");
        }
    }
    names
}

/// Registry children of `Software` that are owned by the OS or shared by many
/// products. A candidate whose first segment after `Software` is one of these
/// is never offered.
const BLOCKED_REGISTRY_ROOTS: &[&str] = &[
    "classes",
    "clients",
    "currentversion",
    "microsoft",
    "policies",
    "registeredapplications",
    "uninstall",
    "windows",
    "wow6432node",
];

/// Hives and roots checked for a matching uninstall entry.
#[cfg(windows)]
const UNINSTALL_ROOTS: &[(&str, bool)] = &[
    (
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall",
        false,
    ),
    (
        r"HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall",
        true,
    ),
    (
        r"HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        true,
    ),
];

const REGISTRY_SCAN_TIMEOUT_MS: u64 = 25_000;

/// Whether a registry key is narrow enough that Sweep may remove it.
///
/// Allowed shapes:
/// - `HKCU|HKLM\Software\<App>` or `...\Software\<Publisher>\<App>`
/// - `...\Software\WOW6432Node\<App>` / `<Publisher>\<App>`
/// - `...\Software\Microsoft\Windows\CurrentVersion\Uninstall\<id>`
///
/// Everything else is rejected: other hives, `Classes`, `Policies`, bare
/// `Microsoft`, `Windows`, and paths that are too short or contain shell
/// metacharacters.
pub fn is_safe_registry_key(key: &str) -> bool {
    let key = key.trim();
    if key.is_empty() || key.len() > 512 {
        return false;
    }
    if key.chars().any(|character| {
        matches!(
            character,
            '\n' | '\r' | '"' | '\'' | '*' | '?' | '|' | '<' | '>' | '%' | '&'
        )
    }) {
        return false;
    }
    let normalized = key.replace('/', "\\");
    let parts: Vec<&str> = normalized
        .split('\\')
        .filter(|part| !part.trim().is_empty())
        .collect();
    if parts.len() < 3 || parts.len() > 12 {
        return false;
    }
    if parts.iter().any(|part| *part == "." || *part == "..") {
        return false;
    }
    let hive = parts[0].to_ascii_uppercase();
    if !matches!(
        hive.as_str(),
        "HKCU" | "HKEY_CURRENT_USER" | "HKLM" | "HKEY_LOCAL_MACHINE"
    ) {
        return false;
    }
    let lower: Vec<String> = parts.iter().map(|part| part.to_ascii_lowercase()).collect();
    if lower[1] != "software" {
        return false;
    }
    let mut index = 2;
    if lower.get(index).map(String::as_str) == Some("wow6432node") {
        index += 1;
    }
    let is_uninstall = lower.get(index).map(String::as_str) == Some("microsoft")
        && lower.get(index + 1).map(String::as_str) == Some("windows")
        && lower.get(index + 2).map(String::as_str) == Some("currentversion")
        && lower.get(index + 3).map(String::as_str) == Some("uninstall");
    if is_uninstall {
        return parts.len() > index + 4;
    }
    let Some(segment) = lower.get(index) else {
        return false;
    };
    if BLOCKED_REGISTRY_ROOTS.contains(&segment.as_str()) {
        return false;
    }
    true
}

/// Registry keys directly associated with the app's name or publisher.
#[cfg(windows)]
fn registry_key_candidates(app: &UninstallApp) -> Vec<(String, &'static str, bool)> {
    let mut keys: Vec<(String, &'static str, bool)> = Vec::new();
    let name = app.name.trim();
    if name.len() < 2 || name.contains(['\\', '/', '%', '\'', '"']) {
        return keys;
    }
    let mut push = |key: String, confidence: &'static str| {
        if !is_safe_registry_key(&key) {
            return;
        }
        if keys
            .iter()
            .any(|(existing, _, _)| existing.eq_ignore_ascii_case(&key))
        {
            return;
        }
        let needs_admin = key.to_ascii_uppercase().starts_with("HKLM\\");
        keys.push((key, confidence, needs_admin));
    };
    for hive in ["HKCU", "HKLM"] {
        push(format!("{hive}\\Software\\{name}"), "high");
    }
    push(format!("HKLM\\Software\\WOW6432Node\\{name}"), "high");
    let compact = name.replace(' ', "");
    if compact.len() >= 3 && compact != name {
        for hive in ["HKCU", "HKLM"] {
            push(format!("{hive}\\Software\\{compact}"), "medium");
        }
    }
    if let Some(publisher) = app.publisher.as_deref() {
        let publisher = publisher.trim();
        let lower = publisher.to_lowercase();
        if publisher.len() >= 2
            && !publisher.contains(['\\', '/', '%', '\'', '"'])
            && !GENERIC_PUBLISHERS.contains(&lower.as_str())
        {
            for hive in ["HKCU", "HKLM"] {
                push(format!("{hive}\\Software\\{publisher}\\{name}"), "medium");
            }
        }
    }
    keys
}

#[cfg(windows)]
fn registry_scan_script(candidates: &[(String, &'static str, bool)], name: &str) -> String {
    let mut script = String::from(
        "$ErrorActionPreference='SilentlyContinue'\n\
         $found=New-Object System.Collections.Generic.List[object]\n\
         $tested=@(\n",
    );
    let tested: Vec<String> = candidates
        .iter()
        .map(|(key, _, _)| {
            let provider = key.replacen('\\', ":\\", 1);
            format!(
                "  @{{ Path={}; Root={} }}",
                cli::ps_quote(&provider),
                cli::ps_quote(key)
            )
        })
        .collect();
    script.push_str(&tested.join(",\n"));
    script.push_str(
        "\n)\n\
         foreach ($root in $tested) {\n\
           if (Test-Path -LiteralPath $root.Path) {\n\
             $item=Get-Item -LiteralPath $root.Path -ErrorAction SilentlyContinue\n\
             if ($item) {\n\
               $count=@(Get-ChildItem -LiteralPath $root.Path -Force -ErrorAction SilentlyContinue).Count\n\
               $found.Add([pscustomobject]@{ path=$root.Root; uninstall=$false; subkeys=$count })\n\
             }\n\
           }\n\
         }\n\
         $uninstallRoots=@(\n",
    );
    let roots: Vec<String> = UNINSTALL_ROOTS
        .iter()
        .map(|(root, _)| {
            let provider = root.replacen('\\', ":\\", 1);
            format!(
                "  @{{ Path={}; Root={} }}",
                cli::ps_quote(&provider),
                cli::ps_quote(root)
            )
        })
        .collect();
    script.push_str(&roots.join(",\n"));
    script.push_str(&format!(
        "\n)\n\
         $name={}\n\
         foreach ($root in $uninstallRoots) {{\n\
           Get-ChildItem -LiteralPath $root.Path -ErrorAction SilentlyContinue | ForEach-Object {{\n\
             $entry=$_\n\
             $props=Get-ItemProperty -LiteralPath $entry.PSPath -ErrorAction SilentlyContinue\n\
             if ($props -and $props.DisplayName -and ($props.DisplayName -ieq $name)) {{\n\
               $count=@(Get-ChildItem -LiteralPath $entry.PSPath -Force -ErrorAction SilentlyContinue).Count\n\
               $found.Add([pscustomobject]@{{ path=($root.Root + '\\' + $entry.PSChildName); uninstall=$true; subkeys=$count }})\n\
             }}\n\
           }}\n\
         }}\n\
         ConvertTo-Json -InputObject $found -Compress -Depth 3\n",
        cli::ps_quote(name)
    ));
    script
}

/// Scan the registry for keys that belong to an app that is no longer
/// installed. The scan never writes; every returned key still has to pass
/// [`is_safe_registry_key`] before the UI will offer it.
#[cfg(windows)]
pub async fn registry_candidates(
    app: &UninstallApp,
    is_admin: bool,
) -> Result<Vec<LeftoverItem>, String> {
    let candidates = registry_key_candidates(app);
    let name = app.name.trim();
    if name.len() < 2 {
        return Ok(Vec::new());
    }
    let script = registry_scan_script(&candidates, name);
    let output = cli::run_powershell(&script, REGISTRY_SCAN_TIMEOUT_MS)
        .await
        .map_err(|error| format!("注册表扫描失败：{error}"))?;
    let text = output.trim().trim_start_matches('\u{feff}');
    let records = serde_json::from_str::<Vec<serde_json::Value>>(text)
        .map_err(|_| "无法解析注册表扫描结果".to_string())?;

    let mut items: Vec<LeftoverItem> = Vec::new();
    for record in records {
        let Some(path) = record.get("path").and_then(|value| value.as_str()) else {
            continue;
        };
        if !is_safe_registry_key(path) {
            continue;
        }
        let uninstall = record
            .get("uninstall")
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        let subkeys = record
            .get("subkeys")
            .and_then(|value| value.as_u64())
            .unwrap_or(0);
        let candidate = candidates
            .iter()
            .find(|(key, _, _)| key.eq_ignore_ascii_case(path));
        let mut confidence = candidate
            .map(|(_, confidence, _)| *confidence)
            .unwrap_or("medium");
        if uninstall {
            confidence = "high";
        }
        if subkeys > 50 {
            confidence = "medium";
        }
        let needs_admin = path.to_ascii_uppercase().starts_with("HKLM\\");
        if items
            .iter()
            .any(|item| item.path.eq_ignore_ascii_case(path))
        {
            continue;
        }
        items.push(LeftoverItem {
            path: path.replace('/', "\\"),
            size_bytes: 0,
            source: "registry".to_string(),
            kind: "registry".to_string(),
            confidence: confidence.to_string(),
            needs_admin,
            trashable: !needs_admin || is_admin,
        });
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.confidence == "high"));
    Ok(items)
}

#[cfg(not(windows))]
pub async fn registry_candidates(
    _app: &UninstallApp,
    _is_admin: bool,
) -> Result<Vec<LeftoverItem>, String> {
    Ok(Vec::new())
}

#[cfg(target_os = "macos")]
fn macos_candidates(app: &UninstallApp, output: &mut Vec<LeftoverItem>) {
    let Some(home) = dirs::home_dir() else {
        return;
    };
    let library = home.join("Library");
    let bundle_id = bundle_id(app).filter(|value| valid_bundle_id(value));

    if let Some(name) = safe_segment(&app.name) {
        let support = library.join("Application Support");
        push_candidate(
            output,
            support.join(name),
            &support,
            "support",
            "medium",
            false,
        );
        let logs = library.join("Logs");
        push_candidate(output, logs.join(name), &logs, "logs", "medium", false);
    }
    if let Some(id) = bundle_id {
        let caches = library.join("Caches");
        push_candidate(output, caches.join(&id), &caches, "cache", "high", false);
        let support = library.join("Application Support");
        push_candidate(
            output,
            support.join(&id),
            &support,
            "support",
            "high",
            false,
        );
        let preferences = library.join("Preferences");
        push_candidate(
            output,
            preferences.join(format!("{id}.plist")),
            &preferences,
            "preferences",
            "high",
            false,
        );
        let state = library.join("Saved Application State");
        push_candidate(
            output,
            state.join(format!("{id}.savedState")),
            &state,
            "state",
            "high",
            false,
        );
        let webkit = library.join("WebKit");
        push_candidate(output, webkit.join(&id), &webkit, "cache", "high", false);
        let storages = library.join("HTTPStorages");
        push_candidate(
            output,
            storages.join(&id),
            &storages,
            "cache",
            "high",
            false,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, publisher: Option<&str>) -> UninstallApp {
        UninstallApp {
            name: name.to_string(),
            id: name.to_lowercase(),
            source: "registry".to_string(),
            version: None,
            publisher: publisher.map(str::to_string),
            path: None,
            size: None,
            size_bytes: None,
            icon: None,
            uninstall_string: None,
            icon_source: None,
            unsupported_reason: None,
        }
    }

    #[test]
    fn accepts_app_keys_and_uninstall_entries() {
        for key in [
            r"HKCU\Software\Example",
            r"HKCU\Software\Example Studio\Example",
            r"HKLM\Software\Example",
            r"HKLM\Software\WOW6432Node\Example",
            r"HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\Example",
        ] {
            assert!(is_safe_registry_key(key), "{key} should be accepted");
        }
    }

    #[test]
    fn rejects_shared_or_sensitive_roots() {
        for key in [
            r"HKCU\Software",
            r"HKCU\Software\Microsoft",
            r"HKCU\Software\Microsoft\Windows",
            r"HKLM\Software\Classes",
            r"HKLM\Software\Policies",
            r"HKCU\Software\WOW6432Node",
            r"HKLM\Software\Microsoft\Windows\CurrentVersion",
            r"HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall",
            r"HKU\Software\Example",
            r"HKCU\System\Example",
        ] {
            assert!(!is_safe_registry_key(key), "{key} should be rejected");
        }
    }

    #[test]
    fn rejects_malformed_keys() {
        for key in [
            "",
            "HKCU",
            r"HKCU\Software\",
            r"HKCU\Software\Example\*\Child",
            r"HKCU\Software\Example'; Remove-Item C:\ -Recurse",
            r"HKCU\Software\Example%PATH%",
            r"HKCU\Software\..\Microsoft",
        ] {
            assert!(!is_safe_registry_key(key), "{key:?} should be rejected");
        }
    }

    #[cfg(windows)]
    #[test]
    fn candidates_use_exact_name_and_skip_generic_publishers() {
        let keys = registry_key_candidates(&app("Example App", Some("Example Studio")));
        let paths: Vec<&str> = keys.iter().map(|(key, _, _)| key.as_str()).collect();
        assert!(paths.contains(&r"HKCU\Software\Example App"));
        assert!(paths.contains(&r"HKLM\Software\WOW6432Node\Example App"));
        assert!(paths.contains(&r"HKCU\Software\Example Studio\Example App"));
        assert!(paths.contains(&r"HKCU\Software\ExampleApp"));

        let generic = registry_key_candidates(&app("Example", Some("Microsoft Corporation")));
        assert!(!generic
            .iter()
            .any(|(key, _, _)| key.contains(r"Microsoft Corporation")));
    }

    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread")]
    async fn registry_scan_script_returns_empty_json_array_for_unknown_app() {
        let app = app("Sweep Registry Test App 0F3A", None);
        let script = registry_scan_script(&registry_key_candidates(&app), app.name.trim());
        let output = cli::run_powershell(&script, 20_000)
            .await
            .expect("registry scan script should run");
        assert_eq!(output.trim().trim_start_matches('\u{feff}'), "[]");
        assert!(registry_candidates(&app, false)
            .await
            .expect("registry candidates")
            .is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn candidates_mark_machine_hive_as_admin() {
        let keys = registry_key_candidates(&app("Example", None));
        let machine = keys
            .iter()
            .find(|(key, _, _)| key == r"HKLM\Software\Example")
            .expect("machine key");
        assert!(machine.2);
        let user = keys
            .iter()
            .find(|(key, _, _)| key == r"HKCU\Software\Example")
            .expect("user key");
        assert!(!user.2);
    }

    #[test]
    fn rejects_unsafe_leftover_segments() {
        for value in [
            "", ".", "..", "...", "a/b", "a\\b", "C:name", "*.log", "CON", "LPT1", "name.", "a\tb",
        ] {
            assert!(
                safe_segment(value).is_none(),
                "{value:?} should be rejected"
            );
        }
        for value in [
            "Example App",
            "示例应用",
            "node.js",
            "App-2",
            "My App (x64)",
        ] {
            assert_eq!(
                safe_segment(value),
                Some(value),
                "{value:?} should be accepted"
            );
        }
    }

    #[test]
    fn rejects_unsafe_bundle_ids() {
        for value in [
            "",
            ".",
            "..",
            "com..example",
            "/Users/me/Documents",
            "../Library",
            "com.example/app",
            "com.example:1",
            ".hidden",
            "trailing.",
        ] {
            assert!(!valid_bundle_id(value), "{value:?} should be rejected");
        }
        for value in [
            "com.example.app",
            "org.mozilla.firefox",
            "com.example-app_2",
        ] {
            assert!(valid_bundle_id(value), "{value:?} should be accepted");
        }
    }

    #[cfg(windows)]
    #[test]
    fn candidate_names_reject_parent_segments() {
        assert!(candidate_names(&app("..", Some(".."))).is_empty());
        assert!(candidate_names(&app("Example App", Some("..")))
            .iter()
            .any(|(name, confidence)| name == "Example App" && *confidence == "high"));
    }
}

#[cfg(target_os = "macos")]
fn bundle_id(app: &UninstallApp) -> Option<String> {
    let app_path = app.path.as_deref().map(PathBuf::from)?;
    let bundle = app_path
        .ancestors()
        .find(|path| path.extension().map(|ext| ext == "app").unwrap_or(false))?
        .to_path_buf();
    let plist = bundle.join("Contents").join("Info.plist");
    let output = std::process::Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
        .arg(&plist)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let id = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if id.is_empty() || id == "—" {
        None
    } else {
        Some(id)
    }
}
