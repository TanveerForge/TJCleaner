//! TJCleaner GUI — egui/eframe desktop front-end.
//!
//! UX model (mirrors mature maintenance suites like Glary Utilities):
//! - Grouped sidebar: Maintenance / Optimize & Improve /
//!   Privacy & Security / Files & Folders / System Tools.
//! - Every module is a real page: description, toolbar, summary,
//!   and a table you can select rows in BEFORE applying anything.
//! - "Execute deletions" (header) is OFF by default = dry-run preview.
//!   Destructive actions additionally ask for confirmation in a modal.
//! - Reversible toggles (Startup, Context Menu) apply immediately.
//! - A log console at the bottom narrates everything that happened.
//! The engine lives in `tjcleaner-core`; scans run synchronously
//! (the core API is thread-safe, so backgrounding is a drop-in later).

// No console window for the GUI on Windows (it is a windowed app, not a
// CLI). Startup failures are still visible: see report_fatal below.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use tjcleaner_core::context_menu::{self, ContextMenuReport};
use tjcleaner_core::crypto;
use tjcleaner_core::disk::{self, DirSize, DiskReport, LargeFile};
use tjcleaner_core::drivers::{self, DriverInfo};
use tjcleaner_core::duplicates::{self, DuplicateReport, KeepStrategy};
use tjcleaner_core::junk::{self, JunkReport};
use tjcleaner_core::memory;
use tjcleaner_core::oneclick::{self, OneClickReport};
use tjcleaner_core::privacy::{self, PrivacyReport};
use tjcleaner_core::processes::{self, ProcessInfo};
use tjcleaner_core::recover::{self, DeletedItem};
use tjcleaner_core::registry::{self, RegistryReport};
use tjcleaner_core::restore::{self, RestoreReport};
use tjcleaner_core::scheduler;
use tjcleaner_core::shortcuts::{self, ShortcutReport};
use tjcleaner_core::shredder;
use tjcleaner_core::startup::{self, StartupItem};
use tjcleaner_core::system_info::{self, MemorySnapshot, SystemInfo};
use tjcleaner_core::uninstall::{self, InstalledProgram};
use tjcleaner_core::updates::{self, UpdatesReport};
use tjcleaner_core::util::{format_bytes, CleanReport};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    OneClick,
    Junk,
    Registry,
    Shortcuts,
    Startup,
    Uninstall,
    ContextMenu,
    Memory,
    Processes,
    Privacy,
    ShredEncrypt,
    Recover,
    Duplicates,
    Disk,
    Drivers,
    Updates,
    Restore,
    Schedule,
    System,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProcSort {
    Memory,
    Cpu,
    Pid,
    Name,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DiskView {
    Analyze,
    Large,
    Empty,
    Check,
}

/// Destructive actions waiting for modal confirmation.
#[derive(Clone)]
enum Pending {
    OneClickRepair,
    Junk,
    Registry,
    Shortcuts,
    Privacy,
    Duplicates,
    EmptyFolders,
    PurgeTrash,
    Shred,
    Kill(u32, String),
    Uninstall(String),
    RemoveSchedule,
}

struct App {
    tab: Tab,
    execute: bool,
    show_log: bool,
    booted: bool,
    log_lines: Vec<String>,
    pending: Option<Pending>,

    health_score: Option<u8>,
    health_grade: String,
    oc_report: Option<OneClickReport>,

    junk_report: Option<JunkReport>,
    junk_sel: Vec<bool>,
    junk_age_days: u64,

    reg_report: Option<RegistryReport>,
    reg_sel: Vec<bool>,

    sc_report: Option<ShortcutReport>,
    sc_sel: Vec<bool>,

    startup_items: Vec<StartupItem>,
    startup_filter: String,

    prog_list: Vec<InstalledProgram>,
    uninstall_filter: String,
    uninstall_loaded: bool,

    cm_report: Option<ContextMenuReport>,

    mem_snap: Option<MemorySnapshot>,
    mem_actions: Vec<String>,

    proc_list: Vec<ProcessInfo>,
    proc_filter: String,
    proc_sort: ProcSort,
    force_kill: bool,

    priv_report: Option<PrivacyReport>,
    priv_sel: Vec<bool>,
    priv_history: bool,

    dup_root: String,
    dup_min_kb: u64,
    dup_keep: KeepStrategy,
    dup_report: Option<DuplicateReport>,
    dup_sel: HashSet<PathBuf>,

    disk_root: String,
    disk_view: DiskView,
    disk_rows: Vec<DirSize>,
    large_rows: Vec<LargeFile>,
    empty_rows: Vec<PathBuf>,
    empty_sel: Vec<bool>,
    disk_check: Option<DiskReport>,
    large_min_mb: u64,

    shred_path: String,
    shred_passes: u32,

    enc_path: String,
    enc_password: String,
    enc_confirm: String,
    enc_decrypt: bool,

    trash_items: Vec<DeletedItem>,
    trash_sel: Vec<bool>,

    driver_list: Vec<DriverInfo>,
    driver_filter: String,
    driver_loaded: bool,

    upd_report: Option<UpdatesReport>,
    restore_report: Option<RestoreReport>,
    sched_status: Option<tjcleaner_core::scheduler::ScheduleStatus>,
    sys_info: Option<SystemInfo>,
}

impl Default for App {
    fn default() -> Self {
        Self {
            tab: Tab::OneClick,
            execute: false,
            show_log: true,
            booted: false,
            log_lines: vec![
                "Welcome to TJCleaner.".to_string(),
                "Tip: scans are safe to run anytime. Deletions are dry-run previews until you tick \"Execute deletions\" in the header.".to_string(),
            ],
            pending: None,
            health_score: None,
            health_grade: String::new(),
            oc_report: None,
            junk_report: None,
            junk_sel: Vec::new(),
            junk_age_days: 0,
            reg_report: None,
            reg_sel: Vec::new(),
            sc_report: None,
            sc_sel: Vec::new(),
            startup_items: Vec::new(),
            startup_filter: String::new(),
            prog_list: Vec::new(),
            uninstall_filter: String::new(),
            uninstall_loaded: false,
            cm_report: None,
            mem_snap: None,
            mem_actions: Vec::new(),
            proc_list: Vec::new(),
            proc_filter: String::new(),
            proc_sort: ProcSort::Memory,
            force_kill: false,
            priv_report: None,
            priv_sel: Vec::new(),
            priv_history: false,
            dup_root: ".".to_string(),
            dup_min_kb: 0,
            dup_keep: KeepStrategy::ShortestPath,
            dup_report: None,
            dup_sel: HashSet::new(),
            disk_root: ".".to_string(),
            disk_view: DiskView::Analyze,
            disk_rows: Vec::new(),
            large_rows: Vec::new(),
            empty_rows: Vec::new(),
            empty_sel: Vec::new(),
            disk_check: None,
            large_min_mb: 100,
            shred_path: String::new(),
            shred_passes: 3,
            enc_path: String::new(),
            enc_password: String::new(),
            enc_confirm: String::new(),
            enc_decrypt: false,
            trash_items: Vec::new(),
            trash_sel: Vec::new(),
            driver_list: Vec::new(),
            driver_filter: String::new(),
            driver_loaded: false,
            upd_report: None,
            restore_report: None,
            sched_status: None,
            sys_info: None,
        }
    }
}

// ---------------------------------------------------------------- helpers

fn clean_line(label: &str, rep: &CleanReport) -> String {
    let mut s = format!(
        "{}: {} item(s) considered, {} {} — freed {}",
        label,
        rep.items_considered,
        rep.deleted,
        if rep.dry_run { "would be deleted (dry-run preview)" } else { "deleted" },
        format_bytes(rep.freed_bytes)
    );
    for f in &rep.failed {
        s.push_str(&format!("\n    ! {}", f));
    }
    s
}

fn score_color(score: u8) -> egui::Color32 {
    match score {
        90..=100 => egui::Color32::from_rgb(72, 180, 84),
        75..=89 => egui::Color32::from_rgb(125, 190, 70),
        50..=74 => egui::Color32::from_rgb(232, 165, 40),
        _ => egui::Color32::from_rgb(222, 72, 60),
    }
}

fn impact_color(impact: &str) -> egui::Color32 {
    match impact {
        "High" => egui::Color32::from_rgb(222, 72, 60),
        "Medium" => egui::Color32::from_rgb(232, 165, 40),
        _ => egui::Color32::from_rgb(120, 170, 120),
    }
}

fn fmt_opt_bytes(v: Option<u64>) -> String {
    v.map(format_bytes).unwrap_or_else(|| "—".to_string())
}

/// Middle-truncate long paths so tables stay readable (full path is
/// in the log / on hover via `ui.on_hover_text`).
fn short_path(path: &Path, max_chars: usize) -> String {
    let s = path.display().to_string();
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars {
        return s;
    }
    let tail = max_chars.saturating_sub(1);
    let start = chars.len().saturating_sub(tail);
    format!("…{}", chars[start..].iter().collect::<String>())
}

fn page_header(ui: &mut egui::Ui, title: &str, desc: &str) {
    ui.heading(title);
    ui.label(egui::RichText::new(desc).weak());
    ui.add_space(6.0);
}

fn group_label(ui: &mut egui::Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(egui::RichText::new(text.to_uppercase()).strong().small());
    ui.separator();
}

fn summary_line(ui: &mut egui::Ui, parts: &[String]) {
    ui.horizontal(|ui| {
        for (i, p) in parts.iter().enumerate() {
            if i > 0 {
                ui.label(" · ");
            }
            ui.label(egui::RichText::new(p).strong());
        }
    });
    ui.add_space(4.0);
}

// ------------------------------------------------------------------- App

impl App {
    fn log(&mut self, msg: impl Into<String>) {
        self.log_lines.push(msg.into());
        if self.log_lines.len() > 2000 {
            let drop_n = self.log_lines.len() - 2000;
            self.log_lines.drain(0..drop_n);
        }
    }

    fn tab_button(&mut self, ui: &mut egui::Ui, tab: Tab, label: &str) {
        let selected = self.tab == tab;
        if ui.selectable_label(selected, label).clicked() {
            self.tab = tab;
        }
    }

    /// Dry-run-capable actions: preview immediately when Execute is
    /// off; require modal confirmation when Execute is on.
    fn request(&mut self, action: Pending) {
        if self.execute {
            self.pending = Some(action);
        } else {
            self.run_pending(action);
        }
    }

    /// Always-confirm actions (irreversible / external effects).
    fn request_always(&mut self, action: Pending) {
        self.pending = Some(action);
    }

    fn clean_button_label(&self, verb: &str, selected: usize) -> String {
        if self.execute {
            format!("{} selected ({})…", verb, selected)
        } else {
            format!("{} selected ({}) — dry-run preview", verb, selected)
        }
    }

    fn run_pending(&mut self, action: Pending) {
        match action {
            Pending::OneClickRepair => self.do_repair_oneclick(),
            Pending::Junk => self.clean_junk_selected(),
            Pending::Registry => self.clean_registry_selected(),
            Pending::Shortcuts => self.clean_shortcuts_selected(),
            Pending::Privacy => self.clean_privacy_selected(),
            Pending::Duplicates => self.clean_duplicates_selected(),
            Pending::EmptyFolders => self.clean_empty_selected(),
            Pending::PurgeTrash => self.purge_trash_selected(),
            Pending::Shred => self.do_shred(),
            Pending::Kill(pid, name) => {
                let force = self.force_kill;
                match processes::kill_process(pid, force) {
                    Ok(msg) => self.log(msg),
                    Err(e) => self.log(format!("Could not stop {} (PID {}): {:#}", name, pid, e)),
                }
                self.proc_list = processes::list_processes();
            }
            Pending::Uninstall(name) => {
                match uninstall::uninstall_program(&name) {
                    Ok(msg) => self.log(msg),
                    Err(e) => self.log(format!("Uninstall '{}': {:#}", name, e)),
                }
                self.prog_list = uninstall::list_installed();
                self.uninstall_loaded = true;
            }
            Pending::RemoveSchedule => {
                match scheduler::remove() {
                    Ok(msg) => self.log(msg),
                    Err(e) => self.log(format!("Could not remove schedule: {:#}", e)),
                }
                self.sched_status = Some(scheduler::status());
            }
        }
    }

    // ------------------------------------------------------------ 1-click

    fn scan_oneclick(&mut self) {
        let s = oneclick::run_oneclick_scan();
        self.health_score = Some(s.health_score);
        self.health_grade = s.grade.clone();
        self.log(format!(
            "1-Click scan: health {} ({}) — {} item(s), {} fixable in {} ms",
            s.health_score,
            s.grade,
            s.total_items,
            format_bytes(s.total_bytes),
            s.duration_ms
        ));
        self.oc_report = Some(s);
    }

    fn do_repair_oneclick(&mut self) {
        match oneclick::run_oneclick_repair(!self.execute) {
            Ok(rep) => {
                self.health_score = Some(rep.scan.health_score);
                self.health_grade = rep.scan.grade.clone();
                self.oc_report = Some(rep.scan.clone());
                self.log(clean_line("1-Click junk", &rep.junk));
                self.log(clean_line("1-Click registry", &rep.registry));
                if let Some(p) = &rep.registry_backup_path {
                    self.log(format!("Registry backup written to {}", p.display()));
                }
                self.log(clean_line("1-Click shortcuts", &rep.shortcuts));
                self.log(clean_line("1-Click privacy", &rep.privacy));
                for n in &rep.notes {
                    self.log(format!("note: {}", n));
                }
            }
            Err(e) => self.log(format!("1-Click repair failed: {:#}", e)),
        }
    }

    // ------------------------------------------------------------- cleaners

    fn clean_junk_selected(&mut self) {
        let Some(report) = &self.junk_report else { return };
        let hits: Vec<junk::JunkHit> = report
            .hits
            .iter()
            .zip(self.junk_sel.iter())
            .filter(|(_, s)| **s)
            .map(|(h, _)| junk::JunkHit {
                path: h.path.clone(),
                size: h.size,
                category: h.category.clone(),
                reason: h.reason.clone(),
            })
            .collect();
        if hits.is_empty() {
            self.log("Junk: nothing selected — scan first and tick items, or use Select all.");
            return;
        }
        let filtered = JunkReport { hits, ..Default::default() };
        let rep = junk::clean_junk(&filtered, !self.execute);
        self.log(clean_line("Junk clean", &rep));
        if self.execute {
            self.scan_junk_now();
        }
    }

    fn scan_junk_now(&mut self) {
        let r = junk::scan_junk(self.junk_age_days);
        self.junk_sel = vec![true; r.hits.len()];
        self.log(format!(
            "Junk scan: {} item(s), {} reclaimable",
            r.total_items,
            format_bytes(r.total_bytes)
        ));
        self.junk_report = Some(r);
    }

    fn clean_registry_selected(&mut self) {
        let Some(report) = &self.reg_report else { return };
        let issues: Vec<registry::RegistryIssue> = report
            .issues
            .iter()
            .zip(self.reg_sel.iter())
            .filter(|(_, s)| **s)
            .map(|(i, _)| registry::RegistryIssue {
                key: i.key.clone(),
                value_name: i.value_name.clone(),
                value_data: i.value_data.clone(),
                problem: i.problem.clone(),
                hive: i.hive.clone(),
                subkey_to_delete: i.subkey_to_delete.clone(),
            })
            .collect();
        if issues.is_empty() {
            self.log("Registry: nothing selected.");
            return;
        }
        let filtered = RegistryReport { issues, platform_note: String::new() };
        let backup = registry::default_backup_path();
        match registry::clean_registry(&filtered, !self.execute, &backup) {
            Ok(rep) => {
                self.log(clean_line("Registry clean", &rep));
                if self.execute {
                    self.log(format!("Backup written to {}", backup.display()));
                    self.scan_registry_now();
                }
            }
            Err(e) => self.log(format!("Registry clean failed: {:#}", e)),
        }
    }

    fn scan_registry_now(&mut self) {
        let r = registry::scan_registry();
        self.reg_sel = vec![true; r.issues.len()];
        self.log(format!("Registry scan: {} issue(s). {}", r.issues.len(), r.platform_note));
        self.reg_report = Some(r);
    }

    fn clean_shortcuts_selected(&mut self) {
        let Some(report) = &self.sc_report else { return };
        let issues: Vec<shortcuts::ShortcutIssue> = report
            .issues
            .iter()
            .zip(self.sc_sel.iter())
            .filter(|(_, s)| **s)
            .map(|(i, _)| shortcuts::ShortcutIssue {
                path: i.path.clone(),
                target: i.target.clone(),
                problem: i.problem.clone(),
            })
            .collect();
        if issues.is_empty() {
            self.log("Shortcuts: nothing selected.");
            return;
        }
        let filtered = ShortcutReport { issues, ..Default::default() };
        let rep = shortcuts::clean_shortcuts(&filtered, !self.execute);
        self.log(clean_line("Shortcuts fix", &rep));
        if self.execute {
            self.scan_shortcuts_now();
        }
    }

    fn scan_shortcuts_now(&mut self) {
        let r = shortcuts::scan_shortcuts();
        self.sc_sel = vec![true; r.issues.len()];
        self.log(format!("Shortcuts scan: {} broken shortcut(s)", r.issues.len()));
        self.sc_report = Some(r);
    }

    fn clean_privacy_selected(&mut self) {
        let Some(report) = &self.priv_report else { return };
        let hits: Vec<privacy::PrivacyHit> = report
            .hits
            .iter()
            .zip(self.priv_sel.iter())
            .filter(|(_, s)| **s)
            .map(|(h, _)| privacy::PrivacyHit {
                path: h.path.clone(),
                size: h.size,
                category: h.category.clone(),
                browser_or_source: h.browser_or_source.clone(),
            })
            .collect();
        if hits.is_empty() {
            self.log("Tracks Eraser: nothing selected.");
            return;
        }
        let filtered = PrivacyReport { hits, ..Default::default() };
        let rep = privacy::erase_privacy(&filtered, !self.execute, self.priv_history);
        self.log(clean_line("Tracks erase", &rep));
        if self.execute {
            self.scan_privacy_now();
        }
    }

    fn scan_privacy_now(&mut self) {
        let r = privacy::scan_privacy();
        self.priv_sel = vec![true; r.hits.len()];
        self.log(format!(
            "Tracks scan: {} trace file(s), {}",
            r.hits.len(),
            format_bytes(r.total_bytes)
        ));
        self.priv_report = Some(r);
    }

    fn clean_duplicates_selected(&mut self) {
        let Some(report) = &self.dup_report else { return };
        let mut to_delete: Vec<PathBuf> = Vec::new();
        for g in &report.groups {
            let keep = duplicates::keeper(g, self.dup_keep).clone();
            for f in &g.files {
                if *f != keep && self.dup_sel.contains(f) {
                    to_delete.push(f.clone());
                }
            }
        }
        if to_delete.is_empty() {
            self.log("Duplicates: nothing ticked for deletion (the keeper copy is always kept).");
            return;
        }
        let rep = tjcleaner_core::util::delete_files(&to_delete, !self.execute);
        self.log(clean_line("Duplicate clean", &rep));
        if self.execute {
            self.scan_duplicates_now();
        }
    }

    fn scan_duplicates_now(&mut self) {
        let roots = vec![PathBuf::from(self.dup_root.clone())];
        let min_size = self.dup_min_kb.saturating_mul(1024);
        let r = duplicates::find_duplicates(&roots, min_size);
        self.dup_sel.clear();
        for g in &r.groups {
            let keep = duplicates::keeper(g, self.dup_keep);
            for f in &g.files {
                if f != keep {
                    self.dup_sel.insert(f.clone());
                }
            }
        }
        self.log(format!(
            "Duplicates scan: {} group(s), {} wasted, {} file(s) scanned",
            r.groups.len(),
            format_bytes(r.wasted_bytes),
            r.scanned_files
        ));
        self.dup_report = Some(r);
    }

    fn clean_empty_selected(&mut self) {
        let paths: Vec<PathBuf> = self
            .empty_rows
            .iter()
            .zip(self.empty_sel.iter())
            .filter(|(_, s)| **s)
            .map(|(p, _)| p.clone())
            .collect();
        if paths.is_empty() {
            self.log("Empty folders: nothing selected.");
            return;
        }
        let rep = disk::clean_empty_folders(&paths, !self.execute);
        self.log(clean_line("Empty folders clean", &rep));
        if self.execute {
            self.scan_empty_now();
        }
    }

    fn scan_empty_now(&mut self) {
        let root = PathBuf::from(self.disk_root.clone());
        let rows = disk::find_empty_folders(&root);
        self.empty_sel = vec![true; rows.len()];
        self.log(format!("Empty folders: {} found under {}", rows.len(), root.display()));
        self.empty_rows = rows;
    }

    fn purge_trash_selected(&mut self) {
        let items: Vec<DeletedItem> = self
            .trash_items
            .iter()
            .zip(self.trash_sel.iter())
            .filter(|(_, s)| **s)
            .map(|(i, _)| DeletedItem {
                path: i.path.clone(),
                original_path: i.original_path.clone(),
                deleted_at: i.deleted_at.clone(),
                size: i.size,
                source: i.source.clone(),
            })
            .collect();
        if items.is_empty() {
            self.log("Recover: nothing selected.");
            return;
        }
        let rep = recover::permanently_delete(&items, !self.execute);
        self.log(clean_line("Permanent delete", &rep));
        if self.execute {
            self.scan_trash_now();
        }
    }

    fn scan_trash_now(&mut self) {
        let items = recover::scan_deleted();
        self.trash_sel = vec![true; items.len()];
        self.log(format!("Recover: {} deleted item(s) still in Trash / Recycle Bin", items.len()));
        self.trash_items = items;
    }

    fn do_shred(&mut self) {
        let path = PathBuf::from(self.shred_path.trim());
        match shredder::shred_path(&path, self.shred_passes) {
            Ok(rep) => self.log(format!(
                "Shredded {} file(s), {} in {} pass(es): {}",
                rep.files_shredded,
                format_bytes(rep.total_bytes),
                rep.passes,
                rep.paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")
            )),
            Err(e) => self.log(format!("Shred failed: {:#}", e)),
        }
    }

    // ------------------------------------------------------------- pages

    fn page_oneclick(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "1-Click Maintenance",
            "One scan across junk, registry, shortcuts, privacy traces and startup — then fix everything in one go. Startup items are reported only; toggle them in the Startup Manager.",
        );
        ui.horizontal(|ui| {
            if ui.button("Scan for issues").clicked() {
                self.scan_oneclick();
            }
            let repair_label = if self.execute {
                "Repair problems…"
            } else {
                "Repair problems — dry-run preview"
            };
            if ui.button(repair_label).clicked() {
                self.request(Pending::OneClickRepair);
            }
        });
        ui.add_space(8.0);

        if let Some(score) = self.health_score {
            let frac = score as f32 / 100.0;
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("{} / 100", score))
                        .size(34.0)
                        .strong()
                        .color(score_color(score)),
                );
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(&self.health_grade).size(18.0).strong());
                    ui.add(
                        egui::ProgressBar::new(frac)
                            .desired_width(320.0)
                            .text(format!("Health score {}", score)),
                    );
                });
            });
            ui.add_space(6.0);
        } else {
            ui.label(egui::RichText::new("Health score: not scanned yet — press “Scan for issues”.").weak());
            ui.add_space(6.0);
        }

        if let Some(rep) = &self.oc_report {
            summary_line(
                ui,
                &[
                    format!("{} fixable item(s)", rep.total_items),
                    format_bytes(rep.total_bytes),
                    format!("{} enabled startup item(s)", rep.enabled_startup_items),
                    format!("scanned in {} ms", rep.duration_ms),
                ],
            );
            let sections: Vec<(String, usize, u64, String)> = rep
                .sections
                .iter()
                .map(|s| (s.name.clone(), s.items, s.bytes, s.detail.clone()))
                .collect();
            let max_bytes = sections.iter().map(|s| s.2).max().unwrap_or(0).max(1) as f32;
            egui::ScrollArea::vertical().id_salt("oc_table").auto_shrink([false, false]).show(ui, |ui| {
                egui::Grid::new("oc_grid").striped(true).num_columns(5).spacing([14.0, 5.0]).show(ui, |ui| {
                    for h in ["Area", "Items", "Size", "", "Detail"] {
                        ui.label(egui::RichText::new(h).strong());
                    }
                    ui.end_row();
                    for (name, items, bytes, detail) in &sections {
                        ui.label(name);
                        ui.label(items.to_string());
                        ui.label(if *bytes > 0 { format_bytes(*bytes) } else { "—".to_string() });
                        ui.add(egui::ProgressBar::new(*bytes as f32 / max_bytes).desired_width(150.0));
                        ui.label(egui::RichText::new(detail).weak());
                        ui.end_row();
                    }
                });
            });
        }
    }

    fn page_junk(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "Disk Cleaner",
            "Temporary files, caches, logs and other junk that tools leave behind. Tick rows to choose exactly what gets cleaned.",
        );
        ui.horizontal(|ui| {
            if ui.button("Scan junk").clicked() {
                self.scan_junk_now();
            }
            ui.label("Only files older than:");
            ui.add(egui::DragValue::new(&mut self.junk_age_days).range(0..=3650).suffix(" days"));
        });
        ui.add_space(4.0);

        let Some(report) = self.junk_report.clone() else {
            ui.label(egui::RichText::new("Press “Scan junk” to see what's reclaimable.").weak());
            return;
        };
        let selected_count = self.junk_sel.iter().filter(|s| **s).count();
        let selected_bytes: u64 = report
            .hits
            .iter()
            .zip(self.junk_sel.iter())
            .filter(|(_, s)| **s)
            .map(|(h, _)| h.size)
            .sum();
        summary_line(
            ui,
            &[
                format!("{} junk file(s)", report.total_items),
                format!("{} reclaimable", format_bytes(report.total_bytes)),
                format!("{} selected ({})", selected_count, format_bytes(selected_bytes)),
            ],
        );
        // category breakdown
        ui.horizontal_wrapped(|ui| {
            for (cat, (n, b)) in &report.by_category {
                ui.label(format!("{}: {} ({})", cat, n, format_bytes(*b)));
                ui.label("·");
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button("Select all").clicked() {
                self.junk_sel.iter_mut().for_each(|s| *s = true);
            }
            if ui.button("Select none").clicked() {
                self.junk_sel.iter_mut().for_each(|s| *s = false);
            }
            if ui.button(self.clean_button_label("Clean", selected_count)).clicked() {
                self.request(Pending::Junk);
            }
        });
        ui.add_space(4.0);

        let shown = report.hits.len().min(1000);
        if report.hits.len() > shown {
            ui.label(format!("Showing first {} of {} files (largest first).", shown, report.hits.len()));
        }
        let hits: Vec<(PathBuf, u64, String, String)> = report
            .hits
            .iter()
            .take(shown)
            .map(|h| (h.path.clone(), h.size, h.category.clone(), h.reason.clone()))
            .collect();
        egui::ScrollArea::vertical().id_salt("junk_table").auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("junk_grid").striped(true).num_columns(4).spacing([12.0, 4.0]).show(ui, |ui| {
                for h in ["", "Size", "File", "Category"] {
                    ui.label(egui::RichText::new(h).strong());
                }
                ui.end_row();
                for (i, (path, size, category, reason)) in hits.iter().enumerate() {
                    let mut on = self.junk_sel.get(i).copied().unwrap_or(false);
                    if ui.checkbox(&mut on, "").changed() {
                        if let Some(slot) = self.junk_sel.get_mut(i) {
                            *slot = on;
                        }
                    }
                    ui.label(format_bytes(*size));
                    ui.label(short_path(path, 68)).on_hover_text(format!("{}\n{}", path.display(), reason));
                    ui.label(egui::RichText::new(category).weak());
                    ui.end_row();
                }
            });
        });
    }

    fn page_registry(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "Registry Cleaner",
            "Dead Run values and orphaned uninstall entries. A backup is always written before anything is changed — the path is printed in the log.",
        );
        ui.horizontal(|ui| {
            if ui.button("Scan registry").clicked() {
                self.scan_registry_now();
            }
        });
        let Some(report) = self.reg_report.clone() else {
            ui.label(egui::RichText::new("Press “Scan registry”.").weak());
            return;
        };
        if !report.platform_note.is_empty() {
            ui.label(egui::RichText::new(&report.platform_note).weak());
        }
        let selected = self.reg_sel.iter().filter(|s| **s).count();
        summary_line(ui, &[format!("{} issue(s)", report.issues.len()), format!("{} selected", selected)]);
        ui.horizontal(|ui| {
            if ui.button("Select all").clicked() {
                self.reg_sel.iter_mut().for_each(|s| *s = true);
            }
            if ui.button("Select none").clicked() {
                self.reg_sel.iter_mut().for_each(|s| *s = false);
            }
            if ui.button(self.clean_button_label("Clean", selected)).clicked() {
                self.request(Pending::Registry);
            }
        });
        ui.add_space(4.0);
        let issues: Vec<(String, String, String, String)> = report
            .issues
            .iter()
            .map(|i| (i.value_name.clone(), i.problem.clone(), i.key.clone(), i.value_data.clone()))
            .collect();
        egui::ScrollArea::vertical().id_salt("reg_table").auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("reg_grid").striped(true).num_columns(4).spacing([12.0, 4.0]).show(ui, |ui| {
                for h in ["", "Value", "Problem", "Key / data"] {
                    ui.label(egui::RichText::new(h).strong());
                }
                ui.end_row();
                for (i, (name, problem, key, data)) in issues.iter().enumerate() {
                    let mut on = self.reg_sel.get(i).copied().unwrap_or(false);
                    if ui.checkbox(&mut on, "").changed() {
                        if let Some(slot) = self.reg_sel.get_mut(i) {
                            *slot = on;
                        }
                    }
                    ui.label(name);
                    ui.label(problem);
                    ui.label(egui::RichText::new(short_path(Path::new(key), 60)).weak())
                        .on_hover_text(format!("{}\n= {}", key, data));
                    ui.end_row();
                }
            });
        });
    }

    fn page_shortcuts(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "Shortcuts Fixer",
            "Finds shortcuts whose target no longer exists and removes the dead entries (after your confirmation, when Execute is on).",
        );
        ui.horizontal(|ui| {
            if ui.button("Scan shortcuts").clicked() {
                self.scan_shortcuts_now();
            }
        });
        let Some(report) = self.sc_report.clone() else {
            ui.label(egui::RichText::new("Press “Scan shortcuts”.").weak());
            return;
        };
        let selected = self.sc_sel.iter().filter(|s| **s).count();
        summary_line(ui, &[format!("{} broken shortcut(s)", report.issues.len()), format!("{} selected", selected)]);
        ui.horizontal(|ui| {
            if ui.button("Select all").clicked() {
                self.sc_sel.iter_mut().for_each(|s| *s = true);
            }
            if ui.button("Select none").clicked() {
                self.sc_sel.iter_mut().for_each(|s| *s = false);
            }
            if ui.button(self.clean_button_label("Remove", selected)).clicked() {
                self.request(Pending::Shortcuts);
            }
        });
        ui.add_space(4.0);
        let issues: Vec<(PathBuf, String, String)> = report
            .issues
            .iter()
            .map(|i| (i.path.clone(), i.target.clone(), i.problem.clone()))
            .collect();
        egui::ScrollArea::vertical().id_salt("sc_table").auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("sc_grid").striped(true).num_columns(4).spacing([12.0, 4.0]).show(ui, |ui| {
                for h in ["", "Shortcut", "Missing target", "Problem"] {
                    ui.label(egui::RichText::new(h).strong());
                }
                ui.end_row();
                for (i, (path, target, problem)) in issues.iter().enumerate() {
                    let mut on = self.sc_sel.get(i).copied().unwrap_or(false);
                    if ui.checkbox(&mut on, "").changed() {
                        if let Some(slot) = self.sc_sel.get_mut(i) {
                            *slot = on;
                        }
                    }
                    ui.label(short_path(path, 50)).on_hover_text(path.display().to_string());
                    ui.label(short_path(Path::new(target), 50)).on_hover_text(target.clone());
                    ui.label(egui::RichText::new(problem).weak());
                    ui.end_row();
                }
            });
        });
    }

    fn page_startup(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "Startup Manager",
            "Everything that launches when you sign in. Toggles apply immediately and are reversible — disabling never deletes the entry. Impact is a heuristic hint (well-known heavyweight apps are marked High).",
        );
        ui.horizontal(|ui| {
            if ui.button("Refresh").clicked() {
                self.startup_items = startup::list_startup();
                self.log(format!("Startup items: {} loaded", self.startup_items.len()));
            }
            ui.label("Filter:");
            ui.text_edit_singleline(&mut self.startup_filter);
        });
        let enabled = self.startup_items.iter().filter(|i| i.enabled).count();
        summary_line(
            ui,
            &[
                format!("{} item(s)", self.startup_items.len()),
                format!("{} enabled", enabled),
                format!("{} disabled", self.startup_items.len() - enabled),
            ],
        );
        let filter = self.startup_filter.to_lowercase();
        let rows: Vec<(String, String, String, String, bool)> = self
            .startup_items
            .iter()
            .filter(|i| filter.is_empty() || i.name.to_lowercase().contains(&filter))
            .map(|i| (i.name.clone(), i.command.clone(), i.location.clone(), format!("{} · {}", i.kind, i.impact), i.enabled))
            .collect();
        // impact needs its own value; re-derive display from kind string suffix
        egui::ScrollArea::vertical().id_salt("startup_table").auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("startup_grid").striped(true).num_columns(4).spacing([12.0, 5.0]).show(ui, |ui| {
                for h in ["On", "Item", "Impact", "Location"] {
                    ui.label(egui::RichText::new(h).strong());
                }
                ui.end_row();
                for (name, command, location, kind_impact, is_enabled) in &rows {
                    let mut on = *is_enabled;
                    if ui.checkbox(&mut on, "").changed() {
                        match startup::set_startup_enabled(name, on) {
                            Ok(msg) => {
                                self.log(msg);
                                self.startup_items = startup::list_startup();
                            }
                            Err(e) => self.log(format!("Startup toggle failed for '{}': {:#}", name, e)),
                        }
                    }
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(name).strong());
                        ui.label(egui::RichText::new(short_path(Path::new(command), 72)).weak().small())
                            .on_hover_text(command.clone());
                    });
                    let impact = kind_impact.rsplit(" · ").next().unwrap_or("Low");
                    ui.label(egui::RichText::new(impact).strong().color(impact_color(impact)));
                    ui.label(egui::RichText::new(format!("{} — {}", location, kind_impact.rsplit(" · ").nth(1).unwrap_or(""))).weak());
                    ui.end_row();
                }
            });
        });
    }

    fn page_uninstall(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "Uninstall Manager",
            "Installed programs. Uninstalling runs the program's own uninstaller (Windows) or shows the correct package-manager command (Linux) — you always confirm first.",
        );
        ui.horizontal(|ui| {
            if (ui.button("Refresh list").clicked()) || !self.uninstall_loaded {
                self.prog_list = uninstall::list_installed();
                self.uninstall_loaded = true;
                self.log(format!("Installed programs: {} found", self.prog_list.len()));
            }
            ui.label("Filter:");
            ui.text_edit_singleline(&mut self.uninstall_filter);
        });
        let filter = self.uninstall_filter.to_lowercase();
        let rows: Vec<(String, String, String, Option<u64>, String)> = self
            .prog_list
            .iter()
            .filter(|p| filter.is_empty() || p.name.to_lowercase().contains(&filter))
            .map(|p| (p.name.clone(), p.version.clone(), p.publisher.clone(), p.estimated_size_bytes, p.source.clone()))
            .collect();
        summary_line(ui, &[format!("{} program(s)", self.prog_list.len()), format!("{} shown", rows.len())]);
        egui::ScrollArea::vertical().id_salt("uninstall_table").auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("uninstall_grid").striped(true).num_columns(5).spacing([12.0, 4.0]).show(ui, |ui| {
                for h in ["Program", "Version", "Publisher", "Size", ""] {
                    ui.label(egui::RichText::new(h).strong());
                }
                ui.end_row();
                for (name, version, publisher, size, source) in &rows {
                    ui.label(egui::RichText::new(name).strong()).on_hover_text(format!("via {}", source));
                    ui.label(version);
                    ui.label(egui::RichText::new(publisher).weak());
                    ui.label(fmt_opt_bytes(*size));
                    if ui.small_button("Uninstall…").clicked() {
                        self.request_always(Pending::Uninstall(name.clone()));
                    }
                    ui.end_row();
                }
            });
        });
    }

    fn page_context_menu(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "Context Menu Manager",
            "Right-click menu entries (Windows). Turning one off renames its registry key with the '-' prefix Windows itself uses — fully reversible. On other platforms this list is empty.",
        );
        ui.horizontal(|ui| {
            if ui.button("Refresh").clicked() || self.cm_report.is_none() {
                self.cm_report = Some(context_menu::list_context_menu());
                if let Some(r) = &self.cm_report {
                    self.log(format!("Context menu: {} verb(s). {}", r.items.len(), r.note));
                }
            }
        });
        let Some(report) = self.cm_report.clone() else { return };
        if !report.note.is_empty() {
            ui.label(egui::RichText::new(&report.note).weak());
            ui.add_space(4.0);
        }
        let items: Vec<(String, String, String, bool)> = report
            .items
            .iter()
            .map(|i| (i.scope.clone(), i.verb.clone(), i.command.clone(), !i.disabled))
            .collect();
        // scope_subkey is needed for toggling; keep parallel vec
        let subkeys: Vec<String> = report.items.iter().map(|i| i.scope_subkey.clone()).collect();
        egui::ScrollArea::vertical().id_salt("cm_table").auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("cm_grid").striped(true).num_columns(4).spacing([12.0, 4.0]).show(ui, |ui| {
                for h in ["On", "Scope", "Entry", "Command"] {
                    ui.label(egui::RichText::new(h).strong());
                }
                ui.end_row();
                for (idx, (scope, verb, command, is_enabled)) in items.iter().enumerate() {
                    let mut on = *is_enabled;
                    if ui.checkbox(&mut on, "").changed() {
                        match context_menu::set_context_menu_enabled(&subkeys[idx], verb, on) {
                            Ok(msg) => {
                                self.log(msg);
                                self.cm_report = Some(context_menu::list_context_menu());
                            }
                            Err(e) => self.log(format!("Context menu toggle failed: {:#}", e)),
                        }
                    }
                    ui.label(scope);
                    ui.label(egui::RichText::new(verb).strong());
                    ui.label(egui::RichText::new(short_path(Path::new(command), 64)).weak())
                        .on_hover_text(command.clone());
                    ui.end_row();
                }
            });
        });
    }

    fn page_memory(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "Memory Optimizer",
            "Shows real RAM usage and frees reclaimable memory through the OS's own mechanisms (cache trimming). It never kills your other programs.",
        );
        ui.horizontal(|ui| {
            if ui.button("Refresh status").clicked() {
                self.mem_snap = Some(memory::status());
            }
            if ui.button("Optimize memory now").clicked() {
                let r = memory::optimize();
                for a in &r.actions {
                    self.log(format!("memory: {}", a));
                }
                for n in &r.notes {
                    self.log(format!("memory note: {}", n));
                }
                self.mem_actions = r.actions.clone();
                self.mem_snap = Some(memory::status());
                self.log(format!(
                    "Optimize done: used {} -> {} ({:.1}%)",
                    format_bytes(r.before.used_bytes),
                    format_bytes(r.after.used_bytes),
                    r.after.used_percent
                ));
            }
        });
        ui.add_space(6.0);
        if let Some(s) = &self.mem_snap {
            let frac = (s.used_percent / 100.0).clamp(0.0, 1.0);
            ui.label(egui::RichText::new(format!("{:.1}% used", s.used_percent)).size(20.0).strong().color(score_color(100 - s.used_percent as u8)));
            ui.add(egui::ProgressBar::new(frac).desired_width(420.0).text(format!("{} of {}", format_bytes(s.used_bytes), format_bytes(s.total_bytes))));
            ui.add_space(6.0);
            egui::Grid::new("mem_grid").num_columns(2).spacing([24.0, 4.0]).show(ui, |ui| {
                let rows = [
                    ("Total RAM", format_bytes(s.total_bytes)),
                    ("Used", format_bytes(s.used_bytes)),
                    ("Available", format_bytes(s.available_bytes)),
                    ("Swap used", format_bytes(s.swap_used_bytes)),
                    ("Swap total", format_bytes(s.swap_total_bytes)),
                ];
                for (k, v) in rows {
                    ui.label(egui::RichText::new(k).weak());
                    ui.label(egui::RichText::new(v).strong());
                    ui.end_row();
                }
            });
        } else {
            ui.label(egui::RichText::new("Loading memory status…").weak());
        }
        if !self.mem_actions.is_empty() {
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Actions from last optimization").strong());
            for a in &self.mem_actions {
                ui.label(format!("• {}", a));
            }
        }
    }

    fn page_processes(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "Process Manager",
            "Running processes sorted your way. Ending a process always asks for confirmation (force-kill skips the graceful exit request).",
        );
        ui.horizontal(|ui| {
            if ui.button("Refresh").clicked() || self.proc_list.is_empty() {
                self.proc_list = processes::list_processes();
                self.log(format!("Processes: {} running", self.proc_list.len()));
            }
            ui.label("Sort:");
            let sorts = [
                (ProcSort::Memory, "Memory"),
                (ProcSort::Cpu, "CPU %"),
                (ProcSort::Pid, "PID"),
                (ProcSort::Name, "Name"),
            ];
            for (val, label) in sorts {
                ui.radio_value(&mut self.proc_sort, val, label);
            }
            ui.checkbox(&mut self.force_kill, "Force (/F)");
        });
        ui.horizontal(|ui| {
            ui.label("Filter:");
            ui.text_edit_singleline(&mut self.proc_filter);
        });
        let filter = self.proc_filter.to_lowercase();
        let mut rows: Vec<ProcessInfo> = self
            .proc_list
            .iter()
            .filter(|p| filter.is_empty() || p.name.to_lowercase().contains(&filter))
            .cloned()
            .collect();
        match self.proc_sort {
            ProcSort::Memory => rows.sort_by_key(|p| std::cmp::Reverse(p.memory_bytes.unwrap_or(0))),
            ProcSort::Cpu => rows.sort_by(|a, b| b.cpu_percent.unwrap_or(0.0).partial_cmp(&a.cpu_percent.unwrap_or(0.0)).unwrap_or(std::cmp::Ordering::Equal)),
            ProcSort::Pid => rows.sort_by_key(|p| p.pid),
            ProcSort::Name => rows.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
        }
        summary_line(ui, &[format!("{} process(es)", self.proc_list.len()), format!("{} shown", rows.len())]);
        let shown = rows.len().min(250);
        egui::ScrollArea::vertical().id_salt("proc_table").auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("proc_grid").striped(true).num_columns(5).spacing([12.0, 4.0]).show(ui, |ui| {
                for h in ["PID", "Process", "Memory", "CPU", ""] {
                    ui.label(egui::RichText::new(h).strong());
                }
                ui.end_row();
                for p in rows.iter().take(shown) {
                    ui.label(p.pid.to_string());
                    ui.label(egui::RichText::new(&p.name).strong())
                        .on_hover_text(p.command.clone().unwrap_or_default());
                    ui.label(fmt_opt_bytes(p.memory_bytes));
                    ui.label(p.cpu_percent.map(|c| format!("{:.1}%", c)).unwrap_or_else(|| "—".to_string()));
                    if ui.small_button("End process…").clicked() {
                        self.request_always(Pending::Kill(p.pid, p.name.clone()));
                    }
                    ui.end_row();
                }
            });
        });
        if rows.len() > shown {
            ui.label(format!("Showing top {} — use the filter to find others.", shown));
        }
    }

    fn page_privacy(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "Tracks Eraser",
            "Browser caches, shell history caches and other privacy traces. History stores (typed URLs, downloads lists) are preserved unless you explicitly tick the history option below.",
        );
        ui.horizontal(|ui| {
            if ui.button("Scan traces").clicked() {
                self.scan_privacy_now();
            }
            ui.checkbox(&mut self.priv_history, "Also erase history stores");
        });
        if self.priv_history {
            ui.label(egui::RichText::new("Warning: history stores will be erased too — you'll lose typed-URL suggestions and saved history.").color(egui::Color32::from_rgb(232, 165, 40)));
        }
        let Some(report) = self.priv_report.clone() else {
            ui.label(egui::RichText::new("Press “Scan traces”.").weak());
            return;
        };
        let selected = self.priv_sel.iter().filter(|s| **s).count();
        let selected_bytes: u64 = report
            .hits
            .iter()
            .zip(self.priv_sel.iter())
            .filter(|(_, s)| **s)
            .map(|(h, _)| h.size)
            .sum();
        summary_line(
            ui,
            &[
                format!("{} trace file(s)", report.hits.len()),
                format_bytes(report.total_bytes),
                format!("{} selected ({})", selected, format_bytes(selected_bytes)),
            ],
        );
        ui.horizontal_wrapped(|ui| {
            for (cat, (n, b)) in &report.by_category {
                ui.label(format!("{}: {} ({})", cat, n, format_bytes(*b)));
                ui.label("·");
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button("Select all").clicked() {
                self.priv_sel.iter_mut().for_each(|s| *s = true);
            }
            if ui.button("Select none").clicked() {
                self.priv_sel.iter_mut().for_each(|s| *s = false);
            }
            if ui.button(self.clean_button_label("Erase", selected)).clicked() {
                self.request(Pending::Privacy);
            }
        });
        ui.add_space(4.0);
        let shown = report.hits.len().min(1000);
        let hits: Vec<(PathBuf, u64, String, String)> = report
            .hits
            .iter()
            .take(shown)
            .map(|h| (h.path.clone(), h.size, h.category.clone(), h.browser_or_source.clone()))
            .collect();
        egui::ScrollArea::vertical().id_salt("priv_table").auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("priv_grid").striped(true).num_columns(4).spacing([12.0, 4.0]).show(ui, |ui| {
                for h in ["", "Size", "File", "Source"] {
                    ui.label(egui::RichText::new(h).strong());
                }
                ui.end_row();
                for (i, (path, size, category, source)) in hits.iter().enumerate() {
                    let mut on = self.priv_sel.get(i).copied().unwrap_or(false);
                    if ui.checkbox(&mut on, "").changed() {
                        if let Some(slot) = self.priv_sel.get_mut(i) {
                            *slot = on;
                        }
                    }
                    ui.label(format_bytes(*size));
                    ui.label(short_path(path, 62)).on_hover_text(format!("{}\n{}", path.display(), category));
                    ui.label(egui::RichText::new(source).weak());
                    ui.end_row();
                }
            });
        });
    }

    fn page_shred_encrypt(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "Privacy & Security — Shredder / Encryptor",
            "Shredding overwrites a file several times and then unlinks it. Encrypted files use the TJCleaner `.tjcenc` format (v2 detects wrong passwords).",
        );
        ui.heading("File Shredder");
        ui.label(egui::RichText::new("Irreversible. On SSDs no overwrite tool can guarantee physical erasure — the flash controller remaps blocks. Best for HDDs and for making casual recovery much harder.").weak());
        ui.horizontal(|ui| {
            ui.label("Path:");
            ui.add(egui::TextEdit::singleline(&mut self.shred_path).desired_width(420.0));
            ui.label("Passes:");
            ui.add(egui::DragValue::new(&mut self.shred_passes).range(1..=7));
        });
        if ui.button("Shred this file…").clicked() {
            if !self.execute {
                self.log("Shredder: tick “Execute deletions” in the header first (there is no dry-run for shredding), then confirm.");
            } else if self.shred_path.trim().is_empty() {
                self.log("Shredder: enter a file or folder path first.");
            } else {
                self.request_always(Pending::Shred);
            }
        }
        ui.add_space(10.0);
        ui.separator();
        ui.heading("File Encryptor");
        ui.label(egui::RichText::new("Encryption writes a NEW `.tjcenc` file and leaves the original in place — shred the original afterwards if you meant to replace it.").weak());
        ui.horizontal(|ui| {
            ui.label("Path:");
            ui.add(egui::TextEdit::singleline(&mut self.enc_path).desired_width(420.0));
        });
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.enc_decrypt, false, "Encrypt");
            ui.radio_value(&mut self.enc_decrypt, true, "Decrypt");
        });
        ui.horizontal(|ui| {
            ui.label("Password:");
            ui.add(egui::TextEdit::singleline(&mut self.enc_password).password(true).desired_width(260.0));
            if !self.enc_decrypt {
                ui.label("Repeat:");
                ui.add(egui::TextEdit::singleline(&mut self.enc_confirm).password(true).desired_width(260.0));
            }
        });
        if ui.button(if self.enc_decrypt { "Decrypt file" } else { "Encrypt file" }).clicked() {
            if self.enc_password.is_empty() {
                self.log("Encryptor: enter a password first.");
            } else if !self.enc_decrypt && self.enc_password != self.enc_confirm {
                self.log("Encryptor: the two passwords do not match — nothing was done.");
            } else if self.enc_path.trim().is_empty() {
                self.log("Encryptor: enter a path first.");
            } else {
                let path = PathBuf::from(self.enc_path.trim());
                let res = if self.enc_decrypt {
                    crypto::decrypt_file(&path, &self.enc_password)
                } else {
                    crypto::encrypt_file(&path, &self.enc_password)
                };
                match res {
                    Ok(out) => self.log(format!(
                        "{} -> {}",
                        if self.enc_decrypt { "Decrypted" } else { "Encrypted" },
                        out.display()
                    )),
                    Err(e) => self.log(format!("Encryptor failed: {:#}", e)),
                }
            }
        }
    }

    fn page_recover(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "File Undelete (Trash / Recycle Bin)",
            "Recovers deleted files that are still in your Trash / Recycle Bin — back to their original location (never overwriting: a `.restored-N` suffix is added if needed). Deep-scanning a formatted disk for long-gone files is a separate specialist job and is not faked here.",
        );
        ui.horizontal(|ui| {
            if ui.button("Scan Trash / Recycle Bin").clicked() {
                self.scan_trash_now();
            }
        });
        let selected = self.trash_sel.iter().filter(|s| **s).count();
        summary_line(
            ui,
            &[
                format!("{} recoverable item(s)", self.trash_items.len()),
                format!("{} selected", selected),
            ],
        );
        ui.horizontal(|ui| {
            if ui.button("Select all").clicked() {
                self.trash_sel.iter_mut().for_each(|s| *s = true);
            }
            if ui.button("Select none").clicked() {
                self.trash_sel.iter_mut().for_each(|s| *s = false);
            }
            if ui.button(format!("Restore selected ({})", selected)).clicked() {
                let items: Vec<DeletedItem> = self
                    .trash_items
                    .iter()
                    .zip(self.trash_sel.iter())
                    .filter(|(_, s)| **s)
                    .map(|(i, _)| DeletedItem {
                        path: i.path.clone(),
                        original_path: i.original_path.clone(),
                        deleted_at: i.deleted_at.clone(),
                        size: i.size,
                        source: i.source.clone(),
                    })
                    .collect();
                if items.is_empty() {
                    self.log("Recover: nothing selected.");
                } else {
                    let rep = recover::restore_items(&items, false, None);
                    self.log(clean_line("Restore", &rep));
                    self.scan_trash_now();
                }
            }
            if ui.button(self.clean_button_label("Purge permanently", selected)).clicked() {
                self.request(Pending::PurgeTrash);
            }
        });
        ui.add_space(4.0);
        if self.trash_items.is_empty() {
            ui.label(egui::RichText::new("Press “Scan” — or your Trash / Recycle Bin is already empty.").weak());
            return;
        }
        let rows: Vec<(PathBuf, PathBuf, u64, String)> = self
            .trash_items
            .iter()
            .map(|i| (i.original_path.clone(), i.path.clone(), i.size, i.deleted_at.clone()))
            .collect();
        egui::ScrollArea::vertical().id_salt("trash_table").auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("trash_grid").striped(true).num_columns(4).spacing([12.0, 4.0]).show(ui, |ui| {
                for h in ["", "Size", "Original location", "Deleted"] {
                    ui.label(egui::RichText::new(h).strong());
                }
                ui.end_row();
                for (i, (original, trashed, size, deleted)) in rows.iter().enumerate() {
                    let mut on = self.trash_sel.get(i).copied().unwrap_or(false);
                    if ui.checkbox(&mut on, "").changed() {
                        if let Some(slot) = self.trash_sel.get_mut(i) {
                            *slot = on;
                        }
                    }
                    ui.label(format_bytes(*size));
                    ui.label(short_path(original, 66)).on_hover_text(format!("{}\n(currently in {}…)", original.display(), short_path(trashed, 40)));
                    ui.label(egui::RichText::new(if deleted.is_empty() { "—" } else { deleted }).weak());
                    ui.end_row();
                }
            });
        });
    }

    fn page_duplicates(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "Duplicate Files Finder",
            "Finds identical files (SHA-256) under a folder. One copy per group is always kept; tick the rest to delete them. Copies are grouped by size first, so folders with different files scan fast.",
        );
        ui.horizontal(|ui| {
            ui.label("Root folder:");
            ui.add(egui::TextEdit::singleline(&mut self.dup_root).desired_width(360.0));
            if ui.button("Home").clicked() {
                if let Some(h) = tjcleaner_core::util::home_dir() {
                    self.dup_root = h.display().to_string();
                }
            }
            ui.label("Min size:");
            ui.add(egui::DragValue::new(&mut self.dup_min_kb).range(0..=1_000_000).suffix(" KB"));
        });
        ui.horizontal(|ui| {
            ui.label("Keep:");
            ui.radio_value(&mut self.dup_keep, KeepStrategy::ShortestPath, "Shortest path");
            ui.radio_value(&mut self.dup_keep, KeepStrategy::Newest, "Newest");
            ui.radio_value(&mut self.dup_keep, KeepStrategy::Oldest, "Oldest");
            if ui.button("Find duplicates").clicked() {
                self.scan_duplicates_now();
            }
        });
        let Some(report) = self.dup_report.clone() else {
            ui.label(egui::RichText::new("Press “Find duplicates”.").weak());
            return;
        };
        let marked = self.dup_sel.len();
        summary_line(
            ui,
            &[
                format!("{} group(s)", report.groups.len()),
                format!("{} wasted", format_bytes(report.wasted_bytes)),
                format!("{} file(s) scanned", report.scanned_files),
                format!("{} ticked for deletion", marked),
            ],
        );
        ui.horizontal(|ui| {
            if ui.button(self.clean_button_label("Delete ticked copies", marked)).clicked() {
                self.request(Pending::Duplicates);
            }
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical().id_salt("dup_groups").auto_shrink([false, false]).show(ui, |ui| {
            for (gi, g) in report.groups.iter().enumerate().take(200) {
                let keep = duplicates::keeper(g, self.dup_keep).clone();
                ui.label(
                    egui::RichText::new(format!(
                        "Group {} — {} × {} (SHA-256 {}…), {} wasted",
                        gi + 1,
                        format_bytes(g.size),
                        g.files.len(),
                        &g.hash[..12.min(g.hash.len())],
                        format_bytes(g.wasted_bytes)
                    ))
                    .strong(),
                );
                for f in &g.files {
                    let is_keep = *f == keep;
                    ui.horizontal(|ui| {
                        if is_keep {
                            ui.label(egui::RichText::new("KEEP").strong().color(egui::Color32::from_rgb(72, 180, 84)));
                            ui.label(short_path(f, 78)).on_hover_text(f.display().to_string());
                        } else {
                            let mut on = self.dup_sel.contains(f);
                            if ui.checkbox(&mut on, "").changed() {
                                if on {
                                    self.dup_sel.insert(f.clone());
                                } else {
                                    self.dup_sel.remove(f);
                                }
                            }
                            ui.label(short_path(f, 78)).on_hover_text(f.display().to_string());
                        }
                    });
                }
                ui.add_space(6.0);
            }
            if report.groups.len() > 200 {
                ui.label(format!("…and {} more group(s) (narrow the folder or raise Min size).", report.groups.len() - 200));
            }
        });
    }

    fn page_disk(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "Disk Tools",
            "See where the space went, hunt the biggest files, remove empty folders, or check a volume's health numbers.",
        );
        ui.horizontal(|ui| {
            ui.label("Root folder:");
            ui.add(egui::TextEdit::singleline(&mut self.disk_root).desired_width(360.0));
            if ui.button("Home").clicked() {
                if let Some(h) = tjcleaner_core::util::home_dir() {
                    self.disk_root = h.display().to_string();
                }
            }
        });
        ui.horizontal(|ui| {
            let views = [
                (DiskView::Analyze, "Space Analyzer"),
                (DiskView::Large, "Large Files"),
                (DiskView::Empty, "Empty Folders"),
                (DiskView::Check, "Disk Check"),
            ];
            for (view, label) in views {
                if ui.selectable_label(self.disk_view == view, label).clicked() {
                    self.disk_view = view;
                }
            }
        });
        ui.add_space(6.0);

        match self.disk_view {
            DiskView::Analyze => {
                if ui.button("Analyze").clicked() {
                    let root = PathBuf::from(self.disk_root.clone());
                    self.disk_rows = disk::analyze_disk(&root, 30);
                    self.log(format!("Disk analyzer: {} subfolder(s) under {}", self.disk_rows.len(), root.display()));
                }
                if self.disk_rows.is_empty() {
                    ui.label(egui::RichText::new("Press “Analyze”.").weak());
                } else {
                    let max = self.disk_rows.iter().map(|r| r.size_bytes).max().unwrap_or(1).max(1) as f32;
                    egui::ScrollArea::vertical().id_salt("disk_analyze").auto_shrink([false, false]).show(ui, |ui| {
                        for r in &self.disk_rows {
                            ui.horizontal(|ui| {
                                ui.label(short_path(&r.path, 52)).on_hover_text(r.path.display().to_string());
                                ui.add(
                                    egui::ProgressBar::new(r.size_bytes as f32 / max)
                                        .desired_width(260.0)
                                        .text(format_bytes(r.size_bytes)),
                                );
                                ui.label(format!("{} file(s)", r.file_count));
                            });
                        }
                    });
                }
            }
            DiskView::Large => {
                ui.horizontal(|ui| {
                    ui.label("At least:");
                    ui.add(egui::DragValue::new(&mut self.large_min_mb).range(1..=1_000_000).suffix(" MB"));
                    if ui.button("Find large files").clicked() {
                        let root = PathBuf::from(self.disk_root.clone());
                        self.large_rows = disk::find_large_files(&root, self.large_min_mb.saturating_mul(1024 * 1024), 100);
                        self.log(format!("Large files ≥ {} MB: {} found", self.large_min_mb, self.large_rows.len()));
                    }
                });
                if self.large_rows.is_empty() {
                    ui.label(egui::RichText::new("Press “Find large files”.").weak());
                } else {
                    let rows: Vec<(PathBuf, u64)> = self.large_rows.iter().map(|f| (f.path.clone(), f.size)).collect();
                    egui::ScrollArea::vertical().id_salt("disk_large").auto_shrink([false, false]).show(ui, |ui| {
                        egui::Grid::new("large_grid").striped(true).num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                            for h in ["Size", "File"] {
                                ui.label(egui::RichText::new(h).strong());
                            }
                            ui.end_row();
                            for (p, s) in &rows {
                                ui.label(format_bytes(*s));
                                ui.label(short_path(p, 74)).on_hover_text(p.display().to_string());
                                ui.end_row();
                            }
                        });
                    });
                }
            }
            DiskView::Empty => {
                ui.horizontal(|ui| {
                    if ui.button("Find empty folders").clicked() {
                        self.scan_empty_now();
                    }
                    let selected = self.empty_sel.iter().filter(|s| **s).count();
                    if ui.button(self.clean_button_label("Remove selected folders", selected)).clicked() {
                        self.request(Pending::EmptyFolders);
                    }
                });
                let selected = self.empty_sel.iter().filter(|s| **s).count();
                summary_line(ui, &[format!("{} empty folder(s)", self.empty_rows.len()), format!("{} selected", selected)]);
                let rows = self.empty_rows.clone();
                egui::ScrollArea::vertical().id_salt("disk_empty").auto_shrink([false, false]).show(ui, |ui| {
                    egui::Grid::new("empty_grid").striped(true).num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                        for h in ["", "Folder"] {
                            ui.label(egui::RichText::new(h).strong());
                        }
                        ui.end_row();
                        for (i, p) in rows.iter().enumerate() {
                            let mut on = self.empty_sel.get(i).copied().unwrap_or(false);
                            if ui.checkbox(&mut on, "").changed() {
                                if let Some(slot) = self.empty_sel.get_mut(i) {
                                    *slot = on;
                                }
                            }
                            ui.label(short_path(p, 78)).on_hover_text(p.display().to_string());
                            ui.end_row();
                        }
                    });
                });
            }
            DiskView::Check => {
                if ui.button("Run disk check").clicked() {
                    let root = PathBuf::from(self.disk_root.clone());
                    let r = disk::check_disk(&root);
                    self.log(format!(
                        "Disk check {}: {} scanned, {} unreadable, {} zero-byte",
                        root.display(),
                        r.scanned_files,
                        r.unreadable_entries,
                        r.zero_byte_files
                    ));
                    self.disk_check = Some(r);
                }
                if let Some(r) = &self.disk_check {
                    ui.add_space(4.0);
                    egui::Grid::new("disk_check_grid").num_columns(2).spacing([24.0, 5.0]).show(ui, |ui| {
                        let rows: [(&str, String); 6] = [
                            ("Path", r.path.display().to_string()),
                            ("Exists", if r.exists { "yes" } else { "NO" }.to_string()),
                            ("Capacity", fmt_opt_bytes(r.total_bytes)),
                            ("Used", fmt_opt_bytes(r.used_bytes)),
                            ("Free", fmt_opt_bytes(r.free_bytes)),
                            ("Files scanned", format!("{} ({} unreadable, {} zero-byte)", r.scanned_files, r.unreadable_entries, r.zero_byte_files)),
                        ];
                        for (k, v) in rows {
                            ui.label(egui::RichText::new(k).weak());
                            ui.label(egui::RichText::new(v).strong());
                            ui.end_row();
                        }
                    });
                    if let (Some(total), Some(free)) = (r.total_bytes, r.free_bytes) {
                        if total > 0 {
                            ui.add_space(4.0);
                            let used_frac = 1.0 - (free as f32 / total as f32);
                            ui.add(egui::ProgressBar::new(used_frac.clamp(0.0, 1.0)).desired_width(420.0).text(format!("{:.1}% used", used_frac * 100.0)));
                        }
                    }
                    for n in &r.notes {
                        ui.label(egui::RichText::new(n).weak());
                    }
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("This reports what the OS's own tools (chkdsk / fsck) should verify — TJCleaner never pretends to repair a filesystem itself.").weak());
                } else {
                    ui.label(egui::RichText::new("Press “Run disk check”.").weak());
                }
            }
        }
    }

    fn page_drivers(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "Drivers Manager",
            "Read-only inventory of loaded drivers from the OS itself (driverquery / /proc/modules / kextstat). Updating drivers is left to Windows Update / your distro — this page tells you exactly what is loaded.",
        );
        ui.horizontal(|ui| {
            if ui.button("Refresh drivers").clicked() || !self.driver_loaded {
                self.driver_list = drivers::list_drivers();
                self.driver_loaded = true;
                self.log(format!("Drivers: {} loaded entries", self.driver_list.len()));
            }
            ui.label("Filter:");
            ui.text_edit_singleline(&mut self.driver_filter);
        });
        let filter = self.driver_filter.to_lowercase();
        let rows: Vec<(String, String, String, String)> = self
            .driver_list
            .iter()
            .filter(|d| filter.is_empty() || d.name.to_lowercase().contains(&filter))
            .map(|d| (d.name.clone(), d.version.clone(), d.provider.clone(), d.state.clone()))
            .collect();
        summary_line(ui, &[format!("{} driver(s)", self.driver_list.len()), format!("{} shown", rows.len())]);
        egui::ScrollArea::vertical().id_salt("drivers_table").auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("drivers_grid").striped(true).num_columns(4).spacing([14.0, 4.0]).show(ui, |ui| {
                for h in ["Driver", "Version", "Provider / type", "State"] {
                    ui.label(egui::RichText::new(h).strong());
                }
                ui.end_row();
                for (name, version, provider, state) in &rows {
                    ui.label(name);
                    ui.label(if version.is_empty() { "—" } else { version });
                    ui.label(egui::RichText::new(if provider.is_empty() { "—" } else { provider }).weak());
                    ui.label(state);
                    ui.end_row();
                }
            });
        });
    }

    fn page_updates(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "Software Update",
            "Available updates reported by your OS's own package tool (winget / apt / dnf / pacman / softwareupdate). Apply updates with that tool — e.g. `winget upgrade --all` or `sudo apt upgrade`.",
        );
        ui.horizontal(|ui| {
            if ui.button("Check for updates").clicked() {
                self.upd_report = Some(updates::list_updates());
                if let Some(r) = &self.upd_report {
                    self.log(format!("Updates: {} available ({})", r.updates.len(), r.note));
                }
            }
        });
        let Some(report) = self.upd_report.clone() else {
            ui.label(egui::RichText::new("Press “Check for updates”.").weak());
            return;
        };
        ui.label(egui::RichText::new(&report.note).weak());
        summary_line(ui, &[format!("{} update(s) available", report.updates.len())]);
        let rows: Vec<(String, String, String)> = report
            .updates
            .iter()
            .map(|u| (
                u.name.clone(),
                format!("{} → {}", if u.current_version.is_empty() { "—" } else { &u.current_version }, u.available_version),
                u.source.clone(),
            ))
            .collect();
        egui::ScrollArea::vertical().id_salt("updates_table").auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("updates_grid").striped(true).num_columns(3).spacing([14.0, 4.0]).show(ui, |ui| {
                for h in ["Program", "Version", "Source"] {
                    ui.label(egui::RichText::new(h).strong());
                }
                ui.end_row();
                for (name, ver, source) in &rows {
                    ui.label(name);
                    ui.label(ver);
                    ui.label(egui::RichText::new(source).weak());
                    ui.end_row();
                }
            });
        });
    }

    fn page_restore(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "System Restore Points",
            "Restore points as reported by the OS (Windows System Restore, Timeshift snapshots on Linux, APFS local snapshots on macOS). Creating or deleting them is left to the OS tools on purpose.",
        );
        ui.horizontal(|ui| {
            if ui.button("Refresh").clicked() || self.restore_report.is_none() {
                self.restore_report = Some(restore::list_restore_points());
                if let Some(r) = &self.restore_report {
                    self.log(format!("Restore points: {} found. {}", r.points.len(), r.note));
                }
            }
        });
        let Some(report) = self.restore_report.clone() else { return };
        ui.label(egui::RichText::new(&report.note).weak());
        ui.add_space(4.0);
        let rows: Vec<(String, String, String, String)> = report
            .points
            .iter()
            .map(|p| (p.created.clone(), p.description.clone(), p.source.clone(), p.id.clone()))
            .collect();
        summary_line(ui, &[format!("{} restore point(s)", rows.len())]);
        egui::ScrollArea::vertical().id_salt("restore_table").auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("restore_grid").striped(true).num_columns(4).spacing([14.0, 4.0]).show(ui, |ui| {
                for h in ["Created", "Description", "Source", "ID"] {
                    ui.label(egui::RichText::new(h).strong());
                }
                ui.end_row();
                for (created, desc, source, id) in &rows {
                    ui.label(if created.is_empty() { "—" } else { created });
                    ui.label(desc);
                    ui.label(egui::RichText::new(source).weak()).on_hover_text(source.clone());
                    ui.label(egui::RichText::new(id).weak().small());
                    ui.end_row();
                }
            });
        });
    }

    fn page_schedule(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "Scheduled Maintenance",
            "Runs `tjcleaner oneclick --yes` weekly through your OS scheduler (Task Scheduler / crontab / LaunchAgent) — the feature other suites charge for as “Pro”.",
        );
        ui.horizontal(|ui| {
            if ui.button("Refresh status").clicked() || self.sched_status.is_none() {
                self.sched_status = Some(scheduler::status());
            }
            if ui.button("Install weekly maintenance").clicked() {
                match scheduler::install() {
                    Ok(msg) => self.log(msg),
                    Err(e) => self.log(format!("Schedule install failed: {:#}", e)),
                }
                self.sched_status = Some(scheduler::status());
            }
            if ui.button("Remove schedule…").clicked() {
                self.request_always(Pending::RemoveSchedule);
            }
        });
        ui.add_space(6.0);
        if let Some(s) = &self.sched_status {
            ui.horizontal(|ui| {
                if s.installed {
                    ui.label(egui::RichText::new("● INSTALLED").strong().color(egui::Color32::from_rgb(72, 180, 84)));
                } else {
                    ui.label(egui::RichText::new("● Not installed").strong().color(egui::Color32::from_rgb(232, 165, 40)));
                }
                ui.label(&s.detail);
            });
            ui.add_space(6.0);
            ui.label(egui::RichText::new("What would be installed:").strong());
            for line in &s.plan {
                ui.label(egui::RichText::new(line).monospace().small());
            }
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Note: the scheduled job runs the CLI binary (`tjcleaner oneclick --yes`) — make sure the CLI is on your PATH or the scheduled path still exists after updates.").weak());
        }
    }

    fn page_system(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "System Information",
            "Your machine at a glance. “Copy report” puts a plain-text summary on the clipboard for bug reports.",
        );
        ui.horizontal(|ui| {
            if ui.button("Refresh").clicked() || self.sys_info.is_none() {
                self.sys_info = Some(system_info::collect());
            }
            if ui.button("Copy report to clipboard").clicked() {
                if let Some(i) = &self.sys_info {
                    let text = format!(
                        "TJCleaner system report\nOS: {} {}\nKernel: {}\nArch: {}\nHostname: {}\nCPU: {} ({} logical)\nMemory: {} used of {} ({:.1}%)\nUptime: {}s",
                        i.os, i.os_version, i.kernel, i.arch, i.hostname, i.cpu_model, i.cpu_count,
                        format_bytes(i.memory.used_bytes), format_bytes(i.memory.total_bytes), i.memory.used_percent, i.uptime_secs
                    );
                    ui.ctx().copy_text(text);
                    self.log("System report copied to clipboard.");
                }
            }
        });
        let Some(info) = self.sys_info.clone() else {
            ui.label(egui::RichText::new("Loading…").weak());
            return;
        };
        ui.add_space(4.0);
        egui::Grid::new("sys_grid").num_columns(2).spacing([26.0, 6.0]).show(ui, |ui| {
            let rows: [(&str, String); 8] = [
                ("Operating system", format!("{} {}", info.os, info.os_version)),
                ("Kernel", info.kernel.clone()),
                ("Architecture", info.arch.clone()),
                ("Hostname", info.hostname.clone()),
                ("CPU", format!("{} ({} logical)", info.cpu_model, info.cpu_count)),
                ("Memory", format!("{} used of {} ({:.1}%)", format_bytes(info.memory.used_bytes), format_bytes(info.memory.total_bytes), info.memory.used_percent)),
                ("Swap", format!("{} used of {}", format_bytes(info.memory.swap_used_bytes), format_bytes(info.memory.swap_total_bytes))),
                ("Uptime", format!("{}s", info.uptime_secs)),
            ];
            for (k, v) in rows {
                ui.label(egui::RichText::new(k).weak());
                ui.label(egui::RichText::new(v).strong());
                ui.end_row();
            }
        });
        ui.add_space(6.0);
        let frac = (info.memory.used_percent / 100.0).clamp(0.0, 1.0);
        ui.add(egui::ProgressBar::new(frac).desired_width(420.0).text(format!("Memory {:.1}% used", info.memory.used_percent)));
    }

    // --------------------------------------------------------- confirm modal

    fn pending_text(&self, action: &Pending) -> (String, String) {
        match action {
            Pending::OneClickRepair => (
                "Confirm repair".to_string(),
                "Apply 1-Click repairs now?\n\nJunk files, registry issues (with backup), broken shortcuts and privacy caches will be cleaned for real.".to_string(),
            ),
            Pending::Junk => (
                "Confirm junk clean".to_string(),
                "Delete the selected junk files for real? This cannot be undone.".to_string(),
            ),
            Pending::Registry => (
                "Confirm registry clean".to_string(),
                "Clean the selected registry issues?\n\nA backup is written first and its location printed in the log.".to_string(),
            ),
            Pending::Shortcuts => (
                "Confirm shortcuts fix".to_string(),
                "Remove the selected broken shortcuts for real?".to_string(),
            ),
            Pending::Privacy => (
                "Confirm tracks erase".to_string(),
                "Erase the selected traces for real?".to_string(),
            ),
            Pending::Duplicates => (
                "Confirm duplicate deletion".to_string(),
                "Delete the ticked duplicate copies for real?\n\nThe keeper copy in each group is always kept.".to_string(),
            ),
            Pending::EmptyFolders => (
                "Confirm folder removal".to_string(),
                "Remove the selected empty folders for real?".to_string(),
            ),
            Pending::PurgeTrash => (
                "Confirm permanent deletion".to_string(),
                "Permanently delete the selected items from Trash / Recycle Bin?\n\nAfter this they can no longer be restored.".to_string(),
            ),
            Pending::Shred => (
                "Confirm shredding".to_string(),
                format!(
                    "Shred this file/folder now with {} pass(es)?\n\n{}\n\nThis overwrites and then deletes it. There is no undo.",
                    self.shred_passes, self.shred_path
                ),
            ),
            Pending::Kill(pid, name) => (
                "Confirm end process".to_string(),
                format!("End process {} (PID {})?\n\nUnsaved work in that program may be lost.{}", name, pid, if self.force_kill { "\nForce-kill (/F) is ON — the program gets no chance to save." } else { "" }),
            ),
            Pending::Uninstall(name) => (
                "Confirm uninstall".to_string(),
                format!("Run the uninstaller for '{}' now?\n\n{} may open its own uninstall wizard.", name, name),
            ),
            Pending::RemoveSchedule => (
                "Confirm schedule removal".to_string(),
                "Remove the weekly TJCleaner maintenance schedule?".to_string(),
            ),
        }
    }
}

// --------------------------------------------------------------------- App

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.booted {
            self.booted = true;
            // Each loader is panic-guarded: a platform-specific failure in
            // one core call degrades that panel instead of killing the app
            // before the window ever appears.
            let sys = guard("system info", system_info::collect);
            let mem = guard("memory status", memory::status);
            let startup = guard("startup list", startup::list_startup);
            let sched = guard("schedule status", scheduler::status);
            match sys {
                Some(v) => self.sys_info = Some(v),
                None => self.log("Warning: system information failed to load — see tjcleaner-gui-error.log in your temp folder."),
            }
            match mem {
                Some(v) => self.mem_snap = Some(v),
                None => self.log("Warning: memory status failed to load — see tjcleaner-gui-error.log."),
            }
            match startup {
                Some(v) => self.startup_items = v,
                None => self.log("Warning: startup list failed to load — open Startup Manager and press Refresh."),
            }
            if let Some(v) = sched {
                self.sched_status = Some(v);
            }
        }

        // Header
        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("TJCleaner");
                if let Some(score) = self.health_score {
                    ui.label("·");
                    ui.label(
                        egui::RichText::new(format!("Health {} ({})", score, self.health_grade))
                            .strong()
                            .color(score_color(score)),
                    );
                    ui.add(egui::ProgressBar::new(score as f32 / 100.0).desired_width(140.0));
                } else {
                    ui.label(egui::RichText::new("· Health: not scanned yet").weak());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut execute = self.execute;
                    if ui
                        .checkbox(&mut execute, "Execute deletions")
                        .on_hover_text("OFF (default): every Clean button is a dry-run preview.\nON: Clean buttons delete for real — after a confirmation dialog.")
                        .changed()
                    {
                        self.execute = execute;
                        self.log(if execute {
                            "Execute deletions: ON — destructive actions will ask for confirmation, then apply for real."
                        } else {
                            "Execute deletions: OFF — dry-run preview mode."
                        });
                    }
                    if self.execute {
                        ui.label(egui::RichText::new("LIVE MODE").strong().color(egui::Color32::from_rgb(222, 72, 60)));
                    } else {
                        ui.label(egui::RichText::new("SAFE MODE (dry-run)").strong().color(egui::Color32::from_rgb(72, 180, 84)));
                    }
                });
            });
        });

        // Sidebar
        egui::SidePanel::left("sidebar")
            .default_width(218.0)
            .width_range(180.0..=330.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().id_salt("sidebar_scroll").show(ui, |ui| {
                    group_label(ui, "Maintenance");
                    self.tab_button(ui, Tab::OneClick, "1-Click Maintenance");
                    self.tab_button(ui, Tab::Junk, "Disk Cleaner");
                    self.tab_button(ui, Tab::Registry, "Registry Cleaner");
                    self.tab_button(ui, Tab::Shortcuts, "Shortcuts Fixer");

                    group_label(ui, "Optimize & Improve");
                    self.tab_button(ui, Tab::Startup, "Startup Manager");
                    self.tab_button(ui, Tab::Uninstall, "Uninstall Manager");
                    self.tab_button(ui, Tab::ContextMenu, "Context Menu");
                    self.tab_button(ui, Tab::Memory, "Memory Optimizer");
                    self.tab_button(ui, Tab::Processes, "Process Manager");

                    group_label(ui, "Privacy & Security");
                    self.tab_button(ui, Tab::Privacy, "Tracks Eraser");
                    self.tab_button(ui, Tab::ShredEncrypt, "Shredder / Encryptor");
                    self.tab_button(ui, Tab::Recover, "File Undelete");

                    group_label(ui, "Files & Folders");
                    self.tab_button(ui, Tab::Duplicates, "Duplicate Finder");
                    self.tab_button(ui, Tab::Disk, "Disk Tools");

                    group_label(ui, "System Tools");
                    self.tab_button(ui, Tab::Drivers, "Drivers");
                    self.tab_button(ui, Tab::Updates, "Software Update");
                    self.tab_button(ui, Tab::Restore, "Restore Points");
                    self.tab_button(ui, Tab::Schedule, "Scheduled Maintenance");
                    self.tab_button(ui, Tab::System, "System Information");

                    ui.add_space(16.0);
                    ui.separator();
                    ui.label(
                        egui::RichText::new(format!(
                            "TJCleaner v{} — clean-room Rust reimplementation of the classic PC-maintenance toolbox. Not affiliated with Glarysoft.",
                            env!("CARGO_PKG_VERSION")
                        ))
                        .weak()
                        .small(),
                    );
                });
            });

        // Log console
        if self.show_log {
            egui::TopBottomPanel::bottom("log")
                .default_height(150.0)
                .resizable(true)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Log").strong());
                        if ui.small_button("Clear").clicked() {
                            self.log_lines.clear();
                        }
                        if ui.small_button("Hide").clicked() {
                            self.show_log = false;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new(format!("{} line(s)", self.log_lines.len())).weak().small());
                        });
                    });
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .id_salt("log_scroll")
                        .stick_to_bottom(true)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for line in &self.log_lines {
                                ui.label(egui::RichText::new(line).monospace().small());
                            }
                        });
                });
        }

        // Main pages
        egui::CentralPanel::default().show(ctx, |ui| {
            if !self.show_log && ui.small_button("Show log").clicked() {
                self.show_log = true;
            }
            match self.tab {
                Tab::OneClick => self.page_oneclick(ui),
                Tab::Junk => self.page_junk(ui),
                Tab::Registry => self.page_registry(ui),
                Tab::Shortcuts => self.page_shortcuts(ui),
                Tab::Startup => self.page_startup(ui),
                Tab::Uninstall => self.page_uninstall(ui),
                Tab::ContextMenu => self.page_context_menu(ui),
                Tab::Memory => self.page_memory(ui),
                Tab::Processes => self.page_processes(ui),
                Tab::Privacy => self.page_privacy(ui),
                Tab::ShredEncrypt => self.page_shred_encrypt(ui),
                Tab::Recover => self.page_recover(ui),
                Tab::Duplicates => self.page_duplicates(ui),
                Tab::Disk => self.page_disk(ui),
                Tab::Drivers => self.page_drivers(ui),
                Tab::Updates => self.page_updates(ui),
                Tab::Restore => self.page_restore(ui),
                Tab::Schedule => self.page_schedule(ui),
                Tab::System => self.page_system(ui),
            }
        });

        // Confirmation modal
        if self.pending.is_some() {
            let action = self.pending.clone().unwrap();
            let (title, body) = self.pending_text(&action);
            let mut confirmed = false;
            let mut cancelled = false;
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                cancelled = true;
            }
            egui::Window::new(title)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.set_min_width(360.0);
                    ui.label(body);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("Confirm").clicked() {
                            confirmed = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancelled = true;
                        }
                        ui.label(egui::RichText::new("(Esc cancels)").weak().small());
                    });
                });
            if confirmed {
                self.pending = None;
                self.run_pending(action);
            } else if cancelled {
                self.pending = None;
                self.log("Cancelled — nothing was changed.");
            }
        }
    }
}

// ---------------------------------------------------------- crash surface
// With the Windows subsystem there is no console to print errors to, so
// failures are written to %TEMP%\tjcleaner-gui-error.log and (for fatal
// startup errors) shown in a message box — never a silent no-op launch.

fn fatal_log_path() -> PathBuf {
    std::env::temp_dir().join("tjcleaner-gui-error.log")
}

fn write_fatal_log(msg: &str) {
    use std::io::Write;
    let line = format!("pid={} {}\n", std::process::id(), msg.replace('\n', " | "));
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(fatal_log_path())
    {
        let _ = f.write_all(line.as_bytes());
    }
}

#[cfg(windows)]
fn show_error_box(msg: &str) {
    extern "system" {
        fn MessageBoxW(
            hwnd: *mut std::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            utype: u32,
        ) -> i32;
    }
    let text: Vec<u16> = msg.encode_utf16().chain(std::iter::once(0)).collect();
    let caption: Vec<u16> = "TJCleaner".encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), 0x10);
    }
}

#[cfg(not(windows))]
fn show_error_box(msg: &str) {
    eprintln!("{}", msg);
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            s.to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "unknown panic".to_string()
        };
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_default();
        write_fatal_log(&format!("PANIC at {}: {}", loc, payload));
    }));
}

/// Run one startup loader under catch_unwind so a platform-specific panic
/// in the core degrades one panel instead of preventing launch entirely.
fn guard<T, F: FnOnce() -> T>(label: &str, f: F) -> Option<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(v) => Some(v),
        Err(_) => {
            write_fatal_log(&format!("recovered startup failure in: {}", label));
            None
        }
    }
}

fn main() -> eframe::Result<()> {
    install_panic_hook();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1300.0, 820.0])
            .with_min_inner_size([920.0, 620.0])
            .with_title("TJCleaner"),
        ..Default::default()
    };
    match eframe::run_native(
        "TJCleaner",
        options,
        Box::new(|_cc| Ok(Box::new(App::default()))),
    ) {
        Ok(()) => Ok(()),
        Err(e) => {
            write_fatal_log(&format!("STARTUP FAILED: {:?}", e));
            show_error_box(&format!(
                "TJCleaner could not start.\n\n{:?}\n\nDetails were written to:\n{}",
                e,
                fatal_log_path().display()
            ));
            Err(e)
        }
    }
}
