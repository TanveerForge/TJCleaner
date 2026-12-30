//! Drivers Manager (Glary: "Drivers Manager") — read-only inventory.
//! Windows: `driverquery` CSV. Linux: `/proc/modules`.
//! macOS: `kextstat`. Parsers are pure functions (unit-tested).

#[cfg(not(target_os = "linux"))]
use crate::system_info::run_capture;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct DriverInfo {
    pub name: String,
    pub version: String,
    pub provider: String,
    pub state: String,
    pub path: String,
}

pub fn list_drivers() -> Vec<DriverInfo> {
    #[cfg(target_os = "linux")]
    {
        if let Ok(text) = std::fs::read_to_string("/proc/modules") {
            return parse_proc_modules(&text);
        }
    }
    #[cfg(windows)]
    {
        if let Some(out) = run_capture("driverquery", &["/FO", "CSV", "/NH"]) {
            return parse_driverquery_csv(&out);
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(out) = run_capture("kextstat", &[]) {
            return parse_kextstat(&out);
        }
    }
    Vec::new()
}

/// `/proc/modules`: `name size refcount deps state address`
pub fn parse_proc_modules(text: &str) -> Vec<DriverInfo> {
    let mut out = Vec::new();
    for line in text.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 5 {
            out.push(DriverInfo {
                name: cols[0].to_string(),
                version: cols[1].to_string(),
                provider: String::new(),
                state: cols[4].to_string(),
                path: String::new(),
            });
        }
    }
    out
}

/// Minimal CSV line splitter handling double-quoted fields.
fn split_csv_line(line: &str) -> Vec<String> {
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

/// `driverquery /FO CSV /NH`:
/// "Module Name","Display Name","Driver Type","Driver State",...,"Path",...
pub fn parse_driverquery_csv(text: &str) -> Vec<DriverInfo> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let cols = split_csv_line(line);
        if cols.len() >= 4 {
            out.push(DriverInfo {
                name: cols[0].clone(),
                version: String::new(),
                provider: cols.get(1).cloned().unwrap_or_default(),
                state: cols.get(3).cloned().unwrap_or_default(),
                path: cols.get(5).cloned().unwrap_or_default(),
            });
        }
    }
    out
}

/// `kextstat`: index refs address size wired name (version) id
pub fn parse_kextstat(text: &str) -> Vec<DriverInfo> {
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 6 {
            let version = cols
                .iter()
                .find(|c| c.starts_with('(') && c.ends_with(')'))
                .map(|c| c.trim_matches(|ch| ch == '(' || ch == ')').to_string())
                .unwrap_or_default();
            out.push(DriverInfo {
                name: cols[5].to_string(),
                version,
                provider: String::new(),
                state: "loaded".to_string(),
                path: String::new(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_modules() {
        let sample = "snd_hda_intel 49152 2 - Live 0x00000000\nusb_storage 65536 1 - Live 0x00000000\n";
        let d = parse_proc_modules(sample);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].name, "snd_hda_intel");
        assert_eq!(d[0].state, "Live");
    }

    #[test]
    fn parses_driverquery_csv() {
        let sample = "\"myfmt\",\"My Format Driver\",\"Kernel\",\"Running\",\"C:\\Windows\\System32\\drivers\\myfmt.sys\"\n";
        let d = parse_driverquery_csv(sample);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].name, "myfmt");
        assert_eq!(d[0].state, "Running");
    }

    #[test]
    fn parses_kextstat() {
        let sample = "Index Reference Count Address Size Wired Name (Version) Identifier\n  1    0 0xffffff7f8a000000 0x3000 0x3000 com.apple.driver.AppleHDA (280.0) com.apple.driver.AppleHDA\n";
        let d = parse_kextstat(sample);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].name, "com.apple.driver.AppleHDA");
        assert_eq!(d[0].version, "280.0");
    }
}
