use std::path::{Path, PathBuf};

/// Tauri returns canonical Windows paths prefixed with `\\?\`. PowerShell's
/// Join-Path rejects those, and string prefix checks must not see them either,
/// so every path that crosses a process or comparison boundary is normalized.
pub fn strip_verbatim(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path
}

#[derive(Debug, Clone)]
pub struct ProtectedRoots {
    pub home: Option<PathBuf>,
    pub system: Vec<PathBuf>,
}

fn resolve(path: &Path) -> PathBuf {
    std::fs::canonicalize(path)
        .map(strip_verbatim)
        .unwrap_or_else(|_| strip_verbatim(path.to_path_buf()))
}

/// Roots that must never be moved to the trash from the analyzer. The user
/// profile itself is protected; its children are valid cleanup targets.
pub fn protected_roots() -> ProtectedRoots {
    let home = dirs::home_dir().map(|path| resolve(&path));
    let mut system = Vec::new();

    #[cfg(windows)]
    {
        for key in [
            "SystemRoot",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramData",
        ] {
            if let Ok(value) = std::env::var(key) {
                if !value.trim().is_empty() {
                    system.push(resolve(Path::new(&value)));
                }
            }
        }
        if let Ok(drive) = std::env::var("SystemDrive") {
            if !drive.trim().is_empty() {
                system.push(resolve(Path::new(&format!(r"{drive}\Recovery"))));
                system.push(resolve(Path::new(&format!(r"{drive}\$Recycle.Bin"))));
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        for path in [
            "/System",
            "/Library",
            "/usr",
            "/bin",
            "/sbin",
            "/private",
            "/etc",
            "/var",
            "/Applications",
        ] {
            system.push(resolve(Path::new(path)));
        }
    }

    ProtectedRoots { home, system }
}

fn normalized(path: &Path) -> String {
    let text = strip_verbatim(path.to_path_buf())
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_string();
    #[cfg(windows)]
    {
        text.to_lowercase()
    }
    #[cfg(not(windows))]
    {
        text
    }
}

fn same_path(left: &Path, right: &Path) -> bool {
    normalized(left) == normalized(right)
}

fn is_within(target: &Path, root: &Path) -> bool {
    let target = normalized(target);
    let root = normalized(root);
    if root.is_empty() {
        return true;
    }
    target == root || target.starts_with(&format!("{root}{}", std::path::MAIN_SEPARATOR))
}

/// Pure classification used by the trash guard and by unit tests. `canonical`
/// must already be resolved and have its verbatim prefix removed.
pub fn classify_path(canonical: &Path, roots: &ProtectedRoots) -> Result<(), String> {
    if canonical.parent().is_none() {
        return Err("系统根目录受保护".to_string());
    }
    if let Some(home) = roots.home.as_ref() {
        if same_path(canonical, home) {
            return Err("用户主目录受保护".to_string());
        }
    }
    for root in &roots.system {
        if is_within(canonical, root) {
            return Err("系统目录受保护".to_string());
        }
    }
    Ok(())
}

/// Viewing a protected path is harmless; only deletion needs the full guard.
pub fn is_viewable_path(target: &str) -> bool {
    !target.trim().is_empty() && Path::new(target).exists()
}

pub fn is_trashable_path(target: &str) -> Result<(), String> {
    if target.trim().is_empty() {
        return Err("路径为空".to_string());
    }
    let path = Path::new(target);
    if !path.exists() {
        return Err("路径不存在".to_string());
    }
    let canonical = resolve(path);
    classify_path(&canonical, &protected_roots())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    fn windows_roots() -> ProtectedRoots {
        ProtectedRoots {
            home: Some(PathBuf::from(r"C:\Users\alice")),
            system: vec![
                PathBuf::from(r"C:\Windows"),
                PathBuf::from(r"C:\Program Files"),
                PathBuf::from(r"C:\Program Files (x86)"),
            ],
        }
    }

    #[cfg(windows)]
    #[test]
    fn blocks_system_descendants() {
        assert!(classify_path(Path::new(r"C:\Windows\System32"), &windows_roots()).is_err());
        assert!(classify_path(
            Path::new(r"C:\Program Files\Some App\app.exe"),
            &windows_roots()
        )
        .is_err());
    }

    #[cfg(windows)]
    #[test]
    fn blocks_prefix_lookalikes_only_when_inside() {
        assert!(classify_path(Path::new(r"C:\WindowsOld\file"), &windows_roots()).is_ok());
        assert!(classify_path(Path::new(r"C:\Program Files (x86)\x"), &windows_roots()).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn blocks_home_root_but_not_children() {
        assert!(classify_path(Path::new(r"C:\Users\alice"), &windows_roots()).is_err());
        assert!(classify_path(Path::new(r"C:\Users\alice\Downloads"), &windows_roots()).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn blocks_drive_root() {
        assert!(classify_path(Path::new(r"C:\"), &windows_roots()).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn strips_verbatim_prefix() {
        assert_eq!(
            strip_verbatim(PathBuf::from(r"\\?\C:\Windows")),
            PathBuf::from(r"C:\Windows")
        );
        assert_eq!(
            strip_verbatim(PathBuf::from(r"\\?\UNC\server\share")),
            PathBuf::from(r"\\server\share")
        );
    }

    #[cfg(target_os = "macos")]
    fn mac_roots() -> ProtectedRoots {
        ProtectedRoots {
            home: Some(PathBuf::from("/Users/alice")),
            system: vec![
                PathBuf::from("/System"),
                PathBuf::from("/private"),
                PathBuf::from("/Applications"),
            ],
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn blocks_mac_system_descendants() {
        assert!(classify_path(Path::new("/System/Library/CoreServices"), &mac_roots()).is_err());
        assert!(classify_path(Path::new("/private/etc/hosts"), &mac_roots()).is_err());
        assert!(classify_path(Path::new("/Applications/Some.app"), &mac_roots()).is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn blocks_home_root_but_not_children() {
        assert!(classify_path(Path::new("/Users/alice"), &mac_roots()).is_err());
        assert!(classify_path(Path::new("/Users/alice/Downloads"), &mac_roots()).is_ok());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn blocks_root() {
        assert!(classify_path(Path::new("/"), &mac_roots()).is_err());
    }

    #[test]
    fn within_respects_component_boundary() {
        #[cfg(windows)]
        {
            assert!(is_within(
                Path::new(r"C:\Windows\System32"),
                Path::new(r"C:\Windows")
            ));
            assert!(!is_within(
                Path::new(r"C:\WindowsOld"),
                Path::new(r"C:\Windows")
            ));
        }
        #[cfg(target_os = "macos")]
        {
            assert!(is_within(
                Path::new("/System/Library"),
                Path::new("/System")
            ));
            assert!(!is_within(Path::new("/Systematic"), Path::new("/System")));
        }
    }
}
