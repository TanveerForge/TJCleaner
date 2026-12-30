//! Disk Cleaner / Temporary Files Cleaner (Glary: "Disk Cleaner").
//! Scans well-known temp/cache/log/trash locations only, categorised,
//! always dry-run first. Mirrors the safety model of the original:
//! scan -> review -> clean.

use crate::util::*;
use directories::BaseDirs;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct JunkHit {
    pub path: PathBuf,
    pub size: u64,
    pub category: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct JunkReport {
    pub hits: Vec<JunkHit>,
    pub total_bytes: u64,
    pub total_items: usize,
    /// category -> (count, bytes)
    pub by_category: BTreeMap<String, (usize, u64)>,
    pub scanned_roots: Vec<PathBuf>,
}

impl JunkReport {
    fn finish(mut self) -> Self {
        self.hits.sort_by_key(|h| std::cmp::Reverse(h.size));
        self.total_items = self.hits.len();
        self.total_bytes = self.hits.iter().map(|h| h.size).sum();
        let mut map: BTreeMap<String, (usize, u64)> = BTreeMap::new();
        for h in &self.hits {
            let e = map.entry(h.category.clone()).or_default();
            e.0 += 1;
            e.1 += h.size;
        }
        self.by_category = map;
        self
    }
}

/// (category, root, reason) rules — the clean-room equivalent of the
/// original's internal junk-path database.
pub fn default_rules() -> Vec<(String, PathBuf, String)> {
    let mut rules: Vec<(String, PathBuf, String)> = Vec::new();
    let mut push = |cat: &str, path: PathBuf, why: &str| {
        if path.exists() {
            rules.push((cat.to_string(), path, why.to_string()));
        }
    };

    if let Some(base) = BaseDirs::new() {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let home = base.home_dir().to_path_buf();
        #[cfg(not(windows))]
        let cache = base.cache_dir().to_path_buf();

        #[cfg(target_os = "linux")]
        {
            push("User Cache", cache.clone(), "application cache");
            push("Thumbnails", cache.join("thumbnails"), "thumbnail cache");
            push("Trash", home.join(".local/share/Trash/files"), "trash contents");
            push("Temporary Files", std::env::temp_dir(), "system temp directory");
            // NOTE: /var/log intentionally excluded — non-root users cannot
            // delete system logs, so scanning them only creates failures.
            push("Package Cache", home.join(".cache/pacman/pkg"), "package downloads");
        }
        #[cfg(target_os = "macos")]
        {
            push("User Cache", cache.clone(), "application cache");
            push("Temporary Files", std::env::temp_dir(), "system temp directory");
            push("Logs", home.join("Library/Logs"), "application logs");
        }
        #[cfg(windows)]
        {
            // Note: directories::BaseDirs::cache_dir() returns &Path
            // (Some whenever BaseDirs::new() succeeded) — %LOCALAPPDATA%.
            let local = base.cache_dir().to_path_buf();
            push("Temporary Files", local.join("Temp"), "per-user temp directory");
            push(
                "Thumbnails",
                local.join("Microsoft/Windows/Explorer"),
                "thumbnail cache (thumbcache_*.db)",
            );
            push(
                "Browser Cache (INetCache)",
                local.join("Microsoft/Windows/INetCache"),
                "Windows cache",
            );
            push("Crash Dumps", local.join("CrashDumps"), "application crash dumps");
            push("Temporary Files", std::env::temp_dir(), "system temp directory");
            push("Windows Temp", PathBuf::from(r"C:\Windows\Temp"), "Windows temp directory");
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            push("User Cache", cache, "application cache");
            push("Temporary Files", std::env::temp_dir(), "temp directory");
        }
    }
    rules
}

/// Scan the default junk locations. `min_age_days` skips very recent files.
pub fn scan_junk(min_age_days: u64) -> JunkReport {
    let rules = default_rules();
    let roots: Vec<PathBuf> = rules.iter().map(|r| r.1.clone()).collect();
    let mut hits = Vec::new();
    for (category, root, reason) in &rules {
        hits.extend(scan_root(root, category, reason, min_age_days));
    }
    JunkReport {
        hits,
        scanned_roots: roots,
        ..Default::default()
    }
    .finish()
}

/// Scan caller-supplied roots (used by tests and `--root` CLI flag).
pub fn scan_junk_in(roots: &[PathBuf], category: &str, min_age_days: u64) -> JunkReport {
    let mut hits = Vec::new();
    for root in roots {
        hits.extend(scan_root(root, category, "caller-supplied root", min_age_days));
    }
    JunkReport {
        hits,
        scanned_roots: roots.to_vec(),
        ..Default::default()
    }
    .finish()
}

fn scan_root(root: &Path, category: &str, reason: &str, min_age_days: u64) -> Vec<JunkHit> {
    let mut hits = Vec::new();
    for path in walk_files(root) {
        if is_dangerous_path(&path) {
            continue;
        }
        // Windows thumbnail DB files live in Explorer dir alongside real
        // files — for that one category, only take thumbcache/iconcache.
        if category == "Thumbnails" && path.parent().is_some() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            #[cfg(windows)]
            if !(name.starts_with("thumbcache") || name.starts_with("iconcache")) {
                continue;
            }
            let _ = &name;
        }
        if let Some(age) = age_days(&path) {
            if age < min_age_days {
                continue;
            }
        }
        hits.push(JunkHit {
            size: file_size(&path),
            path,
            category: category.to_string(),
            reason: reason.to_string(),
        });
    }
    hits
}

/// Clean a junk report. Dry-run (default in CLI unless `--yes`) only counts.
pub fn clean_junk(report: &JunkReport, dry_run: bool) -> CleanReport {
    let paths: Vec<PathBuf> = report.hits.iter().map(|h| h.path.clone()).collect();
    let mut rep = delete_files(&paths, dry_run);
    if !dry_run {
        for root in &report.scanned_roots {
            prune_empty_dirs(root);
        }
    }
    rep.items_considered = paths.len();
    rep
}
