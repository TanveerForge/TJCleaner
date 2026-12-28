//! Files & Folders tools (Glary: "Disk Space Analyzer", "Large Files Finder",
//! "Empty Folders Finder", "Disk Repair").

#[cfg(not(windows))]
use crate::system_info::run_capture;
use crate::util::*;
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct DirSize {
    pub path: PathBuf,
    pub size_bytes: u64,
    pub file_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct LargeFile {
    pub path: PathBuf,
    pub size: u64,
}

/// Disk Space Analyzer: size of each immediate subfolder of `root`.
pub fn analyze_disk(root: &Path, top_n: usize) -> Vec<DirSize> {
    let mut map: HashMap<PathBuf, (u64, usize)> = HashMap::new();
    let mut root_files_size = 0u64;
    let mut root_files_count = 0usize;

    for path in walk_files(root) {
        let size = file_size(&path);
        let rel = path.strip_prefix(root).unwrap_or(&path);
        let first = rel.components().next().map(|c| c.as_os_str().to_string_lossy().to_string());
        let rest_len = rel.components().count();
        match first {
            Some(name) if rest_len > 1 => {
                let e = map.entry(root.join(name)).or_default();
                e.0 += size;
                e.1 += 1;
            }
            _ => {
                root_files_size += size;
                root_files_count += 1;
            }
        }
    }
    if root_files_count > 0 {
        map.insert(root.to_path_buf(), (root_files_size, root_files_count));
    }
    let mut out: Vec<DirSize> = map
        .into_iter()
        .map(|(path, (size_bytes, file_count))| DirSize {
            path,
            size_bytes,
            file_count,
        })
        .collect();
    out.sort_by_key(|d| std::cmp::Reverse(d.size_bytes));
    out.truncate(top_n);
    out
}

/// Large Files Finder.
pub fn find_large_files(root: &Path, min_bytes: u64, top_n: usize) -> Vec<LargeFile> {
    let mut out: Vec<LargeFile> = walk_files(root)
        .into_iter()
        .map(|p| LargeFile {
            size: file_size(&p),
            path: p,
        })
        .filter(|f| f.size >= min_bytes)
        .collect();
    out.sort_by_key(|f| std::cmp::Reverse(f.size));
    out.truncate(top_n);
    out
}

/// Empty Folders Finder: returns maximal directories containing no files
/// anywhere beneath them.
pub fn find_empty_folders(root: &Path) -> Vec<PathBuf> {
    fn contains_file(dir: &Path) -> bool {
        let Ok(rd) = fs::read_dir(dir) else { return false };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_file() || p.is_symlink() {
                return true;
            }
            if p.is_dir() && contains_file(&p) {
                return true;
            }
        }
        false
    }
    fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() && !p.is_symlink() {
                if contains_file(&p) {
                    collect(&p, out);
                } else {
                    out.push(p); // maximal: don't descend further
                }
            }
        }
    }
    let mut out = Vec::new();
    if root.is_dir() {
        collect(root, &mut out);
    }
    out.sort();
    out
}

pub fn clean_empty_folders(folders: &[PathBuf], dry_run: bool) -> CleanReport {
    let mut rep = CleanReport::new(dry_run, folders.len());
    // deepest first so parents can then become empty
    let mut sorted: Vec<&PathBuf> = folders.iter().collect();
    sorted.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for dir in sorted {
        if is_dangerous_path(dir) {
            rep.failed.push(format!("refusing: {}", dir.display()));
            continue;
        }
        if dry_run {
            rep.deleted += 1;
            continue;
        }
        // recursive empty removal: files count none by construction, but
        // re-check with remove_dir_all only if truly no files remain.
        match remove_empty_tree(dir) {
            Ok(()) => rep.deleted += 1,
            Err(e) => rep.failed.push(format!("{}: {}", dir.display(), e)),
        }
    }
    rep
}

fn remove_empty_tree(dir: &Path) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)?.flatten() {
        let p = entry.path();
        if p.is_dir() && !p.is_symlink() {
            remove_empty_tree(&p)?;
        } else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Other,
                "folder is not empty",
            ));
        }
    }
    fs::remove_dir(dir)
}

#[derive(Debug, Clone, Serialize)]
pub struct DiskReport {
    pub path: PathBuf,
    pub exists: bool,
    pub total_bytes: Option<u64>,
    pub free_bytes: Option<u64>,
    pub used_bytes: Option<u64>,
    pub scanned_files: usize,
    pub unreadable_entries: usize,
    pub zero_byte_files: usize,
    pub notes: Vec<String>,
}

/// "Disk Repair" health check. A clean-room utility must not pretend to
/// run a filesystem repair itself — it reports what the OS tools
/// (chkdsk / fsck) should be invoked for, plus walk-level anomalies.
pub fn check_disk(path: &Path) -> DiskReport {
    let mut notes = Vec::new();
    let exists = path.exists();
    if !exists {
        notes.push("path does not exist".to_string());
    }
    let (total, free) = free_space(path);
    let used = match (total, free) {
        (Some(t), Some(f)) => Some(t.saturating_sub(f)),
        _ => None,
    };

    let mut scanned = 0usize;
    let mut unreadable = 0usize;
    let mut zero = 0usize;
    if exists {
        for entry in walkdir::WalkDir::new(path).follow_links(false) {
            match entry {
                Ok(e) if e.file_type().is_file() => {
                    scanned += 1;
                    if e.metadata().map(|m| m.len()).unwrap_or(1) == 0 {
                        zero += 1;
                    }
                }
                Err(_) => unreadable += 1,
                _ => {}
            }
        }
    }
    #[cfg(windows)]
    notes.push("Run `chkdsk C: /scan` (admin) for a full filesystem check.".to_string());
    #[cfg(target_os = "linux")]
    notes.push("Run `sudo fsck -n <device>` / `sudo smartctl -H <device>` for a full check.".to_string());
    #[cfg(target_os = "macos")]
    notes.push("Run Disk Utility > First Aid for a full check.".to_string());

    DiskReport {
        path: path.to_path_buf(),
        exists,
        total_bytes: total,
        free_bytes: free,
        used_bytes: used,
        scanned_files: scanned,
        unreadable_entries: unreadable,
        zero_byte_files: zero,
        notes,
    }
}

fn free_space(path: &Path) -> (Option<u64>, Option<u64>) {
    #[cfg(target_os = "windows")]
    {
        return windows_free_space(path);
    }
    #[cfg(not(target_os = "windows"))]
    {
        // `df -k <path>` -> Filesystem 1K-blocks Used Available ...
        let target = if path.exists() { path } else { Path::new(".") };
        if let Some(out) = run_capture("df", &["-k", &target.to_string_lossy()]) {
            for line in out.lines().skip(1) {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() >= 4 {
                    let total: u64 = cols[1].parse().map(|k: u64| k * 1024).unwrap_or(0);
                    let free: u64 = cols[3].parse().map(|k: u64| k * 1024).unwrap_or(0);
                    return (Some(total), Some(free));
                }
            }
        }
        (None, None)
    }
}

#[cfg(windows)]
fn windows_free_space(path: &Path) -> (Option<u64>, Option<u64>) {
    use std::os::windows::ffi::OsStrExt;
    extern "system" {
        fn GetDiskFreeSpaceExW(
            directory_name: *const u16,
            free_bytes_available: *mut u64,
            total_bytes: *mut u64,
            total_free_bytes: *mut u64,
        ) -> i32;
    }
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    let (mut avail, mut total, mut total_free) = (0u64, 0u64, 0u64);
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut avail,
            &mut total,
            &mut total_free,
        )
    };
    if ok == 0 {
        (None, None)
    } else {
        (Some(total), Some(avail))
    }
}
