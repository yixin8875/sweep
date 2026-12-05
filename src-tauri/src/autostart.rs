//! Start-at-login without an extra plugin: the OS store is the source of
//! truth, and the app is launched with `--hidden` so it lands in the tray.

#[cfg(windows)]
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const VALUE_NAME: &str = "Sweep";

#[cfg(windows)]
fn run_reg(args: &[&str]) -> std::io::Result<bool> {
    let mut command = std::process::Command::new("reg");
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    Ok(command.status()?.success())
}

#[cfg(windows)]
pub fn is_enabled() -> bool {
    run_reg(&["query", RUN_KEY, "/v", VALUE_NAME]).unwrap_or(false)
}

#[cfg(windows)]
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    if enabled {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let value = format!("\"{}\" --hidden", exe.display());
        if !run_reg(&[
            "add", RUN_KEY, "/v", VALUE_NAME, "/t", "REG_SZ", "/d", &value, "/f",
        ])
        .unwrap_or(false)
        {
            return Err("无法写入开机启动项".into());
        }
    } else if is_enabled()
        && !run_reg(&["delete", RUN_KEY, "/v", VALUE_NAME, "/f"]).unwrap_or(false)
    {
        return Err("无法删除开机启动项".into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub const LABEL: &str = "com.sweep.desktop";

#[cfg(target_os = "macos")]
fn plist_path() -> Result<std::path::PathBuf, String> {
    let home = dirs::home_dir().ok_or_else(|| "找不到用户目录".to_string())?;
    Ok(home
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{LABEL}.plist")))
}

#[cfg(target_os = "macos")]
pub fn is_enabled() -> bool {
    plist_path().map(|path| path.exists()).unwrap_or(false)
}

#[cfg(target_os = "macos")]
fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(target_os = "macos")]
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let path = plist_path()?;
    if enabled {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
             \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\">\n\
             <dict>\n\
               <key>Label</key><string>{label}</string>\n\
               <key>ProgramArguments</key>\n\
               <array><string>{exe}</string><string>--hidden</string></array>\n\
               <key>RunAtLoad</key><true/>\n\
             </dict>\n\
             </plist>\n",
            label = LABEL,
            exe = xml_escape(&exe.to_string_lossy()),
        );
        std::fs::write(&path, plist).map_err(|error| format!("无法写入登录项: {error}"))?;
        let _ = std::process::Command::new("launchctl")
            .args(["load", "-w"])
            .arg(&path)
            .output();
    } else {
        let _ = std::process::Command::new("launchctl")
            .args(["unload", "-w"])
            .arg(&path)
            .output();
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("无法删除登录项: {error}")),
        }
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn is_enabled() -> bool {
    false
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn set_enabled(_enabled: bool) -> Result<(), String> {
    Err("当前平台不支持开机自启".into())
}
