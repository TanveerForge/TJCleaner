//! Shortcuts Fixer (Glary: "Shortcuts Fixer").
//! Finds broken shortcuts: dead `.desktop` Exec references and broken
//! symlinks on Linux; zero-byte/corrupt `.lnk` and dead `.url` targets on
//! Windows (full .lnk target parsing needs COM — documented limitation).

use crate::util::*;
use directories::BaseDirs;
use serde::Serialize;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize)]
pub struct ShortcutIssue {
    pub path: PathBuf,
    pub target: String,
    pub problem: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ShortcutReport {
    pub issues: Vec<ShortcutIssue>,
    pub scanned_roots: Vec<PathBuf>,
}

pub fn default_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let Some(base) = BaseDirs::new() else { return roots };
    let home = base.home_dir();
    #[cfg(target_os = "linux")]
    {
        roots.push(home.join("Desktop"));
        roots.push(home.join(".local/share/applications"));
        roots.push(PathBuf::from("/usr/share/applications"));
    }
    #[cfg(target_os = "macos")]
    {
        roots.push(home.join("Desktop"));
        roots.push(home.join("Applications"));
        roots.push(PathBuf::from("/Applications"));
    }
    #[cfg(windows)]
    {
        roots.push(home.join("Desktop"));
        roots.push(home.join(r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs"));
        roots.push(PathBuf::from(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs"));
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        roots.push(home.join("Desktop"));
    }
    roots.retain(|p| p.exists());
    roots
}

pub fn scan_shortcuts_in(roots: &[PathBuf]) -> ShortcutReport {
    let mut issues = Vec::new();
    for root in roots {
        // broken symlinks anywhere under the root
        for entry in walkdir::WalkDir::new(root).follow_links(false).into_iter().flatten() {
            let path = entry.path().to_path_buf();
            let is_link = entry.file_type().is_symlink();
            if is_link && !path.exists() {
                let target = fs::read_link(&path)
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                issues.push(ShortcutIssue {
                    path: path.clone(),
                    target,
                    problem: "Broken symbolic link".to_string(),
                });
                continue;
            }
            let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase());
            match ext.as_deref() {
                Some("desktop") => {
                    let fields = parse_desktop_file(&path);
                    if let Some(exec) = fields.get("Exec") {
                        let exe = extract_executable(exec);
                        if !exe.is_empty() && !program_exists(&exe) {
                            issues.push(ShortcutIssue {
                                path: path.clone(),
                                target: exe,
                                problem: "Shortcut points to a missing program".to_string(),
                            });
                        }
                    }
                }
                Some("lnk") => {
                    // Windows-only artefacts; on other platforms just
                    // flag zero-byte files (clearly corrupt).
                    if file_size(&path) == 0 {
                        issues.push(ShortcutIssue {
                            path: path.clone(),
                            target: String::new(),
                            problem: "Empty/corrupt .lnk shortcut".to_string(),
                        });
                    }
                }
                Some("url") => {
                    if let Ok(text) = fs::read_to_string(&path) {
                        for line in text.lines() {
                            if let Some(u) = line.strip_prefix("URL=") {
                                if u.trim().is_empty() {
                                    issues.push(ShortcutIssue {
                                        path: path.clone(),
                                        target: u.trim().to_string(),
                                        problem: "Shortcut has an empty URL".to_string(),
                                    });
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    issues.sort_by(|a, b| a.path.cmp(&b.path));
    ShortcutReport {
        issues,
        scanned_roots: roots.to_vec(),
    }
}

pub fn scan_shortcuts() -> ShortcutReport {
    scan_shortcuts_in(&default_roots())
}

/// Remove (or dry-run) the broken shortcuts.
pub fn clean_shortcuts(report: &ShortcutReport, dry_run: bool) -> CleanReport {
    let paths: Vec<PathBuf> = report.issues.iter().map(|i| i.path.clone()).collect();
    delete_files(&paths, dry_run)
}
