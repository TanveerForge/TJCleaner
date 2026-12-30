//! System Restore points (Glary: "System Restore") — read-only listing
//! via each OS's own mechanism:
//! Windows `Get-ComputerRestorePoint`, Linux Timeshift snapshot dirs,
//! macOS `tmutil listlocalsnapshots`. Creating/deleting restore points
//! is left to the OS tools (and deliberately not automated here).

#[cfg(not(target_os = "linux"))]
use crate::system_info::run_capture;
use serde::Serialize;
#[cfg(target_os = "linux")]
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize)]
pub struct RestorePoint {
    pub id: String,
    pub description: String,
    pub created: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RestoreReport {
    pub points: Vec<RestorePoint>,
    pub note: String,
}

pub fn list_restore_points() -> RestoreReport {
    #[cfg(windows)]
    {
        return windows_points();
    }
    #[cfg(target_os = "linux")]
    {
        return linux_points();
    }
    #[cfg(target_os = "macos")]
    {
        return macos_points();
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        RestoreReport {
            points: Vec::new(),
            note: "restore points unsupported on this platform".to_string(),
        }
    }
}

#[cfg(windows)]
fn windows_points() -> RestoreReport {
    let cmd = "Get-ComputerRestorePoint | Select-Object SequenceNumber,Description,CreationTime | ConvertTo-Csv -NoTypeInformation";
    match run_capture("powershell", &["-NoProfile", "-Command", cmd]) {
        Some(out) => {
            let points = parse_powershell_csv(&out);
            RestoreReport {
                points,
                note: "Get-ComputerRestorePoint (create/delete via System Protection settings)".to_string(),
            }
        }
        None => RestoreReport {
            points: Vec::new(),
            note: "PowerShell not available to query restore points".to_string(),
        },
    }
}

/// CSV with header `"SequenceNumber","Description","CreationTime"`.
pub fn parse_powershell_csv(text: &str) -> Vec<RestorePoint> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if i == 0 || line.trim().is_empty() {
            continue;
        }
        let fields = split_csv_simple(line);
        if fields.len() >= 3 {
            out.push(RestorePoint {
                id: fields[0].clone(),
                description: fields[1].clone(),
                created: fields[2].clone(),
                source: "Windows System Restore".to_string(),
            });
        }
    }
    out
}

fn split_csv_simple(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            in_quotes = true;
        } else if c == ',' {
            fields.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    fields.push(cur.trim().to_string());
    fields
}

#[cfg(target_os = "linux")]
fn linux_points() -> RestoreReport {
    let candidates = [
        PathBuf::from("/timeshift/snapshots"),
        PathBuf::from("/run/timeshift/backup/snapshots"),
        PathBuf::from("/timeshift--snapshots"),
    ];
    let mut points = Vec::new();
    for dir in candidates {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                points.push(RestorePoint {
                    id: name.clone(),
                    description: format!("Timeshift snapshot {}", name),
                    created: String::new(),
                    source: dir.display().to_string(),
                });
            }
        }
    }
    points.sort_by(|a, b| b.id.cmp(&a.id));
    RestoreReport {
        note: if points.is_empty() {
            "No Timeshift snapshots found in standard locations (Linux has no built-in restore points; Timeshift/snapper provide them)".to_string()
        } else {
            "Timeshift snapshots (manage with the Timeshift GUI/CLI)".to_string()
        },
        points,
    }
}

#[cfg(target_os = "macos")]
fn macos_points() -> RestoreReport {
    match run_capture("tmutil", &["listlocalsnapshots", "/"]) {
        Some(out) => {
            let points = out
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .map(|name| RestorePoint {
                    id: name.clone(),
                    description: name.clone(),
                    created: String::new(),
                    source: "APFS local snapshot (tmutil)".to_string(),
                })
                .collect();
            RestoreReport {
                points,
                note: "tmutil listlocalsnapshots /".to_string(),
            }
        }
        None => RestoreReport {
            points: Vec::new(),
            note: "tmutil not available".to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_powershell_restore_csv() {
        let sample = "\"SequenceNumber\",\"Description\",\"CreationTime\"\n\"12\",\"Windows Update\",\"20260101120000.000000-300\"\n";
        let p = parse_powershell_csv(sample);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].id, "12");
        assert_eq!(p[0].description, "Windows Update");
    }
}
