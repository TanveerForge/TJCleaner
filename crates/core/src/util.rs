//! Shared helpers: byte formatting, walking, .desktop parsing, safe deletion.

use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use walkdir::WalkDir;

/// Human-readable byte size, e.g. `1.78 GB`.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut size = bytes as f64;
    let mut unit = 0usize;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} B", bytes)
    } else {
        format!("{:.2} {}", size, UNITS[unit])
    }
}

/// All regular files under `root` (does not follow symlinks into directories).
pub fn walk_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if root.is_file() {
        out.push(root.to_path_buf());
        return out;
    }
    for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
        if entry.file_type().is_file() {
            out.push(entry.into_path());
        }
    }
    out
}

pub fn file_size(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

/// Age of a file in whole days, `None` if unknown / in the future.
pub fn age_days(path: &Path) -> Option<u64> {
    let modified: SystemTime = fs::metadata(path).ok()?.modified().ok()?;
    match SystemTime::now().duration_since(modified) {
        Ok(d) => Some(d.as_secs() / 86_400),
        Err(_) => None,
    }
}

/// Outcome of a clean/delete operation across every module.
#[derive(Debug, Clone, Serialize, Default)]
pub struct CleanReport {
    pub dry_run: bool,
    pub items_considered: usize,
    pub deleted: usize,
    pub freed_bytes: u64,
    pub failed: Vec<String>,
}

impl CleanReport {
    pub fn new(dry_run: bool, items_considered: usize) -> Self {
        Self {
            dry_run,
            items_considered,
            ..Default::default()
        }
    }
    pub fn add_freed(&mut self, bytes: u64) {
        self.deleted += 1;
        self.freed_bytes += bytes;
    }
}

/// Delete files (or honour dry-run). Returns a combined report.
/// Refuses to delete filesystem roots and bare home directories.
pub fn delete_files(paths: &[PathBuf], dry_run: bool) -> CleanReport {
    let mut report = CleanReport::new(dry_run, paths.len());
    for path in paths {
        if is_dangerous_path(path) {
            report
                .failed
                .push(format!("refusing to delete dangerous path: {}", path.display()));
            continue;
        }
        let size = file_size(path);
        if dry_run {
            report.add_freed(size);
            continue;
        }
        match fs::remove_file(path) {
            Ok(()) => report.add_freed(size),
            Err(e) => report.failed.push(format!("{}: {}", path.display(), e)),
        }
    }
    report
}

/// Best-effort removal of now-empty subdirectories under `root` (depth-first).
pub fn prune_empty_dirs(root: &Path) {
    let mut dirs: Vec<PathBuf> = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_dir())
        .map(|e| e.into_path())
        .collect();
    dirs.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for dir in dirs {
        if dir == root || is_dangerous_path(&dir) {
            continue;
        }
        let _ = fs::remove_dir(&dir); // only succeeds when empty
    }
}

pub fn is_dangerous_path(path: &Path) -> bool {
    let comps: Vec<_> = path.components().collect();
    if comps.len() <= 1 {
        return true; // "/" , "C:\\"
    }
    if let Some(home) = home_dir() {
        if path == home {
            return true;
        }
    }
    false
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// Parse a freedesktop `.desktop` file (first `[Desktop Entry]` group only).
/// The same concept backs Startup Manager / Shortcuts Fixer / Uninstall
/// Manager on Linux, just as the Windows registry backs them on Windows.
pub fn parse_desktop_file(path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(text) = fs::read_to_string(path) else {
        return map;
    };
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line.eq_ignore_ascii_case("[Desktop Entry]");
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    map
}

/// Extract the executable token from a desktop `Exec=` value or a Windows
/// command line, handling quotes and a leading `env VAR=val` prefix.
pub fn extract_executable(command: &str) -> String {
    let command = command.trim();
    let mut tokens: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in command.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    // skip `env`, `nice -n N`, VAR=val assignments
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        if t == "env" || (t.contains('=') && !t.contains('/') && !t.contains('\\')) {
            i += 1;
            continue;
        }
        if t == "nice" {
            i += 1;
            if i < tokens.len() && tokens[i] == "-n" {
                i += 2;
            }
            continue;
        }
        break;
    }
    tokens.get(i).cloned().unwrap_or_default()
}

/// Does `program` (bare name or path) exist?
pub fn program_exists(program: &str) -> bool {
    let program = expand_env_vars(program);
    if program.is_empty() {
        return false;
    }
    let p = Path::new(&program);
    if program.contains('/') || program.contains('\\') {
        return p.exists();
    }
    // bare command name -> search PATH
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(&program);
        if cand.is_file() {
            return true;
        }
        #[cfg(windows)]
        for ext in ["exe", "bat", "cmd", "com"] {
            if dir.join(format!("{}.{}", program, ext)).is_file() {
                return true;
            }
        }
    }
    false
}

/// Minimal `%VAR%` (Windows) expansion; used for registry command lines.
pub fn expand_env_vars(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            let mut name = String::new();
            let mut closed = false;
            for c2 in chars.by_ref() {
                if c2 == '%' {
                    closed = true;
                    break;
                }
                name.push(c2);
            }
            if closed {
                if let Ok(v) = std::env::var(&name) {
                    out.push_str(&v);
                    continue;
                }
            }
            out.push('%');
            out.push_str(&name);
            if closed {
                out.push('%');
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Tiny xorshift64* PRNG — only used for shred overwrite patterns and
/// encryption salts (not cryptographic quality on its own; see shredder.rs).
pub struct SimpleRng(pub u64);

impl SimpleRng {
    pub fn new() -> Self {
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d: Duration| d.as_nanos() as u64)
            .unwrap_or(0x9E3779B97F4A7C15);
        let pid = std::process::id() as u64;
        let mut seed = nanos ^ pid.wrapping_mul(0x2545F4914F6CDD1D);
        if seed == 0 {
            seed = 0x9E3779B97F4A7C15;
        }
        Self(seed)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    pub fn fill_bytes(&mut self, buf: &mut [u8]) {
        for chunk in buf.chunks_mut(8) {
            let v = self.next_u64().to_be_bytes();
            chunk.copy_from_slice(&v[..chunk.len()]);
        }
    }
}
