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
    /// Directories that must never be moved themselves, while their children
    /// remain valid cleanup targets (for example `AppData` or `~/Library`).
    pub exact: Vec<PathBuf>,
    /// Containers whose direct children are whole user profiles or mounted
    /// volumes, so they must never be moved either.
    pub child_roots: Vec<PathBuf>,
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
    let mut exact = Vec::new();
    let mut child_roots = Vec::new();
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
        if let Some(home) = home.as_ref() {
            // These are containers or well-known folders: their contents are
            // valid cleanup candidates, but moving the directory itself breaks
            // the profile. Subfolders such as `AppData\Local\<app>` stay
            // allowed for leftover cleanup.
            for relative in [
                "AppData",
                "AppData\\Local",
                "AppData\\Roaming",
                "AppData\\LocalLow",
                "AppData\\Local\\Temp",
                "AppData\\Local\\Packages",
                "AppData\\Local\\Programs",
                "AppData\\Local\\Microsoft",
                "AppData\\Roaming\\Microsoft",
                "Desktop",
                "Documents",
                "Downloads",
                "Pictures",
                "Videos",
                "Music",
                ".ssh",
                ".gnupg",
                ".aws",
            ] {
                exact.push(resolve(&home.join(relative)));
            }
        }
        if let Ok(drive) = std::env::var("SystemDrive") {
            if !drive.trim().is_empty() {
                let users = resolve(Path::new(&format!(r"{drive}\Users")));
                exact.push(users.clone());
                // Every direct child is a user profile.
                child_roots.push(users);
            }
        }
        if let Ok(public) = std::env::var("PUBLIC") {
            if !public.trim().is_empty() {
                exact.push(resolve(Path::new(&public)));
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
        if let Some(home) = home.as_ref() {
            for relative in [
                "Library",
                "Library/Caches",
                "Library/Preferences",
                "Library/Application Support",
                "Library/Logs",
                "Library/Saved Application State",
                "Library/WebKit",
                "Library/HTTPStorages",
                "Library/Containers",
                "Library/Group Containers",
                "Library/Keychains",
                "Library/Mail",
                "Library/Messages",
                "Library/Safari",
                "Desktop",
                "Documents",
                "Downloads",
                "Pictures",
                "Movies",
                "Music",
                ".ssh",
                ".gnupg",
                ".aws",
            ] {
                exact.push(resolve(&home.join(relative)));
            }
        }
        for path in ["/Users", "/Volumes"] {
            let resolved = resolve(Path::new(path));
            exact.push(resolved.clone());
            // Direct children are other profiles or mounted volume roots.
            child_roots.push(resolved);
        }
    }

    ProtectedRoots {
        home,
        exact,
        child_roots,
        system,
    }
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
    for root in &roots.exact {
        if same_path(canonical, root) {
            return Err("用户数据目录受保护".to_string());
        }
    }
    for root in &roots.child_roots {
        if canonical
            .parent()
            .map(|parent| same_path(parent, root))
            .unwrap_or(false)
        {
            return Err("用户目录或卷根受保护".to_string());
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

/// `analyze_open` hands the path to the desktop's default handler. A file the
/// renderer names directly must not be a program, script, shortcut or bundle,
/// or opening a "result" would execute it.
pub fn is_openable_path(target: &str) -> bool {
    is_viewable_path(target) && !is_executable_path(target)
}

fn is_executable_path(target: &str) -> bool {
    let Some(extension) = Path::new(target).extension().and_then(|ext| ext.to_str()) else {
        return false;
    };
    matches!(
        extension.to_ascii_lowercase().as_str(),
        "exe"
            | "com"
            | "bat"
            | "cmd"
            | "ps1"
            | "psm1"
            | "vbs"
            | "vbe"
            | "js"
            | "jse"
            | "wsf"
            | "wsh"
            | "hta"
            | "msi"
            | "msp"
            | "msc"
            | "cpl"
            | "scr"
            | "pif"
            | "reg"
            | "lnk"
            | "url"
            | "app"
            | "command"
            | "sh"
            | "bash"
            | "zsh"
            | "pkg"
            | "dmg"
            | "jar"
    )
}

pub fn is_trashable_path(target: &str) -> Result<(), String> {
    trashable_against(target, &protected_roots())
}

/// Leftover cleanup is gated by an allowlist of paths returned by the current
/// scan. Because the user explicitly reviews each one, shared per-machine
/// data folders such as `C:\ProgramData\<app>` may be cleaned; the
/// `ProgramData` root itself stays protected.
pub fn is_trashable_leftover_path(target: &str) -> Result<(), String> {
    let mut roots = protected_roots();
    #[cfg(windows)]
    if let Ok(value) = std::env::var("ProgramData") {
        if !value.trim().is_empty() {
            let programdata = resolve(Path::new(&value));
            roots.system.retain(|root| root != &programdata);
            roots.exact.push(programdata);
        }
    }
    trashable_against(target, &roots)
}

fn trashable_against(target: &str, roots: &ProtectedRoots) -> Result<(), String> {
    if target.trim().is_empty() {
        return Err("路径为空".to_string());
    }
    let path = Path::new(target);
    if !path.exists() {
        return Err("路径不存在".to_string());
    }
    let canonical = resolve(path);
    classify_path(&canonical, roots)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    fn windows_roots() -> ProtectedRoots {
        ProtectedRoots {
            home: Some(PathBuf::from(r"C:\Users\alice")),
            exact: vec![
                PathBuf::from(r"C:\Users"),
                PathBuf::from(r"C:\Users\alice\AppData"),
                PathBuf::from(r"C:\Users\alice\AppData\Local"),
                PathBuf::from(r"C:\Users\alice\Downloads"),
            ],
            child_roots: vec![PathBuf::from(r"C:\Users")],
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
    fn blocks_home_root_but_not_unrelated_children() {
        assert!(classify_path(Path::new(r"C:\Users\alice"), &windows_roots()).is_err());
        assert!(classify_path(Path::new(r"C:\Users\alice\Projects"), &windows_roots()).is_ok());
        assert!(classify_path(
            Path::new(r"C:\Users\alice\AppData\Local\SomeApp\cache"),
            &windows_roots()
        )
        .is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn blocks_profile_roots_but_not_their_contents() {
        for path in [
            r"C:\Users",
            r"C:\Users\bob",
            r"C:\Users\alice\AppData",
            r"C:\Users\alice\AppData\Local",
            r"C:\Users\alice\Downloads",
        ] {
            assert!(
                classify_path(Path::new(path), &windows_roots()).is_err(),
                "{path}"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn blocks_drive_root() {
        assert!(classify_path(Path::new(r"C:\"), &windows_roots()).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn protects_real_profile_containers_but_not_app_data_children() {
        let roots = protected_roots();
        let Some(home) = roots.home.as_ref() else {
            return;
        };
        for relative in ["AppData", "AppData\\Local", "Downloads"] {
            let path = home.join(relative);
            if !path.exists() {
                continue;
            }
            let canonical = std::fs::canonicalize(&path)
                .map(strip_verbatim)
                .unwrap_or(path);
            assert!(
                classify_path(&canonical, &roots).is_err(),
                "{} should be protected",
                canonical.display()
            );
        }
        let app_cache = home
            .join("AppData")
            .join("Local")
            .join("sweep-protection-probe");
        assert!(classify_path(&app_cache, &roots).is_ok());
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
            exact: vec![
                PathBuf::from("/Users"),
                PathBuf::from("/Users/alice/Library"),
                PathBuf::from("/Users/alice/Downloads"),
            ],
            child_roots: vec![PathBuf::from("/Users"), PathBuf::from("/Volumes")],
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
    fn blocks_home_root_but_not_unrelated_children() {
        assert!(classify_path(Path::new("/Users/alice"), &mac_roots()).is_err());
        assert!(classify_path(Path::new("/Users/alice/Projects"), &mac_roots()).is_ok());
        assert!(classify_path(
            Path::new("/Users/alice/Library/Caches/com.example.app"),
            &mac_roots()
        )
        .is_ok());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn blocks_profile_and_volume_roots() {
        for path in [
            "/Users",
            "/Users/bob",
            "/Users/alice/Library",
            "/Users/alice/Downloads",
            "/Volumes/External",
        ] {
            assert!(
                classify_path(Path::new(path), &mac_roots()).is_err(),
                "{path}"
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn blocks_root() {
        assert!(classify_path(Path::new("/"), &mac_roots()).is_err());
    }

    #[test]
    fn refuses_to_open_programs_and_shortcuts() {
        for name in [
            "app.exe",
            "setup.msi",
            "run.CMD",
            "open.command",
            "Tool.app",
            "link.lnk",
            "web.url",
            "script.ps1",
        ] {
            assert!(is_executable_path(name), "{name} should be blocked");
        }
        for name in [
            "notes.txt",
            "photo.png",
            "folder",
            "archive.zip",
            "video.mp4",
        ] {
            assert!(!is_executable_path(name), "{name} should be openable");
        }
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
