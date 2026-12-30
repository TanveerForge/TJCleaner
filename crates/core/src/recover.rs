//! File Undelete, trash edition (Glary: "File Undelete").
//! Recovers files that are still in the Recycle Bin / Trash — the safe,
//! supported subset of undelete (deep disk carving for formatted media
//! needs raw-device filesystem parsing and is intentionally not faked).
//! Linux: `~/.local/share/Trash` (+ `.trashinfo`). Windows: `$Recycle.Bin`
//! `$I` metadata. macOS: `~/.Trash` (original path unknown -> restored
//! into `~/Recovered`).

use crate::util::*;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct DeletedItem {
    /// path of the trashed data file
    pub path: PathBuf,
    pub original_path: PathBuf,
    pub deleted_at: String,
    pub size: u64,
    pub source: String,
}

#[allow(unreachable_code)] // windows/linux/macos branches all return; fallback covers other platforms
pub fn scan_deleted() -> Vec<DeletedItem> {
    #[cfg(target_os = "linux")]
    {
        if let Some(home) = home_dir() {
            return scan_trash_in(&home.join(".local/share/Trash"));
        }
    }
    #[cfg(windows)]
    {
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
        return scan_recycle_bin_in(&PathBuf::from(format!(r"{}\$Recycle.Bin", drive)));
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = home_dir() {
            let trash = home.join(".Trash");
            let mut out = Vec::new();
            for p in walk_files(&trash) {
                out.push(DeletedItem {
                    size: file_size(&p),
                    original_path: home.join("Recovered").join(p.file_name().unwrap_or_default()),
                    deleted_at: String::new(),
                    source: "macOS Trash".to_string(),
                    path: p,
                });
            }
            return out;
        }
    }
    Vec::new()
}

/// Linux Trash dir scan: `files/` + `info/*.trashinfo`.
pub fn scan_trash_in(trash_root: &Path) -> Vec<DeletedItem> {
    let files_dir = trash_root.join("files");
    let info_dir = trash_root.join("info");
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(&files_dir) else { return out };
    for entry in rd.flatten() {
        let path = entry.path();
        let info_path = info_dir.join(format!(
            "{}.trashinfo",
            path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
        ));
        let (original, deleted) = fs::read_to_string(&info_path)
            .ok()
            .and_then(|text| parse_trashinfo(&text))
            .unwrap_or_default();
        out.push(DeletedItem {
            size: file_size(&path),
            original_path: if original.is_empty() { path.clone() } else { PathBuf::from(original) },
            deleted_at: deleted,
            source: "Trash (Freedesktop)".to_string(),
            path,
        });
    }
    out.sort_by_key(|i| std::cmp::Reverse(i.size));
    out
}

/// Parse a `.trashinfo` file -> (original path percent-decoded, deletion date).
pub fn parse_trashinfo(text: &str) -> Option<(String, String)> {
    let mut path = String::new();
    let mut date = String::new();
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("Path=") {
            path = percent_decode(v.trim());
        } else if let Some(v) = line.strip_prefix("DeletionDate=") {
            date = v.trim().to_string();
        }
    }
    if path.is_empty() {
        None
    } else {
        Some((path, date))
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Windows Recycle Bin dir (`C:\$Recycle.Bin`) scan.
pub fn scan_recycle_bin_in(root: &Path) -> Vec<DeletedItem> {
    let mut out = Vec::new();
    let Ok(sids) = fs::read_dir(root) else { return out };
    for sid in sids.flatten() {
        if !sid.path().is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(sid.path()) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("$I") {
                continue;
            }
            let data_name = format!("$R{}", &name[2..]);
            let data_path = sid.path().join(&data_name);
            let (size, original, deleted_at) = fs::read(entry.path())
                .ok()
                .and_then(|b| parse_recycle_info(&b))
                .map(|(s, p, d)| (s, PathBuf::from(p), d))
                .unwrap_or_else(|| (0, entry.path().clone(), String::new()));
            let item_path = if data_path.exists() { data_path } else { entry.path() };
            out.push(DeletedItem {
                size: if size > 0 { size } else { file_size(&item_path) },
                original_path: original,
                deleted_at,
                source: "Windows Recycle Bin".to_string(),
                path: item_path,
            });
        }
    }
    out.sort_by_key(|i| std::cmp::Reverse(i.size));
    out
}

/// Parse a `$I` file: version(8) size(8) FILETIME(8) path-UTF16LE-NUL...
pub fn parse_recycle_info(bytes: &[u8]) -> Option<(u64, String, String)> {
    if bytes.len() < 24 {
        return None;
    }
    let u64le = |off: usize| -> u64 {
        u64::from_le_bytes(bytes[off..off + 8].try_into().unwrap_or([0; 8]))
    };
    let size = u64le(8);
    let filetime = u64le(16);
    let mut units: Vec<u16> = Vec::new();
    let mut i = 24;
    while i + 1 < bytes.len() {
        let u = u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        if u == 0 {
            break;
        }
        units.push(u);
        i += 2;
    }
    let path = String::from_utf16_lossy(&units);
    // FILETIME (100ns ticks since 1601) -> unix seconds
    let unix_secs = (filetime / 10_000_000).saturating_sub(11_644_473_600);
    let deleted_at = chrono::DateTime::from_timestamp(unix_secs as i64, 0)
        .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default();
    Some((size, path, deleted_at))
}

/// Restore items to their original paths (never overwriting: a
/// `.restored-N` suffix is added when the target already exists).
pub fn restore_items(items: &[DeletedItem], dry_run: bool, dest_override: Option<&Path>) -> CleanReport {
    let mut rep = CleanReport::new(dry_run, items.len());
    for item in items {
        if is_dangerous_path(&item.path) {
            rep.failed.push(format!("refusing to restore dangerous path: {}", item.path.display()));
            continue;
        }
        let mut dest = dest_override
            .map(|d| d.join(item.path.file_name().unwrap_or_default()))
            .unwrap_or_else(|| item.original_path.clone());
        if dest.exists() {
            let mut n = 1;
            loop {
                let cand = PathBuf::from(format!("{}.restored-{}", dest.display(), n));
                if !cand.exists() {
                    dest = cand;
                    break;
                }
                n += 1;
            }
        }
        if dry_run {
            rep.deleted += 1;
            rep.freed_bytes += item.size;
            continue;
        }
        if let Some(parent) = dest.parent() {
            let _ = fs::create_dir_all(parent);
        }
        match fs::rename(&item.path, &dest) {
            Ok(()) => {
                rep.deleted += 1;
                rep.freed_bytes += item.size;
                // clean up stale Linux .trashinfo for this file
                if let Some(info_dir) = item.path.parent().and_then(|p| p.parent()) {
                    let info = info_dir.join("info").join(format!(
                        "{}.trashinfo",
                        item.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
                    ));
                    let _ = fs::remove_file(info);
                }
            }
            Err(e) => rep.failed.push(format!("{}: {}", item.path.display(), e)),
        }
    }
    rep
}

/// Permanently delete trashed items (and their Linux `.trashinfo`).
pub fn permanently_delete(items: &[DeletedItem], dry_run: bool) -> CleanReport {
    let paths: Vec<PathBuf> = items.iter().map(|i| i.path.clone()).collect();
    let rep = delete_files(&paths, dry_run);
    if !dry_run {
        for item in items {
            if let Some(info_dir) = item.path.parent().and_then(|p| p.parent()) {
                let info = info_dir.join("info").join(format!(
                    "{}.trashinfo",
                    item.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
                ));
                let _ = fs::remove_file(info);
            }
            // also remove the $I metadata twin on Windows
            if let Some(fname) = item.path.file_name().map(|n| n.to_string_lossy().to_string()) {
                if let Some(rest) = fname.strip_prefix("$R") {
                    if let Some(parent) = item.path.parent() {
                        let _ = fs::remove_file(parent.join(format!("$I{}", rest)));
                    }
                }
            }
        }
    }
    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_trashinfo_with_percent_encoding() {
        let text = "[Trash Info]\nPath=/home/user/My%20Documents/report%20final.txt\nDeletionDate=2026-01-02T03:04:05\n";
        let (path, date) = parse_trashinfo(text).unwrap();
        assert_eq!(path, "/home/user/My Documents/report final.txt");
        assert_eq!(date, "2026-01-02T03:04:05");
    }

    #[test]
    fn parses_recycle_info() {
        // FILETIME for 2024-01-01T00:00Z = (1704067200 + 11644473600) * 10^7
        let filetime: u64 = (1_704_067_200u64 + 11_644_473_600) * 10_000_000;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&2u64.to_le_bytes()); // version
        bytes.extend_from_slice(&12345u64.to_le_bytes()); // size
        bytes.extend_from_slice(&filetime.to_le_bytes());
        for u in r"C:\Users\test\file.txt".encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        bytes.extend_from_slice(&0u16.to_le_bytes());
        let (size, path, when) = parse_recycle_info(&bytes).unwrap();
        assert_eq!(size, 12345);
        assert_eq!(path, r"C:\Users\test\file.txt");
        assert_eq!(when, "2024-01-01 00:00");
    }
}
