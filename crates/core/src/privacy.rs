//! Tracks Eraser (Glary: "Tracks Eraser").
//! Finds browser/system activity traces. Cache-type traces are erasable;
//! history stores are only touched when the user explicitly opts in
//! (`--include-history`), mirroring the original's per-trace checkboxes.

use crate::util::*;
use directories::BaseDirs;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize)]
pub struct PrivacyHit {
    pub path: PathBuf,
    pub size: u64,
    pub category: String,
    pub browser_or_source: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct PrivacyReport {
    pub hits: Vec<PrivacyHit>,
    pub total_bytes: u64,
    pub by_category: BTreeMap<String, (usize, u64)>,
}

fn is_history(path: &std::path::Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    name == "history"
        || name == "places.sqlite"
        || name == "history.sqlite"
        || name.starts_with("history")
}

/// (source label, root, category)
fn trace_roots() -> Vec<(String, PathBuf, String)> {
    let mut roots = Vec::new();
    let mut push = |src: &str, root: PathBuf, cat: &str| {
        if root.exists() {
            roots.push((src.to_string(), root, cat.to_string()));
        }
    };
    let Some(base) = BaseDirs::new() else {
        return roots;
    };
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let home = base.home_dir().to_path_buf();
    #[cfg(not(windows))]
    let cache = base.cache_dir().to_path_buf();
    #[cfg(target_os = "linux")]
    let config = base.config_dir().to_path_buf();

    #[cfg(target_os = "linux")]
    {
        push("Firefox", home.join(".mozilla/firefox"), "Browser Data");
        push("Firefox Cache", cache.join("mozilla/firefox"), "Browser Cache");
        push("Chromium", config.join("chromium"), "Browser Data");
        push("Chrome", config.join("google-chrome"), "Browser Data");
        push("Chrome Cache", cache.join("google-chrome"), "Browser Cache");
        push("Thumbnails", cache.join("thumbnails"), "Thumbnails");
        push("Recent Documents", home.join(".local/share/recently-used.xbel"), "Recent Documents");
        push("bash history", home.join(".bash_history"), "Shell History");
        push("zsh history", home.join(".zsh_history"), "Shell History");
    }
    #[cfg(target_os = "macos")]
    {
        let lib = home.join("Library");
        push("Safari", lib.join("Safari"), "Browser Data");
        push("Chrome", lib.join("Application Support/Google/Chrome"), "Browser Data");
        push("Firefox", lib.join("Application Support/Firefox"), "Browser Data");
        push("Thumbnails", cache.join("com.apple.quicklook.satellite"), "Thumbnails");
    }
    #[cfg(windows)]
    {
        // directories 5.x: cache_dir()/config_dir() return &Path.
        let local = base.cache_dir().to_path_buf(); // %LOCALAPPDATA%
        let roaming = base.config_dir().to_path_buf(); // %APPDATA%
        push("Chrome", local.join("Google/Chrome/User Data"), "Browser Data");
        push("Edge", local.join("Microsoft/Edge/User Data"), "Browser Data");
        push(
            "Brave",
            local.join("BraveSoftware/Brave-Browser/User Data"),
            "Browser Data",
        );
        push(
            "Firefox",
            roaming.join("Mozilla/Firefox/Profiles"),
            "Browser Data",
        );
        push(
            "Thumbnails",
            local.join("Microsoft/Windows/Explorer"),
            "Thumbnails",
        );
        push("Recent", roaming_dir_helper(&local), "Recent Documents");
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        push("Other", cache, "Browser Cache");
    }
    roots
}

#[cfg(windows)]
fn roaming_dir_helper(localappdata: &std::path::Path) -> std::path::PathBuf {
    // %LOCALAPPDATA% is ...\AppData\Local ; Recent lives in ...\AppData\Roaming\Microsoft\Windows\Recent
    localappdata
        .parent()
        .map(|p| p.join("Roaming/Microsoft/Windows/Recent"))
        .unwrap_or_else(|| localappdata.join("Microsoft/Windows/Recent"))
}

pub fn scan_privacy() -> PrivacyReport {
    let mut hits = Vec::new();
    for (source, root, category) in trace_roots() {
        if root.is_file() {
            if is_history_category(&category) || root.is_file() {
                hits.push(PrivacyHit {
                    path: root.clone(),
                    size: file_size(&root),
                    category: category_for_file(&root, &category),
                    browser_or_source: source.clone(),
                });
            }
            continue;
        }
        for path in walk_files(&root) {
            hits.push(PrivacyHit {
                size: file_size(&path),
                category: category_for_file(&path, &category),
                path,
                browser_or_source: source.clone(),
            });
        }
    }
    hits.sort_by_key(|h| std::cmp::Reverse(h.size));
    let mut by_category: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    let mut total = 0u64;
    for h in &hits {
        total += h.size;
        let e = by_category.entry(format!("{} ({})", h.category, h.browser_or_source)).or_default();
        e.0 += 1;
        e.1 += h.size;
    }
    PrivacyReport {
        hits,
        total_bytes: total,
        by_category,
    }
}

fn is_history_category(c: &str) -> bool {
    c.contains("Hist")
}

fn category_for_file(path: &std::path::Path, base: &str) -> String {
    if is_history(path) {
        "Browser History".to_string()
    } else if base == "Shell History" {
        "Shell History".to_string()
    } else {
        base.to_string()
    }
}

/// Erase traces. History files are preserved unless `include_history`.
pub fn erase_privacy(report: &PrivacyReport, dry_run: bool, include_history: bool) -> CleanReport {
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut skipped = 0usize;
    for hit in &report.hits {
        let hist = hit.category.contains("History");
        if hist && !include_history {
            skipped += 1;
            continue;
        }
        paths.push(hit.path.clone());
    }
    let mut rep = delete_files(&paths, dry_run);
    if skipped > 0 {
        rep.failed.push(format!(
            "{} history item(s) skipped (pass --include-history to erase them)",
            skipped
        ));
    }
    rep
}
