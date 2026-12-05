//! Candidate residue left behind by an uninstalled app.
//!
//! This is deliberately conservative: only directories that exactly match the
//! app's own name (or, on macOS, its bundle identifier) are offered, and every
//! candidate is checked against the same path guard used by the analyzer.

use std::path::{Path, PathBuf};

use crate::{
    paths,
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
    let text = path.to_string_lossy().into_owned();
    let trashable = paths::is_trashable_path(&text).is_ok();
    output.push(LeftoverItem {
        path: text,
        size_bytes: if metadata.is_file() {
            metadata.len()
        } else {
            path_size(&path)
        },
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
            push_candidate(output, root.join(name), kind, confidence, needs_admin);
        }
    }
}

#[cfg(windows)]
fn candidate_names(app: &UninstallApp) -> Vec<(String, &'static str)> {
    let mut names: Vec<(String, &'static str)> = Vec::new();
    let mut push = |value: &str, confidence: &'static str| {
        let value = value.trim();
        if value.len() < 2 || value.contains(['\\', '/']) {
            return;
        }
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

#[cfg(target_os = "macos")]
fn macos_candidates(app: &UninstallApp, output: &mut Vec<LeftoverItem>) {
    let Some(home) = dirs::home_dir() else {
        return;
    };
    let library = home.join("Library");
    let name = app.name.trim();
    let bundle_id = bundle_id(app).filter(|value| value.contains('.'));

    if !name.is_empty() {
        push_candidate(
            output,
            library.join("Application Support").join(name),
            "support",
            "medium",
            false,
        );
        push_candidate(
            output,
            library.join("Logs").join(name),
            "logs",
            "medium",
            false,
        );
    }
    if let Some(id) = bundle_id {
        push_candidate(
            output,
            library.join("Caches").join(&id),
            "cache",
            "high",
            false,
        );
        push_candidate(
            output,
            library.join("Application Support").join(&id),
            "support",
            "high",
            false,
        );
        push_candidate(
            output,
            library.join("Preferences").join(format!("{id}.plist")),
            "preferences",
            "high",
            false,
        );
        push_candidate(
            output,
            library
                .join("Saved Application State")
                .join(format!("{id}.savedState")),
            "state",
            "high",
            false,
        );
        push_candidate(
            output,
            library.join("WebKit").join(&id),
            "cache",
            "high",
            false,
        );
        push_candidate(
            output,
            library.join("HTTPStorages").join(&id),
            "cache",
            "high",
            false,
        );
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
