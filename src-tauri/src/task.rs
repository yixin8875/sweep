use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use tokio::process::Child;

/// Central timeout configuration. A stuck fake CLI must never hang the UI.
pub const PREVIEW_TIMEOUT: Duration = Duration::from_secs(10 * 60);
pub const CLEAN_TIMEOUT: Duration = Duration::from_secs(30 * 60);
pub const OPTIMIZE_TIMEOUT: Duration = Duration::from_secs(60 * 60);
pub const UPGRADE_TIMEOUT: Duration = Duration::from_secs(20 * 60);

pub const OUTPUT_TAIL_LIMIT: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskKind {
    Preview,
    Clean,
    Optimize,
    Upgrade,
}

impl TaskKind {
    pub fn label(self) -> &'static str {
        match self {
            TaskKind::Preview => "扫描",
            TaskKind::Clean => "清理",
            TaskKind::Optimize => "优化",
            TaskKind::Upgrade => "升级",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    Running,
    Completed,
    Cancelled,
    Timeout,
    Failed,
}

impl TaskStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Running => "running",
            TaskStatus::Completed => "completed",
            TaskStatus::Cancelled => "cancelled",
            TaskStatus::Timeout => "timeout",
            TaskStatus::Failed => "failed",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TaskOutcome {
    pub status: TaskStatus,
    pub exit_code: Option<i32>,
    pub freed_bytes: u64,
    pub summary: Option<String>,
    pub output_tail: Vec<String>,
    pub error: Option<String>,
}

impl TaskOutcome {
    pub fn completed(freed_bytes: u64, summary: Option<String>, output_tail: Vec<String>) -> Self {
        Self {
            status: TaskStatus::Completed,
            exit_code: Some(0),
            freed_bytes,
            summary,
            output_tail,
            error: None,
        }
    }

    pub fn failed(
        error: impl Into<String>,
        exit_code: Option<i32>,
        output_tail: Vec<String>,
    ) -> Self {
        Self {
            status: TaskStatus::Failed,
            exit_code,
            freed_bytes: 0,
            summary: None,
            output_tail,
            error: Some(error.into()),
        }
    }

    pub fn cancelled(output_tail: Vec<String>) -> Self {
        Self {
            status: TaskStatus::Cancelled,
            exit_code: None,
            freed_bytes: 0,
            summary: None,
            output_tail,
            error: Some("任务已取消".into()),
        }
    }

    pub fn timed_out(limit: Duration, output_tail: Vec<String>) -> Self {
        Self {
            status: TaskStatus::Timeout,
            exit_code: None,
            freed_bytes: 0,
            summary: None,
            output_tail,
            error: Some(format!(
                "任务超过 {} 分钟仍未结束，已强制终止",
                limit.as_secs() / 60
            )),
        }
    }

    pub fn is_ok(&self) -> bool {
        self.status == TaskStatus::Completed
    }
}

/// Only one heavy task (preview, clean, optimize) may run at a time. The guard
/// releases the slot on every exit path, including early returns.
pub struct TaskManager {
    active: Mutex<Option<TaskKind>>,
}

pub struct TaskGuard {
    manager: Arc<TaskManager>,
}

impl Drop for TaskGuard {
    fn drop(&mut self) {
        self.manager.release();
    }
}

impl TaskManager {
    pub const fn new() -> Self {
        Self {
            active: Mutex::new(None),
        }
    }

    pub fn begin(self: &Arc<Self>, kind: TaskKind) -> Result<TaskGuard, String> {
        let mut slot = self
            .active
            .lock()
            .map_err(|_| "任务管理器不可用".to_string())?;
        if let Some(active) = *slot {
            if active == kind {
                return Err(format!("{}任务正在进行，请等待完成或先停止", kind.label()));
            }
            return Err(format!(
                "已有{}任务正在进行，请等待完成或先停止",
                active.label()
            ));
        }
        *slot = Some(kind);
        Ok(TaskGuard {
            manager: Arc::clone(self),
        })
    }

    pub fn active(&self) -> Option<TaskKind> {
        self.active.lock().ok().and_then(|slot| *slot)
    }

    fn release(&self) {
        if let Ok(mut slot) = self.active.lock() {
            *slot = None;
        }
    }
}

impl Default for TaskManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Kill the CLI and every process it spawned. PowerShell hands work to child
/// processes, so killing only the direct child leaves cleaners running.
pub async fn kill_child_tree(child: &mut Child) {
    let pid = child.id();

    #[cfg(windows)]
    if let Some(pid) = pid {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(0x08000000)
            .status();
    }

    #[cfg(target_os = "macos")]
    if let Some(pid) = pid {
        unsafe {
            libc::kill(-(pid as i32), libc::SIGTERM);
        }
    }

    let _ = child.kill().await;
    let _ = child.wait().await;

    #[cfg(target_os = "macos")]
    if let Some(pid) = pid {
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
}

static SUMMARY_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)(?:Removed|Potential space|Tracked cleanup|已清理|可释放|释放)[:：]\s*([0-9]+(?:\.[0-9]+)?)\s*([KMGT]?B)",
    )
    .expect("clean summary regex")
});

fn unit_factor(unit: &str) -> f64 {
    match unit.to_uppercase().as_str() {
        "TB" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        "GB" => 1024.0 * 1024.0 * 1024.0,
        "MB" => 1024.0 * 1024.0,
        "KB" => 1024.0,
        _ => 1.0,
    }
}

/// Extract the CLI's own summary line ("Removed: 1.2GB | Items: 42") and the
/// byte count it reports. The caller prefers this over a disk-usage delta,
/// which is noisy while unrelated processes keep writing to disk.
pub fn parse_clean_summary(text: &str) -> (Option<String>, Option<u64>) {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(capture) = SUMMARY_RE.captures(line) {
            let value = capture
                .get(1)
                .and_then(|m| m.as_str().parse::<f64>().ok())
                .unwrap_or(0.0);
            let unit = capture.get(2).map(|m| m.as_str()).unwrap_or("B");
            let bytes = (value * unit_factor(unit)).round() as u64;
            return (Some(line.to_string()), Some(bytes));
        }
    }
    (None, None)
}

pub fn push_tail(tail: &mut Vec<String>, line: &str) {
    let line = line.trim();
    if line.is_empty() {
        return;
    }
    tail.push(line.to_string());
    if tail.len() > OUTPUT_TAIL_LIMIT {
        let overflow = tail.len() - OUTPUT_TAIL_LIMIT;
        tail.drain(0..overflow);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_removed_summary() {
        let (line, bytes) = parse_clean_summary("noise\nRemoved: 1.5GB | Items: 42\ndone");
        assert_eq!(line.as_deref(), Some("Removed: 1.5GB | Items: 42"));
        assert_eq!(
            bytes,
            Some((1.5_f64 * 1024.0 * 1024.0 * 1024.0).round() as u64)
        );
    }

    #[test]
    fn parses_potential_space() {
        let (_, bytes) = parse_clean_summary("Potential space: 512.0MB | Items: 3");
        assert_eq!(bytes, Some(512 * 1024 * 1024));
    }

    #[test]
    fn reports_missing_summary() {
        let (line, bytes) = parse_clean_summary("nothing to see");
        assert!(line.is_none());
        assert!(bytes.is_none());
    }

    #[test]
    fn tail_is_bounded() {
        let mut tail = Vec::new();
        for index in 0..(OUTPUT_TAIL_LIMIT + 10) {
            push_tail(&mut tail, &format!("line {index}"));
        }
        assert_eq!(tail.len(), OUTPUT_TAIL_LIMIT);
        assert!(tail.first().unwrap().contains("line 10"));
    }
}
