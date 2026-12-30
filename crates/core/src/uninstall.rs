//! Uninstall Manager (Glary: "Uninstall Manager").
//! Enumerates installed programs. Windows: Uninstall registry keys
//! (including entries hidden from Settings). Linux: desktop entries.
//! Actual uninstall on Windows runs the program's own uninstall string;
//! on Linux we deliberately refuse to guess a package manager command
//! and print the correct one instead.

#[cfg(not(windows))]
use crate::util::*;
use anyhow::{anyhow, Result};
#[cfg(windows)]
use anyhow::Context;
use serde::Serialize;
#[cfg(not(windows))]
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize)]
pub struct InstalledProgram {
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub install_location: String,
    pub uninstall_string: String,
    pub estimated_size_bytes: Option<u64>,
    pub source: String,
    /// desktop file path (Linux) for removal guidance
    pub entry_path: Option<PathBuf>,
}

pub fn list_installed() -> Vec<InstalledProgram> {
    let mut out = Vec::new();
    #[cfg(windows)]
    out.extend(windows_list());
    #[cfg(target_os = "linux")]
    out.extend(linux_list());
    #[cfg(target_os = "macos")]
    out.extend(macos_list());
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

#[cfg(windows)]
fn windows_list() -> Vec<InstalledProgram> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;
    const KEYS: [&str; 2] = [
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
        r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ];
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        for sub in KEYS {
            let Ok(root) = RegKey::predef(hive).open_subkey(sub) else { continue };
            for name in root.enum_keys().flatten() {
                let Ok(key) = root.open_subkey(&name) else { continue };
                let get_s = |k: &str| key.get_value::<String, _>(k).unwrap_or_default();
                let display = get_s("DisplayName");
                if display.is_empty() {
                    continue;
                }
                let dedup = format!("{}|{}", display.to_lowercase(), get_s("DisplayVersion"));
                if !seen.insert(dedup) {
                    continue;
                }
                let est_kb: u64 = key.get_value("EstimatedSize").unwrap_or(0);
                out.push(InstalledProgram {
                    name: display,
                    version: get_s("DisplayVersion"),
                    publisher: get_s("Publisher"),
                    install_location: get_s("InstallLocation"),
                    uninstall_string: get_s("UninstallString"),
                    estimated_size_bytes: if est_kb > 0 { Some(est_kb * 1024) } else { None },
                    source: sub.to_string(),
                    entry_path: None,
                });
            }
        }
    }
    out
}

#[cfg(target_os = "linux")]
fn linux_list() -> Vec<InstalledProgram> {
    let mut dirs = vec![PathBuf::from("/usr/share/applications")];
    if let Some(home) = home_dir() {
        dirs.push(home.join(".local/share/applications"));
    }
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    // user entries first (shadow system ones with same filename)
    for dir in dirs.iter().rev() {
        let Ok(rd) = fs::read_dir(dir) else { continue };
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().map(|e| e != "desktop").unwrap_or(true) {
                continue;
            }
            let fields = parse_desktop_file(&path);
            let name = fields.get("Name").cloned().unwrap_or_default();
            if name.is_empty() || !seen.insert(name.to_lowercase()) {
                continue;
            }
            if fields.get("NoDisplay").map(|v| v.eq_ignore_ascii_case("true")).unwrap_or(false) {
                continue;
            }
            out.push(InstalledProgram {
                name,
                version: fields.get("X-AppVersion").cloned().unwrap_or_default(),
                publisher: fields.get("Developer").cloned().unwrap_or_default(),
                install_location: String::new(),
                uninstall_string: fields.get("Exec").cloned().unwrap_or_default(),
                estimated_size_bytes: None,
                source: dir.display().to_string(),
                entry_path: Some(path),
            });
        }
    }
    out
}

#[cfg(target_os = "macos")]
fn macos_list() -> Vec<InstalledProgram> {
    let mut out = Vec::new();
    for dir in [PathBuf::from("/Applications"), home_dir().map(|h| h.join("Applications")).unwrap_or_default()] {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().map(|e| e == "app").unwrap_or(false) {
                let size = walk_files(&p).iter().map(|f| file_size(f)).sum();
                out.push(InstalledProgram {
                    name: p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
                    version: String::new(),
                    publisher: String::new(),
                    install_location: p.display().to_string(),
                    uninstall_string: format!("rm -rf \"{}\"", p.display()),
                    estimated_size_bytes: Some(size),
                    source: dir.display().to_string(),
                    entry_path: Some(p),
                });
            }
        }
    }
    out
}

/// Find a program by (case-insensitive substring) name.
pub fn find_program(name: &str) -> Result<InstalledProgram> {
    let needle = name.to_lowercase();
    let all = list_installed();
    all.iter()
        .find(|p| p.name.to_lowercase() == needle)
        .or_else(|| all.iter().find(|p| p.name.to_lowercase().contains(&needle)))
        .cloned()
        .ok_or_else(|| anyhow!("program matching '{}' not found", name))
}

/// Run the program's uninstaller. Requires explicit confirmation.
/// Windows: executes UninstallString via cmd. Linux: refuses to guess
/// the package manager — returns guidance instead of running anything.
/// macOS: moves the .app bundle to Trash-equivalent (deletes it) only
/// for user-owned apps under ~/Applications.
pub fn uninstall_program(name: &str) -> Result<String> {
    let program = find_program(name)?;
    #[cfg(windows)]
    {
        if program.uninstall_string.trim().is_empty() {
            return Err(anyhow!("'{}' has no uninstall string", program.name));
        }
        let mut uninstall_cmd = std::process::Command::new("cmd");
        uninstall_cmd.args(["/C", &program.uninstall_string]);
        crate::system_info::hide_console_window(&mut uninstall_cmd);
        let status = uninstall_cmd.status().context("launching uninstaller")?;
        return Ok(format!(
            "Uninstaller for '{}' exited with {:?}",
            program.name, status.code()
        ));
    }
    #[cfg(target_os = "linux")]
    {
        let _ = &program;
        Err(anyhow!(
            "'{}' is managed by your distro package manager. Remove it with e.g. \
             `sudo apt remove <pkg>` / `sudo dnf remove <pkg>` / `sudo pacman -R <pkg>` — \
             tjcleaner will not guess. (Its desktop entry is {})",
            program.name,
            program
                .entry_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "?".to_string())
        ))
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(path) = &program.entry_path {
            let home_apps = home_dir().map(|h| h.join("Applications"));
            if home_apps.map(|d| path.starts_with(&d)).unwrap_or(false) {
                fs::remove_dir_all(path)?;
                return Ok(format!("Removed {}", path.display()));
            }
            return Err(anyhow!(
                "'{}' lives in /Applications — move it to Trash manually (or rerun with sudo).",
                program.name
            ));
        }
        Err(anyhow!("no bundle path recorded"))
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = &program;
        Err(anyhow!("uninstall execution unsupported on this platform"))
    }
}
