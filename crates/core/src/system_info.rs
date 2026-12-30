//! System Information module (Glary: "System Information").
//! Pure-std implementations per-OS — no heavyweight system libraries.

use serde::Serialize;
use std::process::Command;

#[derive(Debug, Clone, Serialize)]
pub struct MemorySnapshot {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub used_percent: f32,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SystemInfo {
    pub os: String,
    pub os_version: String,
    pub kernel: String,
    pub arch: String,
    pub hostname: String,
    pub cpu_model: String,
    pub cpu_count: usize,
    pub memory: MemorySnapshot,
    pub uptime_secs: u64,
}

pub fn collect() -> SystemInfo {
    SystemInfo {
        os: std::env::consts::OS.to_string(),
        os_version: os_version(),
        kernel: kernel_version(),
        arch: std::env::consts::ARCH.to_string(),
        hostname: hostname(),
        cpu_model: cpu_model(),
        cpu_count: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
        memory: memory_snapshot(),
        uptime_secs: uptime_secs(),
    }
}

fn hostname() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok().map(|s| s.trim().to_string()))
        .unwrap_or_else(|| "unknown".to_string())
}

#[cfg(target_os = "linux")]
fn os_version() -> String {
    if let Ok(text) = std::fs::read_to_string("/etc/os-release") {
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("PRETTY_NAME=") {
                return v.trim_matches('"').to_string();
            }
        }
    }
    "Linux".to_string()
}

#[cfg(target_os = "windows")]
fn os_version() -> String {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    use winreg::RegKey;
    let key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    match key {
        Ok(k) => {
            let product: String = k.get_value("ProductName").unwrap_or_default();
            let build: String = k.get_value("CurrentBuildNumber").unwrap_or_default();
            format!("{} (build {})", product, build).trim().to_string()
        }
        Err(_) => "Windows".to_string(),
    }
}

#[cfg(target_os = "macos")]
fn os_version() -> String {
    run_capture("sw_vers", &["-productVersion"])
        .map(|v| format!("macOS {}", v.trim()))
        .unwrap_or_else(|| "macOS".to_string())
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn os_version() -> String {
    std::env::consts::OS.to_string()
}

#[cfg(target_os = "linux")]
fn kernel_version() -> String {
    std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn kernel_version() -> String {
    run_capture("uname", &["-r"]).unwrap_or_default().trim().to_string()
}

#[cfg(windows)]
fn kernel_version() -> String {
    std::env::var("OS").unwrap_or_else(|_| "windows".to_string())
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn kernel_version() -> String {
    String::new()
}

#[cfg(target_os = "linux")]
fn cpu_model() -> String {
    if let Ok(text) = std::fs::read_to_string("/proc/cpuinfo") {
        for line in text.lines() {
            if let Some((_, v)) = line.split_once(':') {
                if line.starts_with("model name") || line.starts_with("Model") || line.starts_with("Hardware") {
                    return v.trim().to_string();
                }
            }
        }
    }
    std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_else(|_| "unknown CPU".to_string())
}

#[cfg(target_os = "windows")]
fn cpu_model() -> String {
    std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_else(|_| "unknown CPU".to_string())
}

#[cfg(target_os = "macos")]
fn cpu_model() -> String {
    run_capture("sysctl", &["-n", "machdep.cpu.brand_string"])
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "unknown CPU".to_string())
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn cpu_model() -> String {
    "unknown CPU".to_string()
}

/// On Windows, spawned console tools (winget, driverquery, schtasks...)
/// would otherwise flash a console window behind the GUI (or, from a
/// GUI-subsystem app, allocate one). CREATE_NO_WINDOW suppresses that.
pub(crate) fn hide_console_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

pub fn run_capture(program: &str, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    hide_console_window(&mut cmd);
    let output = cmd.output().ok()?;
    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        None
    }
}

/// Memory snapshot.
pub fn memory_snapshot() -> MemorySnapshot {
    #[cfg(target_os = "linux")]
    {
        if let Some(s) = linux_memory() {
            return s;
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(s) = windows_memory() {
            return s;
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(s) = macos_memory() {
            return s;
        }
    }
    MemorySnapshot {
        total_bytes: 0,
        available_bytes: 0,
        used_bytes: 0,
        used_percent: 0.0,
        swap_total_bytes: 0,
        swap_used_bytes: 0,
    }
}

#[cfg(target_os = "linux")]
fn linux_memory() -> Option<MemorySnapshot> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let get = |key: &str| -> u64 {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix(key) {
                // "MemTotal:    12345 kB"
                let num: String = rest.chars().filter(|c| c.is_ascii_digit()).collect();
                return num.parse::<u64>().map(|kb| kb * 1024).unwrap_or(0);
            }
        }
        0
    };
    let total = get("MemTotal:");
    let available = get("MemAvailable:");
    let swap_total = get("SwapTotal:");
    let swap_free = get("SwapFree:");
    let used = total.saturating_sub(available);
    Some(MemorySnapshot {
        total_bytes: total,
        available_bytes: available,
        used_bytes: used,
        used_percent: if total > 0 { used as f32 * 100.0 / total as f32 } else { 0.0 },
        swap_total_bytes: swap_total,
        swap_used_bytes: swap_total.saturating_sub(swap_free),
    })
}

#[cfg(windows)]
fn windows_memory() -> Option<MemorySnapshot> {
    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }
    extern "system" {
        fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
    }
    let mut status = MemoryStatusEx {
        dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok == 0 {
        return None;
    }
    let total = status.ull_total_phys;
    let avail = status.ull_avail_phys;
    Some(MemorySnapshot {
        total_bytes: total,
        available_bytes: avail,
        used_bytes: total.saturating_sub(avail),
        used_percent: status.dw_memory_load as f32,
        swap_total_bytes: status.ull_total_page_file.saturating_sub(total),
        swap_used_bytes: status
            .ull_total_page_file
            .saturating_sub(status.ull_avail_page_file)
            .saturating_sub(total.saturating_sub(avail)),
    })
}

#[cfg(target_os = "macos")]
fn macos_memory() -> Option<MemorySnapshot> {
    let total: u64 = run_capture("sysctl", &["-n", "hw.memsize"])?
        .trim()
        .parse()
        .ok()?;
    // vm_stat pages are 4096 bytes on Apple Silicon/Intel x86_64
    let vm = run_capture("vm_stat", &[])?;
    let mut free_pages: u64 = 0;
    let mut inactive_pages: u64 = 0;
    for line in vm.lines() {
        let num: String = line.chars().filter(|c| c.is_ascii_digit()).collect();
        let n: u64 = num.parse().unwrap_or(0);
        if line.starts_with("Pages free") {
            free_pages = n;
        } else if line.starts_with("Pages inactive") {
            inactive_pages = n;
        }
    }
    let avail = (free_pages + inactive_pages) * 4096;
    let used = total.saturating_sub(avail);
    Some(MemorySnapshot {
        total_bytes: total,
        available_bytes: avail,
        used_bytes: used,
        used_percent: if total > 0 { used as f32 * 100.0 / total as f32 } else { 0.0 },
        swap_total_bytes: 0,
        swap_used_bytes: 0,
    })
}

#[cfg(target_os = "linux")]
fn uptime_secs() -> u64 {
    std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next().map(|x| x.to_string()))
        .and_then(|s| s.parse::<f64>().ok())
        .map(|f| f as u64)
        .unwrap_or(0)
}

#[cfg(not(target_os = "linux"))]
fn uptime_secs() -> u64 {
    #[cfg(target_os = "windows")]
    {
        // Ticks since boot via GetTickCount64
        extern "system" {
            fn GetTickCount64() -> u64;
        }
        unsafe { GetTickCount64() / 1000 }
    }
    #[cfg(not(target_os = "windows"))]
    {
        run_capture("sysctl", &["-n", "kern.boottime"])
            .and_then(|s| {
                // "sec = 1234567890"
                let num: String = s
                    .split("sec =")
                    .nth(1)?
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == ' ')
                    .filter(|c| c.is_ascii_digit())
                    .collect();
                num.parse::<u64>().ok()
            })
            .map(|boot| {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                now.saturating_sub(boot)
            })
            .unwrap_or(0)
    }
}
