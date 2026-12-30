//! File Shredder (Glary: "File Shredder").
//! Overwrites file contents (pattern passes + a random pass), renames to
//! a random name, then unlinks. Honest limitation, documented in the
//! README: on SSDs with wear-levelling and copy-on-write filesystems,
//! overwriting in place cannot guarantee every physical copy is gone.

use crate::util::*;
use anyhow::{anyhow, Context, Result};
use serde::Serialize;
use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct ShredReport {
    pub files_shredded: usize,
    pub total_bytes: u64,
    pub passes: u32,
    pub paths: Vec<PathBuf>,
}

pub fn shred_path(path: &Path, passes: u32) -> Result<ShredReport> {
    if is_dangerous_path(path) {
        return Err(anyhow!("refusing to shred dangerous path: {}", path.display()));
    }
    if !path.exists() && !path.is_symlink() {
        return Err(anyhow!("path does not exist: {}", path.display()));
    }
    let passes = passes.max(1);
    let mut report = ShredReport {
        files_shredded: 0,
        total_bytes: 0,
        passes,
        paths: Vec::new(),
    };

    if path.is_file() || path.is_symlink() {
        let size = file_size(path); // record BEFORE overwriting/unlinking
        shred_file(path, passes)?;
        report.files_shredded += 1;
        report.total_bytes = size;
        report.paths.push(path.to_path_buf());
        return Ok(report);
    }

    // directory: shred every file inside, then remove the tree
    let files = walk_files(path);
    let mut total = 0u64;
    for f in &files {
        total += file_size(f);
        shred_file(f, passes)?;
        report.files_shredded += 1;
        report.paths.push(f.clone());
    }
    report.total_bytes = total;
    remove_tree(path)?;
    Ok(report)
}

fn shred_file(path: &Path, passes: u32) -> Result<()> {
    if path.is_symlink() {
        // Remove the link itself; never follow it into target data.
        fs::remove_file(path)?;
        return Ok(());
    }
    let len = file_size(path);
    let mut file = OpenOptions::new()
        .write(true)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))?;
    let mut rng = SimpleRng::new();
    let mut buf = vec![0u8; 64 * 1024];

    for pass in 0..passes {
        file.seek(SeekFrom::Start(0))?;
        let is_last = pass + 1 == passes;
        let pattern_byte = match pass % 3 {
            0 => 0x00u8,
            1 => 0xFFu8,
            _ => 0xAAu8,
        };
        let mut remaining = len;
        while remaining > 0 {
            let n = std::cmp::min(remaining, buf.len() as u64) as usize;
            if is_last {
                rng.fill_bytes(&mut buf[..n]);
            } else {
                buf[..n].fill(pattern_byte);
            }
            file.write_all(&buf[..n])?;
            remaining -= n as u64;
        }
        file.flush()?;
        file.sync_all()?;
    }
    drop(file);

    // Random rename so the original filename does not linger in the
    // directory entry, then unlink.
    let mut name_rng = SimpleRng::new();
    let rand_name = format!(".shred-{:016x}.tmp", name_rng.next_u64());
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let renamed = parent.join(rand_name);
    fs::rename(path, &renamed).with_context(|| format!("renaming {}", path.display()))?;
    fs::remove_file(&renamed)?;
    // Best effort: sync the directory so the unlink is durable.
    #[cfg(unix)]
    {
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }
    Ok(())
}

fn remove_tree(dir: &Path) -> Result<()> {
    // deepest first
    let mut dirs = Vec::new();
    for entry in walkdir::WalkDir::new(dir).into_iter().flatten() {
        if entry.file_type().is_dir() {
            dirs.push(entry.into_path());
        }
    }
    dirs.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for d in dirs {
        fs::remove_dir(&d)?;
    }
    Ok(())
}
