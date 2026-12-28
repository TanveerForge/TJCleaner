//! TJCleaner GUI — egui/eframe desktop front-end.
//! Sidebar mirrors the original suite's categories:
//!   1-Click Maintenance | Clean & Repair | Optimize & Improve |
//!   Privacy & Security  | Files & Folders | System Tools
//! The engine lives in `tjcleaner-core`; every scan button runs the
//! same code as the CLI. v1 runs scans synchronously on the UI thread
//! (fast for the default roots); the core API is thread-safe, so
//! background scanning can be layered on without engine changes.

use tjcleaner_core::context_menu;
use tjcleaner_core::crypto;
use tjcleaner_core::disk;
use tjcleaner_core::duplicates::{self, KeepStrategy};
use tjcleaner_core::junk;
use tjcleaner_core::memory;
use tjcleaner_core::oneclick;
use tjcleaner_core::privacy;
use tjcleaner_core::processes;
use tjcleaner_core::registry;
use tjcleaner_core::shortcuts;
use tjcleaner_core::shredder;
use tjcleaner_core::startup;
use tjcleaner_core::system_info;
use tjcleaner_core::util::{format_bytes, CleanReport};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    OneClick,
    Junk,
    Registry,
    Startup,
    Privacy,
    Duplicates,
    Disk,
    Memory,
    Processes,
    ShredEncrypt,
    System,
}

struct App {
    tab: Tab,
    output: String,
    /// When unchecked every "Clean" button is a dry-run.
    execute: bool,
    dup_root: String,
    disk_root: String,
    shred_path: String,
    shred_passes: u32,
    enc_path: String,
    enc_password: String,
    enc_decrypt: bool,
    health_line: String,
}

impl Default for App {
    fn default() -> Self {
        Self {
            tab: Tab::OneClick,
            output: "Welcome to tjcleaner.\nPress “Scan” in 1-Click Maintenance to assess PC health.".to_string(),
            execute: false,
            dup_root: ".".to_string(),
            disk_root: ".".to_string(),
            shred_path: String::new(),
            shred_passes: 3,
            enc_path: String::new(),
            enc_password: String::new(),
            enc_decrypt: false,
            health_line: "Health score: not scanned yet".to_string(),
        }
    }
}

fn clean_line(label: &str, rep: &CleanReport) -> String {
    format!(
        "{}: {} item(s) considered, {} deleted{}, freed {} {}\n",
        label,
        rep.items_considered,
        rep.deleted,
        if rep.dry_run { " would be (dry-run)" } else { "" },
        format_bytes(rep.freed_bytes),
        if rep.failed.is_empty() {
            String::new()
        } else {
            format!("\n  failures/warnings:\n{}", rep.failed.iter().map(|f| format!("    ! {}\n", f)).collect::<String>())
        }
    )
}

impl App {
    fn show(&mut self, text: String) {
        self.output = text;
    }

    fn tab_button(&mut self, ui: &mut egui::Ui, tab: Tab, label: &str) {
        let selected = self.tab == tab;
        if ui.selectable_label(selected, label).clicked() {
            self.tab = tab;
        }
    }

    fn scan_oneclick(&mut self) {
        let s = oneclick::run_oneclick_scan();
        self.health_line = format!("Health score: {} ({}) — scanned in {} ms", s.health_score, s.grade, s.duration_ms);
        let mut out = format!(
            "1-Click Maintenance\nHealth score: {} ({})\n\n",
            s.health_score, s.grade
        );
        for sec in &s.sections {
            out.push_str(&format!(
                "• {:<32} {:>6} item(s)  {:>12}  {}\n",
                sec.name,
                sec.items,
                if sec.bytes > 0 { format_bytes(sec.bytes) } else { "—".into() },
                sec.detail
            ));
        }
        out.push_str(&format!(
            "\nTotal fixable: {} item(s) ({})\nEnable “Execute” and press Repair to clean junk/registry/shortcuts/privacy caches. Startup items are reported only.",
            s.total_items,
            format_bytes(s.total_bytes)
        ));
        self.show(out);
    }

    fn repair_oneclick(&mut self) {
        match oneclick::run_oneclick_repair(!self.execute) {
            Ok(rep) => {
                let mut out = format!("1-Click repair (dry_run={})\n\n", !self.execute);
                out.push_str(&clean_line("Junk", &rep.junk));
                out.push_str(&clean_line("Registry", &rep.registry));
                if let Some(p) = &rep.registry_backup_path {
                    out.push_str(&format!("Registry backup: {}\n", p.display()));
                }
                out.push_str(&clean_line("Shortcuts", &rep.shortcuts));
                out.push_str(&clean_line("Privacy", &rep.privacy));
                for n in &rep.notes {
                    out.push_str(&format!("note: {}\n", n));
                }
                self.show(out);
            }
            Err(e) => self.show(format!("Repair failed: {:#}", e)),
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("TJCleaner utilities");
                ui.label("— a Rust PC-maintenance suite");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(&mut self.execute, "Execute deletions (off = dry-run)");
                });
            });
            ui.label(&self.health_line);
        });

        egui::SidePanel::left("sidebar").default_width(190.0).show(ctx, |ui| {
            ui.heading("Modules");
            ui.separator();
            self.tab_button(ui, Tab::OneClick, "① 1-Click Maintenance");
            self.tab_button(ui, Tab::Junk, "Disk Cleaner");
            self.tab_button(ui, Tab::Registry, "Registry Cleaner");
            self.tab_button(ui, Tab::Startup, "Startup Manager");
            self.tab_button(ui, Tab::Privacy, "Tracks Eraser");
            self.tab_button(ui, Tab::Duplicates, "Duplicate Finder");
            self.tab_button(ui, Tab::Disk, "Disk Analyzer / Large / Empty");
            self.tab_button(ui, Tab::Memory, "Memory Optimizer");
            self.tab_button(ui, Tab::Processes, "Process Manager");
            self.tab_button(ui, Tab::ShredEncrypt, "File Shredder / Encryptor");
            self.tab_button(ui, Tab::System, "System Info & Context Menu");
            ui.separator();
            ui.label("Clean-room Rust reimplementation.\nNot affiliated with Glarysoft.");
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            match self.tab {
                Tab::OneClick => {
                    ui.heading("1-Click Maintenance");
                    ui.horizontal(|ui| {
                        if ui.button("Scan for issues").clicked() {
                            self.scan_oneclick();
                        }
                        if ui.button("Repair problems").clicked() {
                            self.repair_oneclick();
                        }
                    });
                }
                Tab::Junk => {
                    ui.heading("Disk Cleaner — temporary/junk files");
                    ui.horizontal(|ui| {
                        if ui.button("Scan junk").clicked() {
                            let r = junk::scan_junk(0);
                            let mut out = format!("{} item(s), {} reclaimable\n\n", r.total_items, format_bytes(r.total_bytes));
                            for (c, (n, b)) in &r.by_category {
                                out.push_str(&format!("{:<28} {:>6}  {}\n", c, n, format_bytes(*b)));
                            }
                            self.show(out);
                        }
                        if ui.button("Clean junk").clicked() {
                            let r = junk::scan_junk(0);
                            let rep = junk::clean_junk(&r, !self.execute);
                            self.show(clean_line("Junk clean", &rep));
                        }
                    });
                }
                Tab::Registry => {
                    ui.heading("Registry Cleaner");
                    ui.label("Dead Run values + orphaned uninstall entries (Windows). Linux: dead desktop-entry references (renamed to .bak on clean).");
                    ui.horizontal(|ui| {
                        if ui.button("Scan registry").clicked() {
                            let r = registry::scan_registry();
                            let mut out = format!("{} issue(s)\n{}\n\n", r.issues.len(), r.platform_note);
                            for i in &r.issues {
                                out.push_str(&format!("[{}] {} = {}\n    {}\n", i.key, i.value_name, i.value_data, i.problem));
                            }
                            self.show(out);
                        }
                        if ui.button("Clean registry (backs up first)").clicked() {
                            let r = registry::scan_registry();
                            let backup = registry::default_backup_path();
                            match registry::clean_registry(&r, !self.execute, &backup) {
                                Ok(rep) => {
                                    let mut out = clean_line("Registry clean", &rep);
                                    if self.execute {
                                        out.push_str(&format!("Backup written to {}\n", backup.display()));
                                    }
                                    self.show(out);
                                }
                                Err(e) => self.show(format!("{:#}", e)),
                            }
                        }
                    });
                }
                Tab::Startup => {
                    ui.heading("Startup Manager");
                    if ui.button("List startup items").clicked() {
                        let items = startup::list_startup();
                        let mut out = format!("{} item(s)\n\n", items.len());
                        for i in &items {
                            out.push_str(&format!(
                                "[{}] {} — {}\n    {} ({})\n",
                                if i.enabled { "enabled " } else { "disabled" },
                                i.name,
                                i.location,
                                i.command,
                                i.kind
                            ));
                        }
                        out.push_str("\nDisable/enable from the CLI: `tjcleaner startup disable \"<name>\"`");
                        self.show(out);
                    }
                }
                Tab::Privacy => {
                    ui.heading("Tracks Eraser");
                    ui.horizontal(|ui| {
                        if ui.button("Scan traces").clicked() {
                            let r = privacy::scan_privacy();
                            let mut out = format!("{} trace file(s), {}\n\n", r.hits.len(), format_bytes(r.total_bytes));
                            for (c, (n, b)) in &r.by_category {
                                out.push_str(&format!("{:<48} {:>6}  {}\n", c, n, format_bytes(*b)));
                            }
                            out.push_str("\nHistory stores are preserved unless you use the CLI with --include-history.");
                            self.show(out);
                        }
                        if ui.button("Erase cache-type traces").clicked() {
                            let r = privacy::scan_privacy();
                            let rep = privacy::erase_privacy(&r, !self.execute, false);
                            self.show(clean_line("Tracks erase", &rep));
                        }
                    });
                }
                Tab::Duplicates => {
                    ui.heading("Duplicate Files Finder");
                    ui.horizontal(|ui| {
                        ui.label("Root folder:");
                        ui.text_edit_singleline(&mut self.dup_root);
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Find duplicates").clicked() {
                            let roots = vec![PathBuf::from(self.dup_root.clone())];
                            let r = duplicates::find_duplicates(&roots, 0);
                            let mut out = format!(
                                "{} group(s), {} wasted\n\n",
                                r.groups.len(),
                                format_bytes(r.wasted_bytes)
                            );
                            for g in &r.groups {
                                out.push_str(&format!("{} ×{} (sha256 {}…)\n", format_bytes(g.size), g.files.len(), &g.hash[..12.min(g.hash.len())]));
                                for f in &g.files {
                                    out.push_str(&format!("    {}\n", f.display()));
                                }
                            }
                            self.show(out);
                        }
                        if ui.button("Clean duplicates (keep shortest path)").clicked() {
                            let roots = vec![PathBuf::from(self.dup_root.clone())];
                            let r = duplicates::find_duplicates(&roots, 0);
                            let rep = duplicates::clean_duplicates(&r, KeepStrategy::ShortestPath, !self.execute);
                            self.show(clean_line("Duplicate clean", &rep));
                        }
                    });
                }
                Tab::Disk => {
                    ui.heading("Disk Space Analyzer / Large Files / Empty Folders");
                    ui.horizontal(|ui| {
                        ui.label("Root folder:");
                        ui.text_edit_singleline(&mut self.disk_root);
                    });
                    let root = PathBuf::from(self.disk_root.clone());
                    ui.horizontal(|ui| {
                        if ui.button("Analyze disk").clicked() {
                            let rows = disk::analyze_disk(&root, 25);
                            let mut out = format!("Disk usage under {}\n\n", root.display());
                            for r in &rows {
                                out.push_str(&format!("{:>14}  {:>7} files  {}\n", format_bytes(r.size_bytes), r.file_count, r.path.display()));
                            }
                            self.show(out);
                        }
                        if ui.button("Large files ≥100 MB").clicked() {
                            let rows = disk::find_large_files(&root, 100 * 1024 * 1024, 50);
                            let mut out = String::new();
                            for f in &rows {
                                out.push_str(&format!("{:>14}  {}\n", format_bytes(f.size), f.path.display()));
                            }
                            self.show(if out.is_empty() { "No files ≥ 100 MB.".into() } else { out });
                        }
                        if ui.button("Find empty folders").clicked() {
                            let rows = disk::find_empty_folders(&root);
                            let mut out = format!("{} empty folder(s)\n\n", rows.len());
                            for f in &rows {
                                out.push_str(&format!("{}\n", f.display()));
                            }
                            self.show(out);
                        }
                        if ui.button("Disk check").clicked() {
                            let r = disk::check_disk(&root);
                            self.show(format!(
                                "Disk check: {}\ncapacity: {} of {} used ({} free)\nscanned {} files, {} unreadable, {} zero-byte\n{}",
                                r.path.display(),
                                r.used_bytes.map(format_bytes).unwrap_or_else(|| "?".into()),
                                r.total_bytes.map(format_bytes).unwrap_or_else(|| "?".into()),
                                r.free_bytes.map(format_bytes).unwrap_or_else(|| "?".into()),
                                r.scanned_files,
                                r.unreadable_entries,
                                r.zero_byte_files,
                                r.notes.join("\n")
                            ));
                        }
                    });
                }
                Tab::Memory => {
                    ui.heading("Memory Optimizer");
                    ui.horizontal(|ui| {
                        if ui.button("Memory status").clicked() {
                            let s = memory::status();
                            self.show(format!(
                                "Total {} | Used {} ({:.1}%) | Available {}\nSwap {} / {}",
                                format_bytes(s.total_bytes),
                                format_bytes(s.used_bytes),
                                s.used_percent,
                                format_bytes(s.available_bytes),
                                format_bytes(s.swap_used_bytes),
                                format_bytes(s.swap_total_bytes)
                            ));
                        }
                        if ui.button("Optimize memory").clicked() {
                            let r = memory::optimize();
                            let mut out = String::new();
                            for a in &r.actions {
                                out.push_str(&format!("• {}\n", a));
                            }
                            for n in &r.notes {
                                out.push_str(&format!("note: {}\n", n));
                            }
                            out.push_str(&format!(
                                "\nUsed {} -> {} ({:.1}%)",
                                format_bytes(r.before.used_bytes),
                                format_bytes(r.after.used_bytes),
                                r.after.used_percent
                            ));
                            self.show(out);
                        }
                    });
                }
                Tab::Processes => {
                    ui.heading("Process Manager");
                    if ui.button("List processes (by memory)").clicked() {
                        let mut procs = processes::list_processes();
                        procs.sort_by_key(|p| std::cmp::Reverse(p.memory_bytes.unwrap_or(0)));
                        let mut out = format!("{} process(es)\n\n", procs.len());
                        for p in procs.iter().take(60) {
                            out.push_str(&format!(
                                "{:>7}  {:>12}  {:>6.1}%  {}\n",
                                p.pid,
                                p.memory_bytes.map(format_bytes).unwrap_or_else(|| "—".into()),
                                p.cpu_percent.unwrap_or(0.0),
                                p.name
                            ));
                        }
                        out.push_str("\nKill a process from the CLI: `tjcleaner processes kill <PID> --yes`");
                        self.show(out);
                    }
                }
                Tab::ShredEncrypt => {
                    ui.heading("File Shredder");
                    ui.label("Overwrites then unlinks. Needs the “Execute” checkbox. On SSDs no overwrite tool can guarantee physical erasure.");
                    ui.horizontal(|ui| {
                        ui.label("Path:");
                        ui.text_edit_singleline(&mut self.shred_path);
                        ui.label("Passes:");
                        ui.add(egui::Slider::new(&mut self.shred_passes, 1..=7));
                    });
                    if ui.button("Shred now").clicked() {
                        if !self.execute {
                            self.show("Refusing: tick “Execute deletions” first (the shredder has no dry-run).".to_string());
                        } else {
                            match shredder::shred_path(&PathBuf::from(self.shred_path.clone()), self.shred_passes) {
                                Ok(rep) => self.show(format!(
                                    "Shredded {} file(s) with {} pass(es).",
                                    rep.files_shredded, rep.passes
                                )),
                                Err(e) => self.show(format!("{:#}", e)),
                            }
                        }
                    }
                    ui.separator();
                    ui.heading("File Encryptor");
                    ui.horizontal(|ui| {
                        ui.label("Path:");
                        ui.text_edit_singleline(&mut self.enc_path);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Password:");
                        ui.add(egui::TextEdit::singleline(&mut self.enc_password).password(true));
                        ui.checkbox(&mut self.enc_decrypt, "Decrypt instead");
                    });
                    if ui.button("Run encryptor").clicked() {
                        if self.enc_password.is_empty() {
                            self.show("Enter a password first.".to_string());
                        } else {
                            let path = PathBuf::from(self.enc_path.clone());
                            let res = if self.enc_decrypt {
                                crypto::decrypt_file(&path, &self.enc_password)
                            } else {
                                crypto::encrypt_file(&path, &self.enc_password)
                            };
                            self.show(match res {
                                Ok(out) => format!("Done -> {}", out.display()),
                                Err(e) => format!("{:#}", e),
                            });
                        }
                    }
                }
                Tab::System => {
                    ui.heading("System Information");
                    ui.horizontal(|ui| {
                        if ui.button("Show system info").clicked() {
                            let i = system_info::collect();
                            self.show(format!(
                                "OS: {} {}\nKernel: {}\nArch: {}\nHostname: {}\nCPU: {} ({} logical)\nMemory: {} used of {} ({:.1}%)\nUptime: {}s",
                                i.os,
                                i.os_version,
                                i.kernel,
                                i.arch,
                                i.hostname,
                                i.cpu_model,
                                i.cpu_count,
                                format_bytes(i.memory.used_bytes),
                                format_bytes(i.memory.total_bytes),
                                i.memory.used_percent,
                                i.uptime_secs
                            ));
                        }
                        if ui.button("Context menu items").clicked() {
                            let r = context_menu::list_context_menu();
                            let mut out = format!("{} verb(s)\n{}\n\n", r.items.len(), r.note);
                            for it in &r.items {
                                out.push_str(&format!("[{}] {} — {} : {}\n", if it.disabled { "disabled" } else { "enabled " }, it.scope, it.verb, it.command));
                            }
                            self.show(out);
                        }
                        if ui.button("Broken shortcuts").clicked() {
                            let r = shortcuts::scan_shortcuts();
                            let mut out = format!("{} broken shortcut(s)\n\n", r.issues.len());
                            for i in &r.issues {
                                out.push_str(&format!("{} -> {} ({})\n", i.path.display(), i.target, i.problem));
                            }
                            self.show(out);
                        }
                    });
                }
            }

            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.monospace(&self.output);
            });
        });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1180.0, 760.0]),
        ..Default::default()
    };
    eframe::run_native(
        "TJCleaner utilities",
        options,
        Box::new(|_cc| Ok(Box::new(App::default()))),
    )
}
