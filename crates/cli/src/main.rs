//! TJCleaner CLI — one subcommand per Glary Utilities module.
//! Every destructive command is dry-run unless `--yes` is given.
//! Use `--json` on any command for machine-readable output.

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use tjcleaner_core::context_menu;
use tjcleaner_core::crypto;
use tjcleaner_core::disk;
use tjcleaner_core::drivers;
use tjcleaner_core::recover;
use tjcleaner_core::restore;
use tjcleaner_core::scheduler;
use tjcleaner_core::updates;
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
use tjcleaner_core::uninstall;
use tjcleaner_core::util::{format_bytes, CleanReport};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "tjcleaner",
    version,
    about = "TJCleaner — PC maintenance suite (Rust): junk/registry cleaners, startup & uninstall managers, memory optimizer, privacy eraser, disk & duplicate analyzers, shredder, 1-click care"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 1-Click Maintenance: scan everything, print health score.
    /// With --yes also repairs (junk, registry, shortcuts, privacy caches).
    #[command(name = "one-click", aliases = ["oneclick", "doctor"])]
    OneClick {
        /// Actually repair instead of only scanning
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        json: bool,
    },

    /// Disk Cleaner / Temporary Files Cleaner
    Junk {
        /// Actually delete (default: dry-run report only)
        #[arg(long)]
        yes: bool,
        /// Extra root to scan (repeatable)
        #[arg(long = "root")]
        roots: Vec<PathBuf>,
        /// Only files at least this many days old
        #[arg(long, default_value_t = 0)]
        min_age_days: u64,
        #[arg(long)]
        json: bool,
    },

    /// Registry Cleaner (backup is written before any change)
    Registry {
        #[arg(long)]
        yes: bool,
        /// Backup directory (default: ~/tjcleaner-backup-<timestamp>)
        #[arg(long)]
        backup: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },

    /// Shortcuts Fixer
    Shortcuts {
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        json: bool,
    },

    /// Startup Manager
    Startup {
        #[command(subcommand)]
        action: StartupAction,
    },

    /// Uninstall Manager
    Uninstall {
        #[command(subcommand)]
        action: UninstallAction,
    },

    /// Memory Optimizer
    Memory {
        #[command(subcommand)]
        action: MemoryAction,
        #[arg(long, global = true)]
        json: bool,
    },

    /// Tracks Eraser (privacy)
    Privacy {
        #[arg(long)]
        yes: bool,
        /// Also erase browser/shell history stores (default: cache-type traces only)
        #[arg(long)]
        include_history: bool,
        #[arg(long)]
        json: bool,
    },

    /// Duplicate Files Finder
    Duplicates {
        #[arg(long = "root", required = true)]
        roots: Vec<PathBuf>,
        #[arg(long, default_value_t = 0)]
        min_size_kb: u64,
        /// Actually delete duplicates (default: dry-run)
        #[arg(long)]
        yes: bool,
        #[arg(long, value_enum, default_value_t = Keep::ShortestPath)]
        keep: Keep,
        #[arg(long)]
        json: bool,
    },

    /// Disk Space Analyzer / Large Files / Empty Folders / Disk Repair
    Disk {
        #[command(subcommand)]
        action: DiskAction,
    },

    /// File Shredder (overwrite + unlink; requires --yes)
    Shred {
        paths: Vec<PathBuf>,
        #[arg(long, default_value_t = 3)]
        passes: u32,
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        json: bool,
    },

    /// File Encryptor (password via $TJCLEANER_PASSWORD or --password)
    Encrypt {
        path: PathBuf,
        #[arg(long)]
        decrypt: bool,
        #[arg(long, env = "TJCLEANER_PASSWORD")]
        password: Option<String>,
    },

    /// Process Manager
    Processes {
        #[command(subcommand)]
        action: ProcessAction,
    },

    /// Context Menu Manager (Windows)
    ContextMenu {
        #[arg(long)]
        json: bool,
    },

    /// Drivers Manager (read-only inventory)
    Drivers {
        #[arg(long)]
        json: bool,
    },

    /// Software Update checker (read-only list)
    #[command(name = "updates", aliases = ["update-check"])]
    Updates {
        #[arg(long)]
        json: bool,
    },

    /// System Restore points (read-only list)
    #[command(name = "restore", aliases = ["restore-points"])]
    Restore {
        #[arg(long)]
        json: bool,
    },

    /// File Undelete: restore items from Trash / Recycle Bin
    Recover {
        #[command(subcommand)]
        action: RecoverAction,
    },

    /// Schedule weekly 1-Click Maintenance
    Schedule {
        #[command(subcommand)]
        action: ScheduleAction,
    },

    /// System Information
    #[command(name = "sys-info", aliases = ["sysinfo"])]
    SysInfo {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum StartupAction {
    /// List startup entries
    List {
        #[arg(long)]
        json: bool,
    },
    /// Disable a startup entry by name
    Disable { name: String },
    /// Enable a previously disabled entry by name
    Enable { name: String },
}

#[derive(Subcommand)]
enum UninstallAction {
    List {
        #[arg(long)]
        json: bool,
    },
    /// Run the program's real uninstaller (Windows) — requires --yes
    Run {
        name: String,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum MemoryAction {
    Status,
    Optimize,
}

#[derive(Subcommand)]
enum DiskAction {
    /// Disk Space Analyzer: largest immediate subfolders
    Analyze {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long, default_value_t = 20)]
        top: usize,
        #[arg(long)]
        json: bool,
    },
    /// Large Files Finder
    Large {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long, default_value_t = 100)]
        min_mb: u64,
        #[arg(long, default_value_t = 50)]
        top: usize,
        #[arg(long)]
        json: bool,
    },
    /// Empty Folders Finder
    Empty {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        json: bool,
    },
    /// Disk Repair check (capacity + walk anomalies; OS fsck stays yours)
    Check {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum ProcessAction {
    List {
        /// Sort by: mem | cpu | pid
        #[arg(long, default_value = "mem")]
        sort: String,
        #[arg(long)]
        json: bool,
    },
    Kill {
        pid: u32,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum RecoverAction {
    /// List deleted items still in Trash / Recycle Bin
    List {
        #[arg(long)]
        json: bool,
    },
    /// Restore an item (by index from `list`, or all with --all). Dry-run unless --yes.
    Restore {
        /// Index from `recover list` (0-based)
        index: Option<usize>,
        #[arg(long)]
        all: bool,
        /// Restore into this folder instead of original locations
        #[arg(long)]
        dest: Option<PathBuf>,
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        json: bool,
    },
    /// Permanently delete trashed items. Dry-run unless --yes.
    Purge {
        /// Index from `recover list` (0-based)
        index: Option<usize>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum ScheduleAction {
    /// Show current schedule status
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Install weekly maintenance task
    Install,
    /// Remove weekly maintenance task
    Remove,
}

#[derive(Clone, Copy, ValueEnum)]
enum Keep {
    Newest,
    Oldest,
    ShortestPath,
}

impl From<Keep> for KeepStrategy {
    fn from(k: Keep) -> Self {
        match k {
            Keep::Newest => KeepStrategy::Newest,
            Keep::Oldest => KeepStrategy::Oldest,
            Keep::ShortestPath => KeepStrategy::ShortestPath,
        }
    }
}

fn print_json<T: serde::Serialize>(value: &T) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_string())
    );
}

fn print_clean(label: &str, rep: &CleanReport) {
    println!(
        "{}: {} — {} item(s), {} deleted{}, freed {}",
        label,
        if rep.dry_run { "DRY-RUN (pass --yes to apply)" } else { "done" },
        rep.items_considered,
        rep.deleted,
        if rep.dry_run { " would be" } else { "" },
        format_bytes(rep.freed_bytes)
    );
    for f in &rep.failed {
        println!("  ! {}", f);
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::OneClick { yes, json } => cmd_oneclick(yes, json),
        Command::Junk { yes, roots, min_age_days, json } => cmd_junk(yes, roots, min_age_days, json),
        Command::Registry { yes, backup, json } => cmd_registry(yes, backup, json),
        Command::Shortcuts { yes, json } => cmd_shortcuts(yes, json),
        Command::Startup { action } => cmd_startup(action),
        Command::Uninstall { action } => cmd_uninstall(action),
        Command::Memory { action, json } => cmd_memory(action, json),
        Command::Privacy { yes, include_history, json } => cmd_privacy(yes, include_history, json),
        Command::Duplicates { roots, min_size_kb, yes, keep, json } => {
            cmd_duplicates(roots, min_size_kb, yes, keep, json)
        }
        Command::Disk { action } => cmd_disk(action),
        Command::Shred { paths, passes, yes, json } => cmd_shred(paths, passes, yes, json),
        Command::Encrypt { path, decrypt, password } => cmd_encrypt(path, decrypt, password),
        Command::Processes { action } => cmd_processes(action),
        Command::ContextMenu { json } => cmd_context_menu(json),
        Command::SysInfo { json } => cmd_sysinfo(json),
        Command::Drivers { json } => cmd_drivers(json),
        Command::Updates { json } => cmd_updates(json),
        Command::Restore { json } => cmd_restore(json),
        Command::Recover { action } => cmd_recover(action),
        Command::Schedule { action } => cmd_schedule(action),
    }
}

fn cmd_oneclick(yes: bool, json: bool) -> Result<()> {
    if yes {
        // In --yes mode the CLI is the explicit confirmation.
        let rep = oneclick::run_oneclick_repair(false)?;
        if json {
            print_json(&rep);
            return Ok(());
        }
        let s = &rep.scan;
        println!("1-Click Maintenance — health score: {} ({}) in {} ms", s.health_score, s.grade, s.duration_ms);
        for sec in &s.sections {
            println!(
                "  {:<34} {:>6} item(s)  {:>12}  {}",
                sec.name,
                sec.items,
                if sec.bytes > 0 { format_bytes(sec.bytes) } else { "—".to_string() },
                sec.detail
            );
        }
        print_clean("Junk", &rep.junk);
        print_clean("Registry", &rep.registry);
        if let Some(p) = &rep.registry_backup_path {
            println!("  registry backup: {}", p.display());
        }
        print_clean("Shortcuts", &rep.shortcuts);
        print_clean("Privacy", &rep.privacy);
        for n in &rep.notes {
            println!("  note: {}", n);
        }
        return Ok(());
    }
    let s = oneclick::run_oneclick_scan();
    if json {
        print_json(&s);
        return Ok(());
    }
    println!("1-Click Maintenance scan (dry-run — add --yes to repair)");
    println!("Health score: {} ({})  |  scanned in {} ms", s.health_score, s.grade, s.duration_ms);
    for sec in &s.sections {
        println!(
            "  {:<34} {:>6} item(s)  {:>12}  {}",
            sec.name,
            sec.items,
            if sec.bytes > 0 { format_bytes(sec.bytes) } else { "—".to_string() },
            sec.detail
        );
    }
    println!("Total fixable items: {} ({})", s.total_items, format_bytes(s.total_bytes));
    println!("Re-run with --yes to repair junk, registry, shortcuts and privacy caches.");
    Ok(())
}

fn cmd_junk(yes: bool, roots: Vec<PathBuf>, min_age_days: u64, json: bool) -> Result<()> {
    let report = if roots.is_empty() {
        junk::scan_junk(min_age_days)
    } else {
        junk::scan_junk_in(&roots, "Custom root", min_age_days)
    };
    if json && !yes {
        print_json(&report);
        return Ok(());
    }
    if !json {
        println!(
            "Junk scan: {} item(s), {} reclaimable (min-age {}d)",
            report.total_items,
            format_bytes(report.total_bytes),
            min_age_days
        );
        for (cat, (count, bytes)) in &report.by_category {
            println!("  {:<28} {:>6} item(s)  {}", cat, count, format_bytes(*bytes));
        }
        for hit in report.hits.iter().take(15) {
            println!("    {}  ({})", format_bytes(hit.size), hit.path.display());
        }
        if report.hits.len() > 15 {
            println!("    … and {} more", report.hits.len() - 15);
        }
    }
    let rep = junk::clean_junk(&report, !yes);
    if json {
        print_json(&rep);
    } else {
        print_clean("Junk clean", &rep);
    }
    Ok(())
}

fn cmd_registry(yes: bool, backup: Option<PathBuf>, json: bool) -> Result<()> {
    let report = registry::scan_registry();
    if json && !yes {
        print_json(&report);
        return Ok(());
    }
    if !json {
        println!("Registry scan: {} issue(s)", report.issues.len());
        println!("  {}", report.platform_note);
        for issue in report.issues.iter().take(25) {
            println!("  [{}] {} = {}  — {}", issue.key, issue.value_name, issue.value_data, issue.problem);
        }
        if report.issues.len() > 25 {
            println!("  … and {} more", report.issues.len() - 25);
        }
    }
    let backup_path = backup.unwrap_or_else(registry::default_backup_path);
    let rep = registry::clean_registry(&report, !yes, &backup_path)?;
    if json {
        print_json(&rep);
    } else {
        print_clean("Registry clean", &rep);
        if yes && !report.issues.is_empty() {
            println!("  backup written to {}", backup_path.display());
        }
    }
    Ok(())
}

fn cmd_shortcuts(yes: bool, json: bool) -> Result<()> {
    let report = shortcuts::scan_shortcuts();
    if json && !yes {
        print_json(&report);
        return Ok(());
    }
    if !json {
        println!("Shortcuts scan: {} broken shortcut(s)", report.issues.len());
        for issue in report.issues.iter().take(25) {
            println!("  {} -> {}  ({})", issue.path.display(), issue.target, issue.problem);
        }
    }
    let rep = shortcuts::clean_shortcuts(&report, !yes);
    if json {
        print_json(&rep);
    } else {
        print_clean("Shortcuts clean", &rep);
    }
    Ok(())
}

fn cmd_startup(action: StartupAction) -> Result<()> {
    match action {
        StartupAction::List { json } => {
            let items = startup::list_startup();
            if json {
                print_json(&items);
                return Ok(());
            }
            println!("Startup Manager: {} item(s)", items.len());
            for i in &items {
                println!(
                    "  [{}] {:<36} {:<28} {}",
                    if i.enabled { "enabled " } else { "disabled" },
                    i.name,
                    i.location,
                    i.command
                );
            }
            Ok(())
        }
        StartupAction::Disable { name } => {
            let msg = startup::set_startup_enabled(&name, false)?;
            println!("{}", msg);
            Ok(())
        }
        StartupAction::Enable { name } => {
            let msg = startup::set_startup_enabled(&name, true)?;
            println!("{}", msg);
            Ok(())
        }
    }
}

fn cmd_uninstall(action: UninstallAction) -> Result<()> {
    match action {
        UninstallAction::List { json } => {
            let programs = uninstall::list_installed();
            if json {
                print_json(&programs);
                return Ok(());
            }
            println!("Installed programs: {}", programs.len());
            for p in &programs {
                let size = p
                    .estimated_size_bytes
                    .map(format_bytes)
                    .unwrap_or_else(|| "—".to_string());
                println!(
                    "  {:<44} {:<16} {:>10}  {}",
                    p.name,
                    if p.version.is_empty() { "—".to_string() } else { p.version.clone() },
                    size,
                    p.publisher
                );
            }
            Ok(())
        }
        UninstallAction::Run { name, yes } => {
            if !yes {
                anyhow::bail!("refusing to uninstall '{}' without --yes", name);
            }
            let msg = uninstall::uninstall_program(&name)?;
            println!("{}", msg);
            Ok(())
        }
    }
}

fn cmd_memory(action: MemoryAction, json: bool) -> Result<()> {
    match action {
        MemoryAction::Status => {
            let s = memory::status();
            if json {
                print_json(&s);
            } else {
                println!(
                    "Memory: {} used of {} ({:.1}%) — {} available | swap {} / {}",
                    format_bytes(s.used_bytes),
                    format_bytes(s.total_bytes),
                    s.used_percent,
                    format_bytes(s.available_bytes),
                    format_bytes(s.swap_used_bytes),
                    format_bytes(s.swap_total_bytes)
                );
            }
            Ok(())
        }
        MemoryAction::Optimize => {
            let rep = memory::optimize();
            if json {
                print_json(&rep);
            } else {
                for a in &rep.actions {
                    println!("  {}", a);
                }
                for n in &rep.notes {
                    println!("  note: {}", n);
                }
                println!(
                    "Used before {} -> after {} ({:.1}%)",
                    format_bytes(rep.before.used_bytes),
                    format_bytes(rep.after.used_bytes),
                    rep.after.used_percent
                );
            }
            Ok(())
        }
    }
}

fn cmd_privacy(yes: bool, include_history: bool, json: bool) -> Result<()> {
    let report = privacy::scan_privacy();
    if json && !yes {
        print_json(&report);
        return Ok(());
    }
    if !json {
        println!(
            "Tracks scan: {} trace file(s), {}",
            report.hits.len(),
            format_bytes(report.total_bytes)
        );
        for (cat, (count, bytes)) in &report.by_category {
            println!("  {:<48} {:>6} item(s)  {}", cat, count, format_bytes(*bytes));
        }
    }
    let rep = privacy::erase_privacy(&report, !yes, include_history);
    if json {
        print_json(&rep);
    } else {
        print_clean("Tracks erase", &rep);
    }
    Ok(())
}

fn cmd_duplicates(roots: Vec<PathBuf>, min_size_kb: u64, yes: bool, keep: Keep, json: bool) -> Result<()> {
    let report = duplicates::find_duplicates(&roots, min_size_kb * 1024);
    if json && !yes {
        print_json(&report);
        return Ok(());
    }
    if !json {
        println!(
            "Duplicate scan: {} file(s) scanned, {} group(s), {} wasted",
            report.scanned_files,
            report.groups.len(),
            format_bytes(report.wasted_bytes)
        );
        for g in report.groups.iter().take(20) {
            println!("  {} x{}  sha256:{}…  wasted {}", format_bytes(g.size), g.files.len(), &g.hash[..12.min(g.hash.len())], format_bytes(g.wasted_bytes));
            for f in &g.files {
                println!("      {}", f.display());
            }
        }
    }
    let rep = duplicates::clean_duplicates(&report, keep.into(), !yes);
    if json {
        print_json(&rep);
    } else {
        print_clean("Duplicate clean", &rep);
    }
    Ok(())
}

fn cmd_disk(action: DiskAction) -> Result<()> {
    match action {
        DiskAction::Analyze { root, top, json } => {
            let rows = disk::analyze_disk(&root, top);
            if json {
                print_json(&rows);
            } else {
                println!("Disk Space Analyzer: {}", root.display());
                for r in &rows {
                    println!("  {:>14}  {:>7} files  {}", format_bytes(r.size_bytes), r.file_count, r.path.display());
                }
            }
            Ok(())
        }
        DiskAction::Large { root, min_mb, top, json } => {
            let rows = disk::find_large_files(&root, min_mb * 1024 * 1024, top);
            if json {
                print_json(&rows);
            } else {
                println!("Large files (>= {} MB) under {}:", min_mb, root.display());
                for f in &rows {
                    println!("  {:>14}  {}", format_bytes(f.size), f.path.display());
                }
            }
            Ok(())
        }
        DiskAction::Empty { root, yes, json } => {
            let folders = disk::find_empty_folders(&root);
            if json && !yes {
                print_json(&folders);
                return Ok(());
            }
            if !json {
                println!("Empty folders under {}: {}", root.display(), folders.len());
                for f in folders.iter().take(25) {
                    println!("  {}", f.display());
                }
            }
            let rep = disk::clean_empty_folders(&folders, !yes);
            if json {
                print_json(&rep);
            } else {
                print_clean("Empty folder clean", &rep);
            }
            Ok(())
        }
        DiskAction::Check { root, json } => {
            let rep = disk::check_disk(&root);
            if json {
                print_json(&rep);
            } else {
                println!("Disk check: {}", rep.path.display());
                println!(
                    "  capacity: {} of {} used ({} free)",
                    rep.used_bytes.map(format_bytes).unwrap_or_else(|| "?".into()),
                    rep.total_bytes.map(format_bytes).unwrap_or_else(|| "?".into()),
                    rep.free_bytes.map(format_bytes).unwrap_or_else(|| "?".into())
                );
                println!(
                    "  scanned {} files, {} unreadable, {} zero-byte",
                    rep.scanned_files, rep.unreadable_entries, rep.zero_byte_files
                );
                for n in &rep.notes {
                    println!("  note: {}", n);
                }
            }
            Ok(())
        }
    }
}

fn cmd_shred(paths: Vec<PathBuf>, passes: u32, yes: bool, json: bool) -> Result<()> {
    if paths.is_empty() {
        anyhow::bail!("give at least one path to shred");
    }
    if !yes {
        anyhow::bail!("refusing to shred without --yes ({} pass(es))", passes);
    }
    let mut reports = Vec::new();
    for p in &paths {
        let rep = shredder::shred_path(p, passes).with_context(|| format!("shredding {}", p.display()))?;
        if !json {
            println!(
                "Shredded {} ({} file(s), {} overwrite pass(es))",
                p.display(),
                rep.files_shredded,
                rep.passes
            );
        }
        reports.push(rep);
    }
    if json {
        print_json(&reports);
    }
    Ok(())
}

fn cmd_encrypt(path: PathBuf, decrypt: bool, password: Option<String>) -> Result<()> {
    let password = password
        .filter(|p| !p.is_empty())
        .context("password required: use --password or $TJCLEANER_PASSWORD")?;
    if decrypt {
        let out = crypto::decrypt_file(&path, &password)?;
        println!("Decrypted -> {}", out.display());
    } else {
        let out = crypto::encrypt_file(&path, &password)?;
        println!("Encrypted -> {} (original left in place; shred it if you meant to replace it)", out.display());
    }
    Ok(())
}

fn cmd_processes(action: ProcessAction) -> Result<()> {
    match action {
        ProcessAction::List { sort, json } => {
            let mut procs = processes::list_processes();
            match sort.as_str() {
                "cpu" => procs.sort_by(|a, b| {
                    b.cpu_percent
                        .partial_cmp(&a.cpu_percent)
                        .unwrap_or(std::cmp::Ordering::Equal)
                }),
                "pid" => procs.sort_by_key(|p| p.pid),
                _ => procs.sort_by_key(|p| std::cmp::Reverse(p.memory_bytes.unwrap_or(0))),
            }
            if json {
                print_json(&procs);
                return Ok(());
            }
            println!("Processes: {} (sorted by {})", procs.len(), sort);
            println!("  {:>7} {:>12} {:>8}  {}", "PID", "MEMORY", "CPU%", "NAME");
            for p in procs.iter().take(40) {
                println!(
                    "  {:>7} {:>12} {:>7.1}  {}",
                    p.pid,
                    p.memory_bytes.map(format_bytes).unwrap_or_else(|| "—".into()),
                    p.cpu_percent.unwrap_or(0.0),
                    p.name
                );
            }
            Ok(())
        }
        ProcessAction::Kill { pid, force, yes } => {
            if !yes {
                anyhow::bail!("refusing to kill PID {} without --yes", pid);
            }
            let msg = processes::kill_process(pid, force)?;
            println!("{}", msg);
            Ok(())
        }
    }
}

fn cmd_context_menu(json: bool) -> Result<()> {
    let report = context_menu::list_context_menu();
    if json {
        print_json(&report);
    } else {
        println!("Context Menu Manager: {} verb(s)", report.items.len());
        for i in &report.items {
            println!(
                "  [{}] {:<22} {:<28} {}",
                if i.disabled { "disabled" } else { "enabled " },
                i.scope,
                i.verb,
                i.command
            );
        }
        if !report.note.is_empty() {
            println!("  note: {}", report.note);
        }
    }
    Ok(())
}

fn cmd_sysinfo(json: bool) -> Result<()> {
    let info = system_info::collect();
    if json {
        print_json(&info);
        return Ok(());
    }
    println!("System Information");
    println!("  OS:        {} {}", info.os, info.os_version);
    println!("  Kernel:    {}", info.kernel);
    println!("  Arch:      {}", info.arch);
    println!("  Hostname:  {}", info.hostname);
    println!("  CPU:       {} ({} logical)", info.cpu_model, info.cpu_count);
    println!(
        "  Memory:    {} used of {} ({:.1}%)",
        format_bytes(info.memory.used_bytes),
        format_bytes(info.memory.total_bytes),
        info.memory.used_percent
    );
    println!("  Uptime:    {}s", info.uptime_secs);
    Ok(())
}

fn cmd_drivers(json: bool) -> Result<()> {
    let list = drivers::list_drivers();
    if json {
        print_json(&list);
        return Ok(());
    }
    println!("Drivers ({} loaded)", list.len());
    for d in &list {
        let ver = if d.version.is_empty() { "-".to_string() } else { d.version.clone() };
        println!("  {:<32} {:<18} {:<10} {}", d.name, ver, d.state, d.provider);
    }
    if list.is_empty() {
        println!("  (none listed — tool unavailable on this platform)");
    }
    Ok(())
}

fn cmd_updates(json: bool) -> Result<()> {
    let report = updates::list_updates();
    if json {
        print_json(&report);
        return Ok(());
    }
    println!("Software updates ({})", report.note);
    if report.updates.is_empty() {
        println!("  Everything is up to date (or no checker available).");
    }
    for u in &report.updates {
        println!(
            "  {:<28} {} -> {}",
            u.name,
            if u.current_version.is_empty() { "-".to_string() } else { u.current_version.clone() },
            u.available_version
        );
    }
    Ok(())
}

fn cmd_restore(json: bool) -> Result<()> {
    let report = restore::list_restore_points();
    if json {
        print_json(&report);
        return Ok(());
    }
    println!("Restore points ({})", report.note);
    if report.points.is_empty() {
        println!("  No restore points found.");
    }
    for pt in &report.points {
        println!("  {}  {}  {}", pt.created, pt.id, pt.description);
    }
    Ok(())
}

fn select_recovered(items: &[recover::DeletedItem], index: Option<usize>, all: bool) -> Result<Vec<recover::DeletedItem>> {
    if all {
        return Ok(items.to_vec());
    }
    let idx = index.context("specify an index (see `recover list`) or --all")?;
    items
        .get(idx)
        .map(|i| vec![i.clone()])
        .ok_or_else(|| anyhow::anyhow!("index {} out of range ({} item(s) in trash)", idx, items.len()))
}

fn cmd_recover(action: RecoverAction) -> Result<()> {
    match action {
        RecoverAction::List { json } => {
            let items = recover::scan_deleted();
            if json {
                print_json(&items);
                return Ok(());
            }
            println!("Deleted items still recoverable ({}):", items.len());
            for (i, it) in items.iter().enumerate() {
                println!(
                    "  [{}] {:>10}  deleted {}  {}",
                    i,
                    format_bytes(it.size),
                    if it.deleted_at.is_empty() { "-".to_string() } else { it.deleted_at.clone() },
                    it.original_path.display()
                );
            }
            if items.is_empty() {
                println!("  Trash / Recycle Bin is empty — nothing to recover.");
            }
            Ok(())
        }
        RecoverAction::Restore { index, all, dest, yes, json } => {
            let items = recover::scan_deleted();
            let selected = select_recovered(&items, index, all)?;
            let rep = recover::restore_items(&selected, !yes, dest.as_deref());
            if json {
                print_json(&rep);
            } else {
                print_clean("Restore", &rep);
            }
            Ok(())
        }
        RecoverAction::Purge { index, all, yes, json } => {
            let items = recover::scan_deleted();
            let selected = select_recovered(&items, index, all)?;
            let rep = recover::permanently_delete(&selected, !yes);
            if json {
                print_json(&rep);
            } else {
                print_clean("Purge", &rep);
            }
            Ok(())
        }
    }
}

fn cmd_schedule(action: ScheduleAction) -> Result<()> {
    match action {
        ScheduleAction::Status { json } => {
            let s = scheduler::status();
            if json {
                print_json(&s);
                return Ok(());
            }
            println!("Scheduled maintenance: {}", if s.installed { "INSTALLED" } else { "not installed" });
            println!("  {}", s.detail);
            println!("  Plan: {}", s.plan.join(" ; "));
            Ok(())
        }
        ScheduleAction::Install => {
            println!("{}", scheduler::install()?);
            Ok(())
        }
        ScheduleAction::Remove => {
            println!("{}", scheduler::remove()?);
            Ok(())
        }
    }
}
