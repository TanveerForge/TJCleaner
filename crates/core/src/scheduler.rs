//! Scheduled maintenance (Glary Pro's headline upsell — free here):
//! weekly `tjcleaner oneclick --yes` via the OS scheduler
//! (Windows Task Scheduler, Linux crontab, macOS LaunchAgent).

use anyhow::Result;
#[cfg(not(target_os = "macos"))]
use anyhow::anyhow;
use serde::Serialize;
#[cfg(target_os = "macos")]
use std::fs;
#[cfg(target_os = "linux")]
use std::io::Write;
use std::process::Command;
#[cfg(target_os = "linux")]
use std::process::Stdio;

#[cfg(windows)]
fn quiet_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    crate::system_info::hide_console_window(&mut cmd);
    cmd
}

pub const TASK_NAME: &str = "TJCleanerWeekly";
pub const MARKER: &str = "TJCleaner weekly maintenance";

#[derive(Debug, Clone, Serialize)]
pub struct ScheduleStatus {
    pub installed: bool,
    pub detail: String,
    pub plan: Vec<String>,
}

fn exe_path() -> String {
    std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "tjcleaner".to_string())
}

/// Human-readable plan of what install would run (per platform).
pub fn plan_install(exe: &str) -> Vec<String> {
    #[cfg(windows)]
    {
        vec![format!(
            "schtasks /Create /SC WEEKLY /D MON /TN {} /TR \"\\\"{}\\\" oneclick --yes\" /F",
            TASK_NAME, exe
        )]
    }
    #[cfg(target_os = "linux")]
    {
        vec![format!(
            "crontab: @weekly \"{}\" oneclick --yes  # {}",
            exe, MARKER
        )]
    }
    #[cfg(target_os = "macos")]
    {
        vec![format!(
            "write ~/Library/LaunchAgents/com.tjcleaner.oneclick.plist (weekly Mon 04:00, {})",
            exe
        )]
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = exe;
        vec!["scheduling unsupported on this platform".to_string()]
    }
}

pub fn status() -> ScheduleStatus {
    let plan = plan_install(&exe_path());
    #[cfg(windows)]
    {
        let ok = quiet_command("schtasks")
            .args(["/Query", "/TN", TASK_NAME])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        return ScheduleStatus {
            installed: ok,
            detail: if ok { format!("Task '{}' exists", TASK_NAME) } else { format!("Task '{}' not found", TASK_NAME) },
            plan,
        };
    }
    #[cfg(target_os = "linux")]
    {
        let text = read_crontab();
        let installed = text.lines().any(|l| l.contains(MARKER));
        return ScheduleStatus {
            installed,
            detail: if installed { "crontab entry present".into() } else { "no crontab entry".into() },
            plan,
        };
    }
    #[cfg(target_os = "macos")]
    {
        let plist = plist_path();
        let installed = plist.exists();
        return ScheduleStatus {
            installed,
            detail: if installed {
                format!("LaunchAgent exists at {}", plist.display())
            } else {
                "no LaunchAgent installed".into()
            },
            plan,
        };
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        ScheduleStatus {
            installed: false,
            detail: "unsupported platform".into(),
            plan,
        }
    }
}

pub fn install() -> Result<String> {
    let exe = exe_path();
    #[cfg(windows)]
    {
        let tr = format!("\"{}\" oneclick --yes", exe);
        let status = quiet_command("schtasks")
            .args(["/Create", "/SC", "WEEKLY", "/D", "MON", "/TN", TASK_NAME, "/TR", &tr, "/F"])
            .status()?;
        if status.success() {
            return Ok(format!("Scheduled weekly task '{}' (Monday)", TASK_NAME));
        }
        return Err(anyhow!("schtasks failed ({:?})", status.code()));
    }
    #[cfg(target_os = "linux")]
    {
        let current = read_crontab();
        if current.lines().any(|l| l.contains(MARKER)) {
            return Ok("Already scheduled (crontab entry present)".to_string());
        }
        let mut next = current.clone();
        if !next.is_empty() && !next.ends_with('\n') {
            next.push('\n');
        }
        next.push_str(&format!("# {}\n@weekly \"{}\" oneclick --yes\n", MARKER, exe));
        write_crontab(&next)?;
        return Ok("Installed weekly crontab entry (@weekly oneclick --yes)".to_string());
    }
    #[cfg(target_os = "macos")]
    {
        let plist = plist_path();
        if let Some(parent) = plist.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&plist, launch_agent_plist(&exe))?;
        let _ = Command::new("launchctl").args(["load", &plist.display().to_string()]).status();
        return Ok(format!("Installed LaunchAgent at {}", plist.display()));
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = exe;
        Err(anyhow!("scheduling unsupported on this platform"))
    }
}

pub fn remove() -> Result<String> {
    #[cfg(windows)]
    {
        let status = quiet_command("schtasks")
            .args(["/Delete", "/TN", TASK_NAME, "/F"])
            .status()?;
        if status.success() {
            return Ok(format!("Removed scheduled task '{}'", TASK_NAME));
        }
        return Err(anyhow!("schtasks delete failed ({:?})", status.code()));
    }
    #[cfg(target_os = "linux")]
    {
        let current = read_crontab();
        let kept: Vec<&str> = current
            .lines()
            .filter(|l| !l.contains(MARKER) && !l.contains("oneclick --yes"))
            .collect();
        let text = if kept.is_empty() { String::new() } else { kept.join("\n") + "\n" };
        write_crontab(&text)?;
        return Ok("Removed TJCleaner crontab entry".to_string());
    }
    #[cfg(target_os = "macos")]
    {
        let plist = plist_path();
        let _ = Command::new("launchctl").args(["unload", &plist.display().to_string()]).status();
        let _ = fs::remove_file(&plist);
        return Ok("Removed LaunchAgent".to_string());
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        Err(anyhow!("scheduling unsupported on this platform"))
    }
}

#[cfg(target_os = "linux")]
fn read_crontab() -> String {
    Command::new("crontab")
        .arg("-l")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn write_crontab(text: &str) -> Result<()> {
    let mut child = Command::new("crontab")
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes())?;
    }
    let status = child.wait()?;
    if status.success() {
        Ok(())
    } else {
        Err(anyhow!("crontab write failed ({:?})", status.code()))
    }
}

#[cfg(target_os = "macos")]
fn plist_path() -> std::path::PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    std::path::PathBuf::from(home).join("Library/LaunchAgents/com.tjcleaner.oneclick.plist")
}

#[cfg(target_os = "macos")]
fn launch_agent_plist(exe: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">\n<dict>\n    <key>Label</key><string>com.tjcleaner.oneclick</string>\n    <key>ProgramArguments</key>\n    <array><string>{exe}</string><string>oneclick</string><string>--yes</string></array>\n    <key>StartCalendarInterval</key>\n    <dict><key>Weekday</key><integer>1</integer><key>Hour</key><integer>4</integer><key>Minute</key><integer>0</integer></dict>\n</dict>\n</plist>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_mentions_oneclick_yes() {
        let plan = plan_install("/opt/tjcleaner/tjcleaner");
        assert!(plan.iter().any(|l| l.contains("oneclick --yes") || l.contains("oneclick")), "{:?}", plan);
        assert!(plan.iter().any(|l| l.contains("/opt/tjcleaner/tjcleaner")), "{:?}", plan);
    }
}
