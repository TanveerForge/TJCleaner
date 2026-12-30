//! 1-Click Maintenance (Glary: "1-Click Maintenance") — the headline
//! feature. One scan across junk files, registry issues, broken
//! shortcuts, privacy traces and startup load, producing a health
//! score; one repair pass that cleans everything it safely can.
//! Startup items are *reported*, never auto-disabled: deciding what
//! may not run at boot is the user's call.

use crate::junk::{clean_junk, scan_junk};
use crate::privacy::{erase_privacy, scan_privacy};
use crate::registry::{clean_registry, default_backup_path, scan_registry};
use crate::shortcuts::{clean_shortcuts, scan_shortcuts};
use crate::startup::list_startup;
use crate::util::CleanReport;
use anyhow::Result;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, Clone, Serialize)]
pub struct OneClickSection {
    pub name: String,
    pub items: usize,
    pub bytes: u64,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct OneClickReport {
    pub sections: Vec<OneClickSection>,
    pub total_items: usize,
    pub total_bytes: u64,
    pub enabled_startup_items: usize,
    /// 0..=100
    pub health_score: u8,
    pub grade: String,
    pub duration_ms: u128,
}

#[derive(Debug, Clone, Serialize)]
pub struct OneClickRepairReport {
    pub scan: OneClickReport,
    pub junk: CleanReport,
    pub registry: CleanReport,
    pub registry_backup_path: Option<PathBuf>,
    pub shortcuts: CleanReport,
    pub privacy: CleanReport,
    pub notes: Vec<String>,
}

fn grade(score: u8) -> &'static str {
    match score {
        90..=100 => "Excellent",
        75..=89 => "Good",
        50..=74 => "Fair",
        _ => "Poor",
    }
}

pub fn run_oneclick_scan() -> OneClickReport {
    let started = Instant::now();
    let mut sections = Vec::new();

    let junk = scan_junk(0);
    sections.push(OneClickSection {
        name: "Temporary / Junk files".to_string(),
        items: junk.total_items,
        bytes: junk.total_bytes,
        detail: format!("{} category(ies)", junk.by_category.len()),
    });

    let registry = scan_registry();
    sections.push(OneClickSection {
        name: "Registry issues".to_string(),
        items: registry.issues.len(),
        bytes: 0,
        detail: registry.issues.first().map(|i| i.problem.clone()).unwrap_or_else(|| "none found".into()),
    });

    let shortcuts = scan_shortcuts();
    sections.push(OneClickSection {
        name: "Broken shortcuts".to_string(),
        items: shortcuts.issues.len(),
        bytes: 0,
        detail: "dead targets / broken links".to_string(),
    });

    let privacy = scan_privacy();
    sections.push(OneClickSection {
        name: "Privacy traces".to_string(),
        items: privacy.hits.len(),
        bytes: privacy.total_bytes,
        detail: format!("{} source(s)", privacy.by_category.len()),
    });

    let startup = list_startup();
    let enabled_startup = startup.iter().filter(|i| i.enabled).count();
    sections.push(OneClickSection {
        name: "Startup items (enabled)".to_string(),
        items: enabled_startup,
        bytes: 0,
        detail: "review in Startup Manager before disabling".to_string(),
    });

    // Health score — documented, deliberately boring formula:
    //   junk     : -1 point per 50 MB, capped at 25 (500 MB = -10)
    //   registry : -0.2 per issue, capped at 20
    //   shortcuts: -0.5 per issue, capped at 15
    //   privacy  : -1 point per 100 MB, capped at 10
    //   startup  : -1 per enabled item beyond 5, capped at 15
    let mut score: f64 = 100.0;
    score -= ((junk.total_bytes as f64 / 50_000_000.0)).min(25.0);
    if junk.total_items > 50 {
        score -= 1.0; // sheer item count is clutter even when each file is tiny
    }
    score -= (registry.issues.len() as f64 * 0.2).min(20.0);
    score -= (shortcuts.issues.len() as f64 * 0.5).min(15.0);
    score -= ((privacy.total_bytes as f64 / 100_000_000.0)).min(10.0);
    if enabled_startup > 5 {
        score -= ((enabled_startup - 5) as f64).min(15.0);
    }
    let health_score = score.round().clamp(0.0, 100.0) as u8;

    let total_items: usize = sections
        .iter()
        .filter(|s| !s.name.starts_with("Startup items"))
        .map(|s| s.items)
        .sum();
    let total_bytes: u64 = sections.iter().map(|s| s.bytes).sum();

    OneClickReport {
        sections,
        total_items,
        total_bytes,
        enabled_startup_items: enabled_startup,
        health_score,
        grade: grade(health_score).to_string(),
        duration_ms: started.elapsed().as_millis(),
    }
}

pub fn run_oneclick_repair(dry_run: bool) -> Result<OneClickRepairReport> {
    let scan = run_oneclick_scan();
    let mut notes: Vec<String> = Vec::new();

    let junk_report = scan_junk(0);
    let junk_clean = clean_junk(&junk_report, dry_run);

    let registry_report = scan_registry();
    let backup_path = default_backup_path();
    let registry_clean = clean_registry(&registry_report, dry_run, &backup_path)?;
    let registry_backup_path = if dry_run || registry_report.issues.is_empty() {
        None
    } else {
        Some(backup_path.clone())
    };
    if catalogue_backup_needed(&registry_report) && !dry_run {
        notes.push(format!("registry backup written to {}", backup_path.display()));
    }

    let shortcut_report = scan_shortcuts();
    let shortcut_clean = clean_shortcuts(&shortcut_report, dry_run);

    let privacy_report = scan_privacy();
    let privacy_clean = erase_privacy(&privacy_report, dry_run, false);
    notes.push(
        "Privacy traces: browser history was NOT erased (pass --include-history in the Privacy module to include it)."
            .to_string(),
    );
    notes.push("Startup items were reported for review, not auto-disabled.".to_string());

    let _by_cat: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    Ok(OneClickRepairReport {
        scan,
        junk: junk_clean,
        registry: registry_clean,
        registry_backup_path,
        shortcuts: shortcut_clean,
        privacy: privacy_clean,
        notes,
    })
}

fn catalogue_backup_needed(r: &crate::registry::RegistryReport) -> bool {
    !r.issues.is_empty()
}
