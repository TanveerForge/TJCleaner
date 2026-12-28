//! Registry Cleaner (Glary: "Registry Cleaner").
//! Windows: finds Run-key values and Uninstall entries whose target
//! executable no longer exists, backs up (reg export) before touching
//! anything, then removes only the flagged values/keys.
//! Linux (equivalent surface): autostart/application desktop entries
//! whose Exec program is gone — cleaned by renaming to `.desktop.bak`,
//! which is fully reversible.

use crate::util::*;
use anyhow::{Context, Result};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct RegistryIssue {
    /// registry key path (Windows) or desktop file (Linux)
    pub key: String,
    pub value_name: String,
    pub value_data: String,
    pub problem: String,
    /// Windows: hive name ("HKCU"/"HKLM"); Linux: ""
    pub hive: String,
    /// Windows: full subkey to delete for orphan uninstall entries
    pub subkey_to_delete: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RegistryReport {
    pub issues: Vec<RegistryIssue>,
    pub platform_note: String,
}

pub fn scan_registry() -> RegistryReport {
    #[cfg(windows)]
    {
        return windows_scan();
    }
    #[cfg(target_os = "linux")]
    {
        return linux_scan();
    }
    #[cfg(target_os = "macos")]
    {
        return RegistryReport {
            issues: Vec::new(),
            platform_note: "macOS has no registry; use Startup Manager / Shortcuts Fixer.".to_string(),
        };
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        RegistryReport {
            issues: Vec::new(),
            platform_note: "registry cleaning unsupported on this platform".to_string(),
        }
    }
}

#[cfg(target_os = "linux")]
fn linux_scan() -> RegistryReport {
    let mut issues = Vec::new();
    let mut dirs = vec![PathBuf::from("/etc/xdg/autostart"), PathBuf::from("/usr/share/applications")];
    if let Some(home) = home_dir() {
        dirs.push(home.join(".config/autostart"));
        dirs.push(home.join(".local/share/applications"));
    }
    for dir in dirs {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().map(|e| e != "desktop").unwrap_or(true) {
                continue;
            }
            let fields = parse_desktop_file(&path);
            if let Some(exec) = fields.get("Exec") {
                let exe = extract_executable(exec);
                if !exe.is_empty() && !program_exists(&exe) {
                    issues.push(RegistryIssue {
                        key: path.display().to_string(),
                        value_name: fields.get("Name").cloned().unwrap_or_default(),
                        value_data: exec.clone(),
                        problem: format!("Referenced program '{}' no longer exists", exe),
                        hive: String::new(),
                        subkey_to_delete: None,
                    });
                }
            }
        }
    }
    RegistryReport {
        issues,
        platform_note: "Linux has no registry: scanned autostart/application entries for dead references (the platform equivalent).".to_string(),
    }
}

#[cfg(windows)]
fn extract_path(command: &str) -> String {
    let exe = extract_executable(command);
    expand_env_vars(&exe)
}

#[cfg(windows)]
fn windows_scan() -> RegistryReport {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;
    let mut issues = Vec::new();
    let run_sub = r"Software\Microsoft\Windows\CurrentVersion\Run";
    for (hive, hive_name) in [(HKEY_CURRENT_USER, "HKCU"), (HKEY_LOCAL_MACHINE, "HKLM")] {
        // --- Run values pointing at missing executables
        if let Ok(key) = RegKey::predef(hive).open_subkey(run_sub) {
            for (name, value) in key.enum_values().flatten() {
                let data = value.to_string();
                let target = extract_path(&data);
                if !target.is_empty()
                    && (target.contains('\\') || target.contains('/'))
                    && !Path::new(&target).exists()
                {
                    issues.push(RegistryIssue {
                        key: run_sub.to_string(),
                        value_name: name,
                        value_data: data,
                        problem: format!("Run entry target '{}' does not exist", target),
                        hive: hive_name.to_string(),
                        subkey_to_delete: None,
                    });
                }
            }
        }
        // --- Orphaned uninstall entries
        for sub_prefix in [
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ] {
            let Ok(root) = RegKey::predef(hive).open_subkey(sub_prefix) else { continue };
            for sub_name in root.enum_keys().flatten() {
                let Ok(key) = root.open_subkey(&sub_name) else { continue };
                let display: String = key.get_value("DisplayName").unwrap_or_default();
                let uninst: String = key.get_value("UninstallString").unwrap_or_default();
                if display.is_empty() || uninst.is_empty() {
                    continue;
                }
                let target = extract_path(&uninst);
                if !target.is_empty()
                    && (target.contains('\\') || target.contains('/'))
                    && !Path::new(&target).exists()
                {
                    issues.push(RegistryIssue {
                        key: format!(r"{}\{}", sub_prefix, sub_name),
                        value_name: display,
                        value_data: uninst,
                        problem: "Uninstall entry whose uninstaller no longer exists (orphaned)".to_string(),
                        hive: hive_name.to_string(),
                        subkey_to_delete: Some(sub_name),
                    });
                }
            }
        }
    }
    RegistryReport {
        issues,
        platform_note: "Windows registry: dead Run values and orphaned uninstall entries. A full .reg backup is written before any change.".to_string(),
    }
}

/// Write a backup before cleaning. Windows: `reg export` of the touched
/// hives. Linux: copies flagged desktop files' contents into the backup.
pub fn backup_registry(issues: &[RegistryIssue], backup_path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        let _ = issues;
        let mut script = String::from("@echo off\r\n");
        script.push_str(&format!("reg export HKCU \"{}\" /y\r\n", backup_path.join("HKCU.reg").display()));
        script.push_str(&format!("reg export HKLM \"{}\" /y\r\n", backup_path.join("HKLM.reg").display()));
        fs::create_dir_all(backup_path)?;
        let bat = backup_path.join("backup.bat");
        fs::write(&bat, script)?;
        let status = std::process::Command::new("cmd").args(["/C", &bat.display().to_string()]).status().context("running reg export backup")?;
        if !status.success() {
            return Err(anyhow::anyhow!("reg export backup failed — refusing to clean without a backup"));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        fs::create_dir_all(backup_path)?;
        let mut manifest = String::new();
        for issue in issues {
            let src = Path::new(&issue.key);
            if let Ok(text) = fs::read_to_string(src) {
                let name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "entry".into());
                fs::write(backup_path.join(&name), text)?;
                manifest.push_str(&format!("{}\t{}\t{}\n", issue.key, issue.value_name, issue.value_data));
            }
        }
        fs::write(backup_path.join("manifest.tsv"), manifest)?;
        Ok(())
    }
}

pub fn default_backup_path() -> PathBuf {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let base = home_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join(format!("tjcleaner-backup-{}", stamp))
}

/// Clean flagged issues. Always backs up first (unless dry-run).
pub fn clean_registry(
    report: &RegistryReport,
    dry_run: bool,
    backup_path: &Path,
) -> Result<CleanReport> {
    let mut rep = CleanReport::new(dry_run, report.issues.len());
    if !dry_run && !report.issues.is_empty() {
        backup_registry(&report.issues, backup_path)
            .context("registry backup failed; no changes made")?;
    }

    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        use winreg::RegKey;
        for issue in &report.issues {
            if dry_run {
                rep.deleted += 1;
                rep.freed_bytes += issue.value_data.len() as u64;
                continue;
            }
            let hive = if issue.hive == "HKLM" {
                HKEY_LOCAL_MACHINE
            } else {
                HKEY_CURRENT_USER
            };
            let result: anyhow::Result<()> = (|| {
                if let Some(sub) = &issue.subkey_to_delete {
                    // delete the whole orphaned uninstall subkey
                    let parent = issue.key.rsplit_once('\\').map(|(p, _)| p.to_string()).unwrap_or_else(|| issue.key.clone());
                    let parent_key = RegKey::predef(hive).open_subkey_with_flags(&parent, winreg::enums::KEY_ALL_ACCESS)?;
                    parent_key.delete_subkey_all(sub)?;
                } else {
                    let key = RegKey::predef(hive).open_subkey_with_flags(&issue.key, winreg::enums::KEY_ALL_ACCESS)?;
                    key.delete_value(&issue.value_name)?;
                }
                Ok(())
            })();
            match result {
                Ok(()) => {
                    rep.deleted += 1;
                    rep.freed_bytes += issue.value_data.len() as u64;
                }
                Err(e) => rep.failed.push(format!("{}: {}", issue.value_name, e)),
            }
        }
    }
    #[cfg(not(windows))]
    {
        for issue in &report.issues {
            let src = Path::new(&issue.key);
            if dry_run {
                rep.deleted += 1;
                continue;
            }
            // Reversible: rename to .desktop.bak instead of deleting.
            let dest = {
                let mut s = src.display().to_string();
                s.push_str(".bak");
                PathBuf::from(s)
            };
            // System-owned entries cannot be renamed without sudo; skip
            // them gracefully and tell the user.
            match fs::rename(src, &dest) {
                Ok(()) => rep.deleted += 1,
                Err(e) => rep.failed.push(format!("{} (needs write permission?): {}", issue.key, e)),
            }
        }
    }
    Ok(rep)
}
