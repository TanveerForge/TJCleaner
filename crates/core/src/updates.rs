//! Software Update checker (Glary: "Software Update") — read-only list
//! of available package updates, using each OS's own package tool:
//! Windows `winget upgrade`, Linux `apt list --upgradable` / `dnf`,
//! macOS `softwareupdate -l`. Parsers are pure + unit-tested.

use crate::system_info::run_capture;
use serde::Serialize;
#[cfg(target_os = "linux")]
use std::process::Command;

#[derive(Debug, Clone, Serialize)]
pub struct UpdateInfo {
    pub name: String,
    pub id: String,
    pub current_version: String,
    pub available_version: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdatesReport {
    pub updates: Vec<UpdateInfo>,
    /// Tool/platform note (what was run, or why nothing was listed).
    pub note: String,
}

/// Run a command capturing stdout regardless of exit code
/// (e.g. `dnf check-update` exits 100 when updates exist).
#[cfg(target_os = "linux")]
fn run_capture_any(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).to_string())
}

pub fn list_updates() -> UpdatesReport {
    #[cfg(windows)]
    {
        return windows_updates();
    }
    #[cfg(target_os = "linux")]
    {
        return linux_updates();
    }
    #[cfg(target_os = "macos")]
    {
        return macos_updates();
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        UpdatesReport {
            updates: Vec::new(),
            note: "software update check unsupported on this platform".to_string(),
        }
    }
}

#[cfg(windows)]
fn windows_updates() -> UpdatesReport {
    match run_capture("winget", &["upgrade", "--accept-source-agreements", "--disable-interactivity"]) {
        Some(out) => {
            let updates = parse_winget_table(&out);
            let note = if updates.is_empty() {
                let tail = out.lines().last().unwrap_or("").trim().to_string();
                format!("winget upgrade: {}", if tail.is_empty() { "no output".into() } else { tail })
            } else {
                "winget upgrade".to_string()
            };
            UpdatesReport { updates, note }
        }
        None => UpdatesReport {
            updates: Vec::new(),
            note: "winget not found. Install 'App Installer' from the Microsoft Store to list Windows updates.".to_string(),
        },
    }
}

/// Parse `winget upgrade`'s fixed-column table by header positions.
pub fn parse_winget_table(text: &str) -> Vec<UpdateInfo> {
    let lines: Vec<&str> = text.lines().collect();
    let header_idx = lines.iter().position(|l| l.contains("Name") && l.contains("Id") && l.contains("Version"));
    let Some(hi) = header_idx else { return Vec::new() };
    let header = lines[hi];
    let col = |name: &str| header.find(name);
    let (Some(n0), Some(i0), Some(v0)) = (col("Name"), col("Id"), col("Version")) else {
        return Vec::new();
    };
    let a0 = col("Available").unwrap_or(header.len());
    let s0 = col("Source");
    let slice = |line: &str, from: usize, to: usize| -> String {
        let line_chars: Vec<char> = line.chars().collect();
        let to = to.min(line_chars.len());
        if from >= line_chars.len() {
            return String::new();
        }
        line_chars[from.min(line_chars.len())..to].iter().collect::<String>().trim().to_string()
    };
    let mut out = Vec::new();
    for line in lines.iter().skip(hi + 1) {
        if line.trim().is_empty() || line.trim().starts_with("---") {
            continue;
        }
        if line.len() < v0 {
            continue;
        }
        let name = slice(line, n0, i0);
        let id = slice(line, i0, v0);
        let current = slice(line, v0, a0);
        let avail = slice(line, a0, s0.unwrap_or(usize::MAX));
        if id.is_empty() || avail.is_empty() || avail == "Unknown" && current.is_empty() {
            continue;
        }
        out.push(UpdateInfo {
            name,
            id,
            current_version: current,
            available_version: avail,
            source: s0.map(|s| slice(line, s, usize::MAX)).unwrap_or_default(),
        });
    }
    out
}

#[cfg(target_os = "linux")]
fn linux_updates() -> UpdatesReport {
    // Debian/Ubuntu: apt list --upgradable (does not refresh indexes)
    if which("apt") {
        if let Some(out) = run_capture("apt", &["list", "--upgradable"]) {
            let updates = parse_apt_upgradable(&out);
            return UpdatesReport {
                updates,
                note: "apt list --upgradable (run 'sudo apt update' first for the freshest list)".to_string(),
            };
        }
    }
    if which("dnf") {
        if let Some(out) = run_capture_any("dnf", &["check-update", "-q"]) {
            let updates = parse_dnf_check_update(&out);
            return UpdatesReport {
                updates,
                note: "dnf check-update".to_string(),
            };
        }
    }
    if which("checkupdates") {
        if let Some(out) = run_capture_any("checkupdates", &[]) {
            let updates = parse_checkupdates(&out);
            return UpdatesReport {
                updates,
                note: "checkupdates (Arch)".to_string(),
            };
        }
    }
    UpdatesReport {
        updates: Vec::new(),
        note: "no supported Linux package tool found (apt/dnf/checkupdates)".to_string(),
    }
}

#[cfg(target_os = "linux")]
fn which(program: &str) -> bool {
    crate::util::program_exists(program)
}

/// `apt list --upgradable` lines:
/// `pkg/suite 1.2.3 amd64 [upgradable from: 1.2.2]`
pub fn parse_apt_upgradable(text: &str) -> Vec<UpdateInfo> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(pkgfield), Some(avail)) = (parts.next(), parts.next()) else { continue };
        if !pkgfield.contains('/') {
            continue; // "Listing..." header etc.
        }
        let name = pkgfield.split('/').next().unwrap_or(pkgfield).to_string();
        let current = line
            .split("upgradable from:")
            .nth(1)
            .map(|s| s.trim().trim_end_matches(']').trim().to_string())
            .unwrap_or_default();
        out.push(UpdateInfo {
            name,
            id: pkgfield.to_string(),
            current_version: current,
            available_version: avail.to_string(),
            source: "apt".to_string(),
        });
    }
    out
}

/// `dnf check-update` lines: `pkg.arch  version  repo` (after blank lines)
pub fn parse_dnf_check_update(text: &str) -> Vec<UpdateInfo> {
    let mut out = Vec::new();
    for line in text.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 2 && cols[0].contains('.') && cols[1].chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
            out.push(UpdateInfo {
                name: cols[0].to_string(),
                id: cols[0].to_string(),
                current_version: String::new(),
                available_version: cols[1].to_string(),
                source: cols.get(2).unwrap_or(&"dnf").to_string(),
            });
        }
    }
    out
}

/// Arch `checkupdates` lines: `pkg old -> new`
pub fn parse_checkupdates(text: &str) -> Vec<UpdateInfo> {
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some((name, rest)) = line.split_once(" -> ") {
            let parts: Vec<&str> = name.split_whitespace().collect();
            if parts.len() >= 2 {
                out.push(UpdateInfo {
                    name: parts[0].to_string(),
                    id: parts[0].to_string(),
                    current_version: parts[1].to_string(),
                    available_version: rest.trim().to_string(),
                    source: "pacman".to_string(),
                });
            }
        }
    }
    out
}

#[cfg(target_os = "macos")]
fn macos_updates() -> UpdatesReport {
    match run_capture("softwareupdate", &["-l"]) {
        Some(out) => UpdatesReport {
            updates: parse_softwareupdate(&out),
            note: "softwareupdate -l".to_string(),
        },
        None => UpdatesReport {
            updates: Vec::new(),
            note: "softwareupdate not available".to_string(),
        },
    }
}

/// `softwareupdate -l` blocks look like:
/// `* Release Name-1.2.3` ... newer: `Title: X, Version: 1.2.3, ...`
pub fn parse_softwareupdate(text: &str) -> Vec<UpdateInfo> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("* ") {
            let rest = line[2..].trim();
            // split "Name-1.2.3" at last '-' followed by a digit
            let mut name = rest.to_string();
            let mut ver = String::new();
            if let Some(pos) = rest.rfind('-') {
                if rest[pos + 1..].chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
                    name = rest[..pos].to_string();
                    ver = rest[pos + 1..].to_string();
                }
            }
            out.push(UpdateInfo {
                name: name.clone(),
                id: name,
                current_version: String::new(),
                available_version: ver,
                source: "softwareupdate".to_string(),
            });
        } else if line.contains("Version:") {
            let title = line.split(',').next().unwrap_or("").trim().trim_start_matches("Title:").trim().to_string();
            let ver = line
                .split("Version:")
                .nth(1)
                .and_then(|s| s.split(',').next())
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            if !title.is_empty() {
                out.push(UpdateInfo {
                    name: title.clone(),
                    id: title,
                    current_version: String::new(),
                    available_version: ver,
                    source: "softwareupdate".to_string(),
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_apt() {
        let sample = "Listing... Done\ncurl/jammy-updates 7.81.0-1ubuntu1.15 amd64 [upgradable from: 7.81.0-1ubuntu1.10]\ngit/jammy-updates 1:2.34.1-1ubuntu1.10 amd64 [upgradable from: 1:2.34.1-1ubuntu1.9]\n";
        let u = parse_apt_upgradable(sample);
        assert_eq!(u.len(), 2);
        assert_eq!(u[0].name, "curl");
        assert_eq!(u[0].available_version, "7.81.0-1ubuntu1.15");
        assert_eq!(u[0].current_version, "7.81.0-1ubuntu1.10");
    }

    #[test]
    fn parses_winget_table() {
        // columns aligned exactly as header positions dictate
        let header = format!("{:<40}{:<24}{:<14}{:<14}Source", "Name", "Id", "Version", "Available");
        let row = format!("{:<40}{:<24}{:<14}{:<14}winget", "Git", "Git.Git", "2.40.0", "2.44.0");
        let text = format!("{}\n{}\n{} upgrades available.\n", header, row, 1);
        let u = parse_winget_table(&text);
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].name, "Git");
        assert_eq!(u[0].id, "Git.Git");
        assert_eq!(u[0].current_version, "2.40.0");
        assert_eq!(u[0].available_version, "2.44.0");
    }

    #[test]
    fn parses_checkupdates() {
        let u = parse_checkupdates("linux 6.8.1-1 -> 6.8.2-1\n");
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].current_version, "6.8.1-1");
        assert_eq!(u[0].available_version, "6.8.2-1");
    }

    #[test]
    fn parses_softwareupdate() {
        let u = parse_softwareupdate("* Safari-17.4\nTitle: macOS Sonoma 14.4, Version: 14.4, Size: 1234K\n");
        assert_eq!(u.len(), 2);
        assert_eq!(u[0].name, "Safari");
        assert_eq!(u[1].available_version, "14.4");
    }
}
