//! Duplicate Files Finder (Glary: "Duplicate Files Finder").
//! Two-stage algorithm: group by size first (cheap), then SHA-256 only
//! same-size files — never hashes an entire drive blindly.

use crate::util::*;
use rayon::prelude::*;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct DuplicateGroup {
    pub size: u64,
    pub hash: String,
    pub files: Vec<PathBuf>,
    /// bytes recoverable by keeping one copy
    pub wasted_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct DuplicateReport {
    pub groups: Vec<DuplicateGroup>,
    pub total_files: usize,
    pub wasted_bytes: u64,
    pub scanned_files: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepStrategy {
    Newest,
    Oldest,
    ShortestPath,
}

pub fn hash_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn find_duplicates(roots: &[PathBuf], min_size: u64) -> DuplicateReport {
    // Stage 1: group by size (parallel walk)
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    let mut scanned = 0usize;
    for root in roots {
        let files = walk_files(root);
        scanned += files.len();
        for f in files {
            let size = file_size(&f);
            if size < min_size || size == 0 {
                continue;
            }
            by_size.entry(size).or_default().push(f);
        }
    }

    // Stage 2: hash only same-size candidates, in parallel
    let candidates: Vec<(u64, PathBuf)> = by_size
        .into_iter()
        .filter(|(_, v)| v.len() > 1)
        .flat_map(|(size, files)| files.into_iter().map(move |f| (size, f)))
        .collect();

    let hashed: Vec<(u64, String, PathBuf)> = candidates
        .par_iter()
        .filter_map(|(size, f)| hash_file(f).ok().map(|h| (*size, h, f.clone())))
        .collect();

    let mut by_hash: HashMap<(u64, String), Vec<PathBuf>> = HashMap::new();
    for (size, hash, path) in hashed {
        by_hash.entry((size, hash)).or_default().push(path);
    }

    let mut groups: Vec<DuplicateGroup> = by_hash
        .into_iter()
        .filter(|(_, files)| files.len() > 1)
        .map(|((size, hash), mut files)| {
            files.sort();
            DuplicateGroup {
                wasted_bytes: size * (files.len() as u64 - 1),
                size,
                hash,
                files,
            }
        })
        .collect();
    groups.sort_by_key(|g| std::cmp::Reverse(g.wasted_bytes));

    let wasted = groups.iter().map(|g| g.wasted_bytes).sum();
    let total_files: usize = groups.iter().map(|g| g.files.len()).sum();
    DuplicateReport {
        groups,
        total_files,
        wasted_bytes: wasted,
        scanned_files: scanned,
    }
}

/// Pick the keeper file of a group under a strategy.
pub fn keeper<'a>(group: &'a DuplicateGroup, strategy: KeepStrategy) -> &'a PathBuf {
    match strategy {
        KeepStrategy::ShortestPath => group
            .files
            .iter()
            .min_by_key(|p| p.components().count())
            .expect("non-empty group"),
        KeepStrategy::Newest | KeepStrategy::Oldest => {
            let time_of = |p: &PathBuf| {
                std::fs::metadata(p)
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
            };
            if strategy == KeepStrategy::Newest {
                group.files.iter().max_by_key(|p| time_of(p)).expect("non-empty")
            } else {
                group.files.iter().min_by_key(|p| time_of(p)).expect("non-empty")
            }
        }
    }
}

pub fn clean_duplicates(
    report: &DuplicateReport,
    strategy: KeepStrategy,
    dry_run: bool,
) -> CleanReport {
    let mut to_delete: Vec<PathBuf> = Vec::new();
    for group in &report.groups {
        let keep = keeper(group, strategy);
        for f in &group.files {
            if f != keep {
                to_delete.push(f.clone());
            }
        }
    }
    delete_files(&to_delete, dry_run)
}
