//! Process Manager (Glary: "Process Manager").
//! Lists processes with PID/PPID/name/memory; can terminate by PID
//! (with guards against PID 0/1 and our own process).

#[cfg(not(target_os = "linux"))]
use crate::system_info::run_capture;
use anyhow::{anyhow, Result};
use serde::Serialize;
#[cfg(target_os = "linux")]
use std::fs;

#[derive(Debug, Clone, Serialize)]
pub struct ProcessInfo {
    pub pid: u32,
    pub ppid: Option<u32>,
    pub name: String,
    pub memory_bytes: Option<u64>,
    pub cpu_percent: Option<f32>,
    pub command: Option<String>,
}

pub fn list_processes() -> Vec<ProcessInfo> {
    #[cfg(target_os = "linux")]
    {
        return linux_processes();
    }
    #[cfg(windows)]
    {
        return windows_processes();
    }
    #[cfg(target_os = "macos")]
    {
        return macos_processes();
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        Vec::new()
    }
}

#[cfg(target_os = "linux")]
fn linux_processes() -> Vec<ProcessInfo> {
    let mut out = Vec::new();
    let uptime: f64 = fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next().map(|x| x.to_string()))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.0);
    let clk_tck = 100.0f64; // USER_HZ on virtually all Linux targets
    let Ok(entries) = fs::read_dir("/proc") else { return out };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_string_lossy().parse::<u32>().ok() else { continue };
        let base = entry.path();
        let status = fs::read_to_string(base.join("status")).unwrap_or_default();
        let mut pname = String::new();
        let mut ppid = None;
        let mut rss_bytes: Option<u64> = None;
        for line in status.lines() {
            if let Some(v) = line.strip_prefix("Name:") {
                pname = v.trim().to_string();
            } else if let Some(v) = line.strip_prefix("PPid:") {
                ppid = v.trim().parse().ok();
            } else if let Some(v) = line.strip_prefix("VmRSS:") {
                let kb: u64 = v.chars().filter(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0);
                if kb > 0 {
                    rss_bytes = Some(kb * 1024);
                }
            }
        }
        let cmdline = fs::read(base.join("cmdline"))
            .ok()
            .map(|b| String::from_utf8_lossy(&b).replace('\0', " ").trim().to_string())
            .filter(|s| !s.is_empty());

        // Lifetime-average CPU% from /proc/<pid>/stat utime+stime.
        let mut cpu_percent: Option<f32> = None;
        if uptime > 0.0 {
            if let Ok(stat) = fs::read_to_string(base.join("stat")) {
                // fields after the (comm) in parens
                if let Some(close) = stat.rfind(')') {
                    let rest: Vec<&str> = stat[close + 2..].split_whitespace().collect();
                    // rest[0]=state, rest[11]=utime, rest[12]=stime (20/21 overall)
                    if rest.len() > 12 {
                        if let (Ok(ut), Ok(st), Ok(start)) = (
                            rest[11].parse::<f64>(),
                            rest[12].parse::<f64>(),
                            rest[19].parse::<f64>(),
                        ) {
                            let elapsed = uptime - start / clk_tck;
                            if elapsed > 0.5 {
                                let cpu_secs = (ut + st) / clk_tck;
                                cpu_percent = Some((cpu_secs / elapsed * 100.0) as f32);
                            }
                        }
                    }
                }
            }
        }
        out.push(ProcessInfo {
            pid,
            ppid,
            name: pname,
            memory_bytes: rss_bytes,
            cpu_percent,
            command: cmdline,
        });
    }
    out.sort_by_key(|p| p.pid);
    out
}

#[cfg(windows)]
fn windows_processes() -> Vec<ProcessInfo> {
    // tasklist /FO CSV /NH -> "Image Name","PID","Session Name","Session#","Mem Usage"
    let Some(out) = run_capture("tasklist", &["/FO", "CSV", "/NH"]) else { return Vec::new() };
    let mut procs = Vec::new();
    for line in out.lines() {
        let cols: Vec<&str> = line.split("\",\"").collect();
        if cols.len() < 5 {
            continue;
        }
        let clean = |s: &str| s.trim_matches('"').trim().to_string();
        let name = clean(cols[0]);
        let Ok(pid) = clean(cols[1]).parse::<u32>() else { continue };
        let mem_str = clean(cols[4]).replace(',', "").replace('K', "").trim().to_string();
        let mem_kb: u64 = mem_str.parse().unwrap_or(0);
        procs.push(ProcessInfo {
            pid,
            ppid: None,
            name,
            memory_bytes: if mem_kb > 0 { Some(mem_kb * 1024) } else { None },
            cpu_percent: None,
            command: None,
        });
    }
    procs
}

#[cfg(target_os = "macos")]
fn macos_processes() -> Vec<ProcessInfo> {
    // ps -axo pid,ppid,%cpu,rss,comm
    let Some(out) = run_capture("ps", &["-axo", "pid,ppid,%cpu,rss,comm"]) else { return Vec::new() };
    let mut procs = Vec::new();
    for line in out.lines().skip(1) {
        let mut parts = line.split_whitespace();
        let (Some(pid_s), Some(ppid_s), Some(cpu_s), Some(rss_s)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let name = parts.collect::<Vec<_>>().join(" ");
        let Ok(pid) = pid_s.parse::<u32>() else { continue };
        let rss_kb: u64 = rss_s.parse().unwrap_or(0);
        procs.push(ProcessInfo {
            pid,
            ppid: ppid_s.parse().ok(),
            name,
            memory_bytes: if rss_kb > 0 { Some(rss_kb * 1024) } else { None },
            cpu_percent: cpu_s.parse().ok(),
            command: None,
        });
    }
    procs
}

/// Terminate a process. Refuses PID 0/1 and our own PID.
pub fn kill_process(pid: u32, force: bool) -> Result<String> {
    if pid <= 1 {
        return Err(anyhow!("refusing to kill PID {}", pid));
    }
    if pid == std::process::id() {
        return Err(anyhow!("refusing to kill our own process"));
    }
    #[cfg(windows)]
    {
        let mut cmd = std::process::Command::new("taskkill");
        crate::system_info::hide_console_window(&mut cmd);
        cmd.args(["/PID", &pid.to_string()]);
        if force {
            cmd.arg("/F");
        }
        let status = cmd.status()?;
        if status.success() {
            Ok(format!("Terminated PID {}", pid))
        } else {
            Err(anyhow!("taskkill failed for PID {} (exit {:?})", pid, status.code()))
        }
    }
    #[cfg(unix)]
    {
        let signal = if force { "9" } else { "15" };
        let status = std::process::Command::new("kill")
            .args([format!("-{}", signal), pid.to_string()])
            .status()?;
        if status.success() {
            Ok(format!("Sent signal {} to PID {}", signal, pid))
        } else {
            Err(anyhow!("kill failed for PID {} (exit {:?})", pid, status.code()))
        }
    }
}
