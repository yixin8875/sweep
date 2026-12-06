//! User-editable Mole preferences that live outside state.json.
//!
//! The whitelist is owned by the Mole CLI, so the app edits the same file the
//! CLI reads and keeps every comment, blank line, and unrelated entry intact.

use std::path::{Path, PathBuf};

use crate::types::WhitelistData;

const DEFAULT_HEADER: &str = "\
# Mole Whitelist - Paths listed here will never be cleaned
# One absolute path per line. Comments and blank lines are kept as-is.
#
";

pub fn whitelist_path() -> PathBuf {
    if let Ok(value) = std::env::var("SWEEP_WHITELIST_FILE") {
        let value = value.trim();
        if !value.is_empty() {
            return PathBuf::from(value);
        }
    }
    let base = dirs::home_dir()
        .unwrap_or_default()
        .join(".config")
        .join("mole");
    #[cfg(windows)]
    {
        base.join("whitelist.txt")
    }
    #[cfg(target_os = "macos")]
    {
        // Older Windows-first builds wrote whitelist.txt even on macOS; keep
        // using it when present, otherwise follow the macOS CLI's filename.
        let txt = base.join("whitelist.txt");
        if txt.exists() {
            txt
        } else {
            base.join("whitelist")
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        base.join("whitelist.txt")
    }
}

pub fn read_whitelist() -> WhitelistData {
    read_whitelist_at(&whitelist_path())
}

fn read_whitelist_at(path: &Path) -> WhitelistData {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let entries = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_string)
        .collect();
    WhitelistData {
        path: path.to_string_lossy().into_owned(),
        entries,
        exists: path.exists(),
    }
}

pub fn add_whitelist_entry(entry: &str) -> Result<WhitelistData, String> {
    let path = whitelist_path();
    add_whitelist_entry_at(&path, entry)?;
    Ok(read_whitelist_at(&path))
}

pub fn remove_whitelist_entry(entry: &str) -> Result<WhitelistData, String> {
    let path = whitelist_path();
    remove_whitelist_entry_at(&path, entry)?;
    Ok(read_whitelist_at(&path))
}

pub fn is_absolute_user_path(value: &str) -> bool {
    let value = value.trim();
    if value.is_empty() || value.contains(['\n', '\r']) {
        return false;
    }
    #[cfg(windows)]
    {
        let bytes = value.as_bytes();
        let drive = bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'\\' | b'/');
        let unc = value.starts_with("\\\\");
        drive || unc
    }
    #[cfg(not(windows))]
    {
        value.starts_with('/')
    }
}

fn same_entry(left: &str, right: &str) -> bool {
    if cfg!(windows) {
        left.eq_ignore_ascii_case(right)
    } else {
        left == right
    }
}

fn add_whitelist_entry_at(path: &Path, entry: &str) -> Result<(), String> {
    let entry = entry.trim();
    if !is_absolute_user_path(entry) {
        return Err("请输入绝对路径（例如 C:\\Users\\me\\Project 或 /Users/me/Project）".into());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("无法创建 Mole 配置目录: {error}"))?;
    }
    let existing = std::fs::read_to_string(path).unwrap_or_default();
    if existing
        .lines()
        .map(str::trim)
        .any(|line| !line.starts_with('#') && same_entry(line, entry))
    {
        return Ok(());
    }
    let mut text = if existing.is_empty() {
        DEFAULT_HEADER.to_string()
    } else {
        existing
    };
    if !text.ends_with('\n') && !text.is_empty() {
        text.push('\n');
    }
    text.push_str(entry);
    text.push('\n');
    crate::state::write_atomic(path, text.as_bytes())
        .map_err(|error| format!("无法写入白名单: {error}"))
}

fn remove_whitelist_entry_at(path: &Path, entry: &str) -> Result<(), String> {
    let entry = entry.trim();
    let text = std::fs::read_to_string(path).unwrap_or_default();
    if text.is_empty() {
        return Ok(());
    }
    let mut kept = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if !trimmed.starts_with('#') && same_entry(trimmed, entry) {
            continue;
        }
        kept.push_str(line);
    }
    crate::state::write_atomic(path, kept.as_bytes())
        .map_err(|error| format!("无法写入白名单: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "sweep-prefs-{}-{}-{name}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("whitelist.txt")
    }

    fn sample_path() -> &'static str {
        if cfg!(windows) {
            "C:\\Users\\me\\Important Project"
        } else {
            "/Users/me/Important Project"
        }
    }

    #[test]
    fn validates_absolute_paths() {
        assert!(is_absolute_user_path(sample_path()));
        assert!(!is_absolute_user_path("relative/dir"));
        assert!(!is_absolute_user_path(""));
        assert!(!is_absolute_user_path("C:\\line\nbreak"));
    }

    #[test]
    fn add_preserves_comments_and_dedupes() {
        let path = scratch("add");
        std::fs::write(&path, "# keep me\n\nC:\\existing\n").unwrap();
        add_whitelist_entry_at(&path, sample_path()).unwrap();
        add_whitelist_entry_at(&path, sample_path()).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# keep me"));
        assert!(text.contains("C:\\existing"));
        assert_eq!(text.matches(sample_path()).count(), 1);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn remove_leaves_comments_and_other_entries() {
        let path = scratch("remove");
        std::fs::write(
            &path,
            format!("# header\n\nC:\\keep\n{}\n\nC:\\last\n", sample_path()),
        )
        .unwrap();
        remove_whitelist_entry_at(&path, sample_path()).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "# header\n\nC:\\keep\n\nC:\\last\n");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn rejects_relative_entries() {
        let path = scratch("reject");
        let error = add_whitelist_entry_at(&path, "not/absolute").unwrap_err();
        assert!(error.contains("绝对路径"));
        assert!(!path.exists());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
