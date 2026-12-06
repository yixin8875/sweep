//! Small OS integrations that would otherwise need a Tauri plugin.
//!
//! Everything here is best-effort: a missing picker or a denied notification
//! must never break the action that triggered it.

#[cfg(windows)]
use base64::{engine::general_purpose::STANDARD, Engine};

#[cfg(windows)]
fn ps_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

#[cfg(windows)]
fn encoded_powershell(script: &str) -> String {
    let mut bytes = Vec::with_capacity(script.len() * 2);
    for unit in script.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    STANDARD.encode(bytes)
}

#[cfg(target_os = "macos")]
fn applescript_quote(value: &str) -> String {
    // AppleScript string literals cannot carry raw line breaks safely; a
    // notification is single-line anyway, so fold them into spaces.
    let single_line = value.replace(['\r', '\n'], " ");
    format!(
        "\"{}\"",
        single_line.replace('\\', "\\\\").replace('"', "\\\"")
    )
}

/// Show the platform folder picker. `Ok(None)` means the user cancelled.
pub async fn pick_folder() -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        let script = "\
Add-Type -AssemblyName System.Windows.Forms
$dialog = New-Object System.Windows.Forms.FolderBrowserDialog
$dialog.Description = '选择文件夹'
$dialog.ShowNewFolderButton = $true
if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
    Write-Output $dialog.SelectedPath
}
";
        let encoded = encoded_powershell(script);
        let output = tokio::process::Command::new("powershell.exe")
            .args([
                "-STA",
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-EncodedCommand",
                &encoded,
            ])
            .creation_flags(0x08000000)
            .output()
            .await
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok(if path.is_empty() { None } else { Some(path) })
    }

    #[cfg(target_os = "macos")]
    {
        let output = tokio::process::Command::new("/usr/bin/osascript")
            .args([
                "-e",
                "POSIX path of (choose folder with prompt \"选择文件夹\")",
            ])
            .output()
            .await
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            // The user pressing Cancel is the normal non-zero path.
            return Ok(None);
        }
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let path = path.trim_end_matches('/').to_string();
        return Ok(if path.is_empty() { None } else { Some(path) });
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Err("当前平台不支持文件夹选择".into())
    }
}

/// Post a system notification. Callers decide when it is appropriate.
pub fn notify(title: &str, body: &str) {
    #[cfg(windows)]
    {
        let script = format!(
            "\
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
$template = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02)
$texts = $template.GetElementsByTagName('text')
$texts.Item(0).AppendChild($template.CreateTextNode({title})) | Out-Null
$texts.Item(1).AppendChild($template.CreateTextNode({body})) | Out-Null
$toast = [Windows.UI.Notifications.ToastNotification]::new($template)
$appId = '{{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}}\\WindowsPowerShell\\v1.0\\powershell.exe'
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($appId).Show($toast)
",
            title = ps_quote(title),
            body = ps_quote(body),
        );
        let encoded = encoded_powershell(&script);
        let mut command = std::process::Command::new("powershell.exe");
        command
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-EncodedCommand",
                &encoded,
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let _ = command.spawn();
    }

    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "display notification {} with title {}",
            applescript_quote(body),
            applescript_quote(title)
        );
        let _ = std::process::Command::new("/usr/bin/osascript")
            .args(["-e", &script])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (title, body);
    }
}
