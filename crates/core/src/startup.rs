//! Startup Manager (Glary: "Startup Manager").
//! Lists auto-launch entries and enables/disables them reversibly.
//! Windows: Run/RunOnce registry keys + Startup folder.
//! Linux: freedesktop autostart `.desktop` files (spec-compliant:
//! a user `Hidden=true` copy overrides a system entry).
//! macOS: LaunchAgents/Daemons listing (toggle via moving the plist).

#[cfg(target_os = "linux")]
use crate::util::*;
use anyhow::{anyhow, Result};
#[cfg(target_os = "linux")]
use anyhow::Context;
use directories::BaseDirs;
use serde::Serialize;
use std::fs;
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
pub struct StartupItem {
    pub name: String,
    pub command: String,
    /// Human description of where it lives, e.g. "HKCU Run" or "~/.config/autostart"
    pub location: String,
    pub path: Option<PathBuf>,
    pub enabled: bool,
    pub kind: String,
    /// Heuristic boot-cost rating: "High" / "Medium" / "Low"
    /// (known heavyweight auto-starters vs. tiny helpers).
    pub impact: String,
}

/// Rough boot-impact heuristic by program name/command keywords.
/// This is a hint for review, not a measurement — Glary shows a
/// similar rating; exact delay measurement needs boot tracing.
pub fn impact_for(name: &str, command: &str) -> String {
    const HIGH: &[&str] = &[
        "teams", "spotify", "onedrive", "dropbox", "adobe", "creative cloud",
        "docker", "vmware", "outlook", "slack", "discord", "steam", "zoom",
        "telegram", "whatsapp", "google drive", "icloud", "skype", "epic games",
    ];
    const MEDIUM: &[&str] = &[
        "update", "updater", "helper", "sync", "cloud", "service", "agent", "tray", "launcher",
    ];
    let hay = format!("{} {}", name, command).to_lowercase();
    if HIGH.iter().any(|k| hay.contains(k)) {
        "High".to_string()
    } else if MEDIUM.iter().any(|k| hay.contains(k)) {
        "Medium".to_string()
    } else {
        "Low".to_string()
    }
}

pub fn list_startup() -> Vec<StartupItem> {
    let mut items = Vec::new();
    #[cfg(windows)]
    items.extend(windows_list());
    #[cfg(target_os = "linux")]
    items.extend(linux_list());
    #[cfg(target_os = "macos")]
    items.extend(macos_list());
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = &mut items;
    }
    items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    items
}

// ---------------- Linux ----------------
#[cfg(target_os = "linux")]
fn autostart_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("/etc/xdg/autostart")];
    if let Some(base) = BaseDirs::new() {
        dirs.push(base.config_dir().join("autostart"));
    }
    dirs
}

#[cfg(target_os = "linux")]
fn linux_list() -> Vec<StartupItem> {
    let mut items = Vec::new();
    let mut seen_user: std::collections::HashSet<String> = Default::default();
    // user dir first so it shadows system entries of the same name
    for dir in autostart_dirs().iter().rev() {
        let is_user = dir.ends_with("autostart") && dir.parent().map(|p| p.ends_with(".config")).unwrap_or(false);
        let Ok(rd) = fs::read_dir(dir) else { continue };
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().map(|e| e != "desktop").unwrap_or(true) {
                continue;
            }
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let fields = parse_desktop_file(&path);
            if fields.get("Type").map(|t| t != "Application").unwrap_or(false) {
                continue;
            }
            if is_user {
                seen_user.insert(stem.clone());
            } else if seen_user.contains(&stem) {
                continue; // shadowed by user override
            }
            let hidden = fields.get("Hidden").map(|v| v.eq_ignore_ascii_case("true")).unwrap_or(false);
            let gnome_off = fields
                .get("X-GNOME-autostart-enabled")
                .map(|v| v.eq_ignore_ascii_case("false"))
                .unwrap_or(false);
            let only_show = fields.contains_key("OnlyShowIn");
            let _ = only_show;
            let item_name = fields.get("Name").cloned().unwrap_or_else(|| stem.clone());
            let item_cmd = fields.get("Exec").cloned().unwrap_or_default();
            let impact = impact_for(&item_name, &item_cmd);
            items.push(StartupItem {
                name: item_name,
                command: item_cmd,
                location: dir.display().to_string(),
                path: Some(path),
                enabled: !hidden && !gnome_off,
                kind: "Autostart application".to_string(),
                impact,
            });
        }
    }
    items
}

#[cfg(target_os = "linux")]
fn set_desktop_hidden(path: &Path, hidden: bool) -> Result<()> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let hidden_str = if hidden { "true" } else { "false" };
    let gnome_str = if hidden { "false" } else { "true" };

    // Pass 1: within [Desktop Entry] only, update BOTH keys if present
    // (the old code stopped at the first one, leaving stale values).
    let mut out_lines: Vec<String> = Vec::new();
    let mut in_entry = false;
    let mut found_key = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_entry = trimmed.eq_ignore_ascii_case("[Desktop Entry]");
            out_lines.push(line.to_string());
            continue;
        }
        if in_entry && trimmed.starts_with("Hidden=") {
            out_lines.push(format!("Hidden={}", hidden_str));
            found_key = true;
        } else if in_entry && trimmed.starts_with("X-GNOME-autostart-enabled=") {
            out_lines.push(format!("X-GNOME-autostart-enabled={}", gnome_str));
            found_key = true;
        } else {
            out_lines.push(line.to_string());
        }
    }
    // Pass 2: neither key present -> insert Hidden= directly under the
    // [Desktop Entry] header (NOT at EOF, which would land in the last
    // [Desktop Action ...] group of multi-group files).
    if !found_key {
        if let Some(pos) = out_lines
            .iter()
            .position(|l| l.trim().eq_ignore_ascii_case("[Desktop Entry]"))
        {
            out_lines.insert(pos + 1, format!("Hidden={}", hidden_str));
        } else {
            out_lines.push("[Desktop Entry]".to_string());
            out_lines.push(format!("Hidden={}", hidden_str));
        }
    }
    fs::write(path, out_lines.join("\n") + "\n")?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn set_enabled_linux(item: &StartupItem, enabled: bool) -> Result<()> {
    let path = item
        .path
        .clone()
        .ok_or_else(|| anyhow!("startup item has no file path"))?;
    let user_dir = BaseDirs::new()
        .map(|b| b.config_dir().join("autostart"))
        .ok_or_else(|| anyhow!("no config directory"))?;
    let is_user_file = path.starts_with(&user_dir);
    if is_user_file {
        set_desktop_hidden(&path, !enabled)
    } else {
        // System entry: write a user override copy with Hidden toggled.
        fs::create_dir_all(&user_dir)?;
        let text = fs::read_to_string(&path)?;
        let file_name = path.file_name().expect("file name");
        let dest = user_dir.join(file_name);
        fs::write(&dest, text)?;
        set_desktop_hidden(&dest, !enabled)
    }
}

// ---------------- Windows ----------------
#[cfg(windows)]
fn windows_list() -> Vec<StartupItem> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;
    let mut items = Vec::new();
    let run_keys = [
        (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Run", "HKCU Run"),
        (HKEY_LOCAL_MACHINE, r"Software\Microsoft\Windows\CurrentVersion\Run", "HKLM Run"),
        (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\RunOnce", "HKCU RunOnce"),
        (HKEY_LOCAL_MACHINE, r"Software\Microsoft\Windows\CurrentVersion\RunOnce", "HKLM RunOnce"),
    ];
    for (hive, subkey, label) in run_keys {
        let Ok(key) = RegKey::predef(hive).open_subkey(subkey) else { continue };
        for (name, value) in key.enum_values().flatten() {
            let command = value.to_string();
            let impact = impact_for(&name, &command);
            items.push(StartupItem {
                command,
                path: None,
                name,
                location: label.to_string(),
                enabled: true,
                kind: "Registry Run entry".to_string(),
                impact,
            });
        }
    }
    // Disabled copies parked under our vault key
    let vault = r"Software\Microsoft\Windows\CurrentVersion\RunDisabledByTJCleaner";
    for (hive, label) in [(HKEY_CURRENT_USER, "HKCU (disabled)"), (HKEY_LOCAL_MACHINE, "HKLM (disabled)")] {
        let Ok(key) = RegKey::predef(hive).open_subkey(vault) else { continue };
        for (name, value) in key.enum_values().flatten() {
            let command = value.to_string();
            let impact = impact_for(&name, &command);
            items.push(StartupItem {
                command,
                path: None,
                name,
                location: label.to_string(),
                enabled: false,
                kind: "Registry Run entry (disabled)".to_string(),
                impact,
            });
        }
    }
    // Startup folder shortcuts (.lnk enabled, .lnk.disabled disabled)
    if let Some(base) = BaseDirs::new() {
        let folder = base
            .home_dir()
            .join(r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup");
        if let Ok(rd) = fs::read_dir(&folder) {
            for entry in rd.flatten() {
                let p = entry.path();
                let fname = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let disabled = fname.ends_with(".disabled");
                if fname.ends_with(".lnk") || fname.ends_with(".lnk.disabled") {
                    let item_name = fname.trim_end_matches(".disabled").trim_end_matches(".lnk").to_string();
                    let command = p.display().to_string();
                    let impact = impact_for(&item_name, &command);
                    items.push(StartupItem {
                        name: item_name,
                        command,
                        location: "Startup folder".to_string(),
                        path: Some(p),
                        enabled: !disabled,
                        kind: "Startup shortcut".to_string(),
                        impact,
                    });
                }
            }
        }
    }
    items
}

#[cfg(windows)]
fn set_enabled_windows(item: &StartupItem, enabled: bool) -> Result<()> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;
    // Shortcut in Startup folder: rename toggle
    if let Some(path) = &item.path {
        if path.exists() {
            let target = if enabled {
                let s = path.display().to_string();
                PathBuf::from(s.trim_end_matches(".disabled"))
            } else {
                let mut s = path.display().to_string();
                s.push_str(".disabled");
                PathBuf::from(s)
            };
            fs::rename(path, &target)?;
            return Ok(());
        }
    }
    let vault_sub = r"Software\Microsoft\Windows\CurrentVersion\RunDisabledByTJCleaner";
    let run_sub = r"Software\Microsoft\Windows\CurrentVersion\Run";
    // Work out which hive holds the entry right now, by probing both.
    let hives = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE];
    for hive in hives {
        let in_vault = RegKey::predef(hive)
            .open_subkey(vault_sub)
            .map(|k| k.get_value::<String, _>(&item.name).is_ok())
            .unwrap_or(false);
        let in_run = RegKey::predef(hive)
            .open_subkey(run_sub)
            .map(|k| k.get_value::<String, _>(&item.name).is_ok())
            .unwrap_or(false);
        if enabled && in_vault && !in_run {
            let vault_key = RegKey::predef(hive).open_subkey_with_flags(vault_sub, winreg::enums::KEY_ALL_ACCESS)?;
            let value: String = vault_key.get_value(&item.name)?;
            RegKey::predef(hive)
                .create_subkey(run_sub)?
                .0
                .set_value(&item.name, &value)?;
            vault_key.delete_value(&item.name)?;
            return Ok(());
        }
        if !enabled && in_run && !in_vault {
            let run_key = RegKey::predef(hive).open_subkey_with_flags(run_sub, winreg::enums::KEY_ALL_ACCESS)?;
            let value: String = run_key.get_value(&item.name)?;
            RegKey::predef(hive)
                .create_subkey(vault_sub)?
                .0
                .set_value(&item.name, &value)?;
            run_key.delete_value(&item.name)?;
            return Ok(());
        }
    }
    Err(anyhow!("entry '{}' not found in Run keys or Startup folder", item.name))
}

// ---------------- macOS ----------------
#[cfg(target_os = "macos")]
fn macos_list() -> Vec<StartupItem> {
    let mut items = Vec::new();
    let Some(base) = BaseDirs::new() else { return items };
    let dirs = [
        (base.home_dir().join("Library/LaunchAgents"), "User LaunchAgent", true),
        (PathBuf::from("/Library/LaunchAgents"), "System LaunchAgent", false),
        (PathBuf::from("/Library/LaunchDaemons"), "LaunchDaemon", false),
    ];
    for (dir, label, _user) in dirs {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().map(|e| e == "plist").unwrap_or(false) {
                let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let command = p.display().to_string();
                let impact = impact_for(&name, &command);
                items.push(StartupItem {
                    command,
                    enabled: true,
                    path: Some(p),
                    name,
                    location: label.to_string(),
                    kind: "Launch agent/daemon".to_string(),
                    impact,
                });
            }
        }
    }
    items
}

#[cfg(target_os = "macos")]
fn set_enabled_macos(item: &StartupItem, enabled: bool) -> Result<()> {
    let path = item.path.clone().ok_or_else(|| anyhow!("no path"))?;
    let label = path
        .file_stem()
        .map(|s| format!("com.apple.launchd.{}", s.to_string_lossy()))
        .unwrap_or_default();
    let _ = label;
    let display = path.display().to_string();
    if enabled {
        let status = std::process::Command::new("launchctl").args(["load", &display]).status();
        match status {
            Ok(s) if s.success() => Ok(()),
            _ => Err(anyhow!("launchctl load failed for {}", display)),
        }
    } else {
        let status = std::process::Command::new("launchctl").args(["unload", &display]).status();
        match status {
            Ok(s) if s.success() => Ok(()),
            _ => Err(anyhow!("launchctl unload failed for {}", display)),
        }
    }
}

/// Enable/disable a startup item identified by exact name
/// (case-insensitive) or path. Reversible by design.
pub fn set_startup_enabled(name_or_path: &str, enabled: bool) -> Result<String> {
    let items = list_startup();
    let needle = name_or_path.to_lowercase();
    let item = items
        .iter()
        .find(|i| {
            i.name.to_lowercase() == needle
                || i.path
                    .as_ref()
                    .map(|p| p.display().to_string().to_lowercase() == needle)
                    .unwrap_or(false)
        })
        .ok_or_else(|| anyhow!("startup item '{}' not found; run `startup list` first", name_or_path))?;

    #[cfg(target_os = "linux")]
    set_enabled_linux(item, enabled)?;
    #[cfg(windows)]
    set_enabled_windows(item, enabled)?;
    #[cfg(target_os = "macos")]
    set_enabled_macos(item, enabled)?;
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (item, enabled);
        return Err(anyhow!("startup toggling unsupported on this platform"));
    }
    Ok(format!(
        "{} startup item '{}'",
        if enabled { "Enabled" } else { "Disabled" },
        item.name
    ))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn temp_desktop(contents: &str, tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("tjcleaner-test-{}-{}.desktop", std::process::id(), tag));
        fs::write(&p, contents).unwrap();
        p
    }

    #[test]
    fn hidden_inserted_after_entry_header_not_at_eof() {
        let path = temp_desktop("[Desktop Entry]\nName=Foo\nExec=foo\n\n[Desktop Action new]\nName=New\nExec=foo --new\n", "insert");
        set_desktop_hidden(&path, true).unwrap();
        let out = fs::read_to_string(&path).unwrap();
        let hidden_pos = out.find("Hidden=true").expect("Hidden inserted");
        let action_pos = out.find("[Desktop Action").unwrap();
        assert!(hidden_pos < action_pos, "Hidden must be in Desktop Entry group, got:\n{}", out);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn both_keys_updated_when_present() {
        let path = temp_desktop("[Desktop Entry]\nName=Foo\nExec=foo\nHidden=false\nX-GNOME-autostart-enabled=true\n", "bothkeys");
        set_desktop_hidden(&path, true).unwrap();
        let out = fs::read_to_string(&path).unwrap();
        assert!(out.contains("Hidden=true"), "{}", out);
        assert!(out.contains("X-GNOME-autostart-enabled=false"), "{}", out);
        set_desktop_hidden(&path, false).unwrap();
        let out = fs::read_to_string(&path).unwrap();
        assert!(out.contains("Hidden=false"), "{}", out);
        assert!(out.contains("X-GNOME-autostart-enabled=true"), "{}", out);
        let _ = fs::remove_file(&path);
    }
}
