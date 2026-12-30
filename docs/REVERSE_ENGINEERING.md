# Reverse-engineering notes: Glary Utilities (Glarysoft) → tjcleaner

Method: **clean-room**. We only used (a) the public website
<https://www.glarysoft.com/> and its public feature descriptions/marketing
copy, and (b) general knowledge of how Windows maintenance utilities work
(registry Run keys, Uninstall keys, temp locations, working-set APIs…).
No binary was disassembled, no strings/resources extracted, no code or
assets copied. The result is an independent Rust implementation whose
*module layout and user-visible behaviour* correspond to the original's.

## What the original is (from its own site)

Glary Utilities 6 (site says v6.52, “over 20 tools”, “1-Click
Maintenance” headline) — a Windows all-in-one PC cleaner/optimiser.
Its sidebar organises tools as:

- **1-Click Maintenance** — one scan over: Registry Cleaner, Shortcuts
  Fixer, Disk Repair, Tracks Eraser, Temporary Files Cleaner,
  Startup Manager; then one “Repair” pass.
- **Clean Up & Repair** — Disk Cleaner, Registry Cleaner, Shortcuts
  Fixer, Uninstall Manager.
- **Optimize & Improve** — Startup Manager, Memory Optimizer,
  Context Menu Manager, Registry Defrag.
- **Privacy & Security** — Tracks Eraser, File Shredder, File
  Encryptor, File Undelete.
- **Files & Folders** — Disk Space Analyzer, Duplicate Files Finder,
  Empty Folders Finder, Large Files Finder (in various versions).
- **System Tools** — System Information, Process Manager, System
  Restore, Drivers Manager, Disk Partition Recovery, Software Update,
  scheduled tasks/auto-maintenance (Pro upsell).

## Module-by-module mapping to tjcleaner

| Original module | How we reimplemented it | File |
|---|---|---|
| 1-Click Maintenance | Sequential scan of junk+registry+shortcuts+privacy+startup, documented health-score formula, then a repair pass (startup = report-only) | `oneclick.rs` |
| Disk Cleaner | Rule-based scan of OS temp/cache/log/thumbnail/trash roots, categorised hits, age filter, dry-run default | `junk.rs` |
| Registry Cleaner | Windows: enumerate `Run`/`RunOnce` values + `Uninstall` subkeys, flag targets that no longer exist, `reg export` backup, delete only flagged values/keys. Linux equivalent: `.desktop` files whose `Exec` is dead → renamed `.bak` (reversible) | `registry.rs` |
| Shortcuts Fixer | Linux/macOS: broken symlinks + dead `Exec`. Windows: zero-byte `.lnk`, empty `.url`. (Parsing `.lnk` target paths needs COM `IShellLink`; we deliberately don't fake it.) | `shortcuts.rs` |
| Startup Manager | Windows: HKCU/HKLM `Run` keys + Startup folder; disable = move value to `RunDisabledByTJCleaner` vault (reversible). Linux: freedesktop autostart dirs; disable system entries via user `Hidden=true` override (spec behaviour). macOS: `launchctl load/unload` | `startup.rs` |
| Uninstall Manager | Windows: both hives × both Uninstall keys (incl. WOW6432Node), deduped. Linux: `.desktop` inventory; *runs* nothing — prints the correct package-manager command instead of guessing. macOS: `.app` bundles | `uninstall.rs` |
| Memory Optimizer | Windows: `EmptyWorkingSet` on self + honest note. Linux: `sync` + `drop_caches` attempt (reports root requirement). macOS: `purge`. Never kills other processes. | `memory.rs` |
| Tracks Eraser | Per-browser profile roots (Chrome/Edge/Brave/Firefox/Safari/Chromium), thumbnails, recent docs, shell history. History stores gated behind an explicit flag. | `privacy.rs` |
| Duplicate Files Finder | Size grouping → SHA-256 only for same-size files → groups ranked by wasted bytes; keeper strategies newest/oldest/shortest-path; parallel hashing with rayon | `duplicates.rs` |
| Disk Space Analyzer | Immediate-subfolder roll-up of a recursive walk | `disk.rs` |
| Large/Empty finders | Threshold sort; maximal file-less directory trees | `disk.rs` |
| Disk Repair | Capacity via `df`/`GetDiskFreeSpaceEx`, unreadable/zero-byte counting, and pointers to the OS's own `chkdsk /scan` / `fsck` — a userspace Rust app cannot honestly “repair” a filesystem | `disk.rs` |
| File Shredder | Pattern passes (0x00/0xFF/0xAA) + final random pass, `sync_all`, random rename, unlink, dir sync. SSD/CoW caveat documented in README | `shredder.rs` |
| File Encryptor | Password+salt → stretched SHA-256 key, hash-counter keystream, `TJCLEAN1` header. Study-grade; README says use `age` for real secrets | `crypto.rs` |
| Process Manager | Linux `/proc` (+ lifetime CPU%), Windows `tasklist` CSV, macOS `ps`. Kill guarded (no PID 0/1/self) | `processes.rs` |
| Context Menu Manager | Enumerate HKCR `shell` verb keys (files/folders/background); disable via leading-`-` rename convention using `reg rename` | `context_menu.rs` |
| System Information | Pure-std: `/etc/os-release`+`/proc`, registry `ProductName`, `sysctl`/`sw_vers`, `GlobalMemoryStatusEx`, etc. | `system_info.rs` |

## Deliberately NOT faked (roadmap)

These Glary tools require machinery a clean-room userspace clone should
not pretend to have — building them properly is future work, listed
honestly instead of shipping stubs that lie:

1. **File Undelete / Disk Partition Recovery (deep scan)** — needs
   raw-disk parsing for NTFS/ext4/APFS + admin raw device access.
   The safe Trash/Recycle-Bin subset shipped in v0.2 (`recover`).
2. **Registry Defrag** — needs boot-time hive compaction; doing it live
   to a running hive is how you corrupt Windows.
3. ~~**Drivers Manager**~~ — implemented in v0.2 as a *read-only*
   inventory via each OS's own tool (`driverquery` / `/proc/modules` /
   `kextstat`). Driver *updates* remain with Windows Update / the
   distro; TJCleaner does not pretend to serve signed drivers.
4. ~~**Software Update**~~ — implemented in v0.2 as a read-only listing
   through the OS package tool (`winget upgrade`, `apt list
   --upgradable`, `dnf check-update`, `checkupdates`,
   `softwareupdate -l`). Applying updates stays with that tool.
5. **Malware Hunter** (sister product) — signature/heuristic AV engine;
   out of scope for a maintenance suite clone.
6. ~~**Scheduled/auto maintenance (Pro)**~~ — implemented in v0.2:
   `schedule install` registers a weekly `oneclick --yes` with Task
   Scheduler / crontab / LaunchAgent. No background service of our own.

Also implemented in v0.2 beyond the original roadmap list:
- **File Undelete (Trash edition)** — restore/purge items still in the
  Recycle Bin / Trash with original paths and no-overwrite safety.
  Deep carving of formatted media still needs raw-device filesystem
  parsing (roadmap item 1) and is not faked.
- **System Restore points** — read-only listing (Windows restore
  points, Timeshift snapshots, APFS local snapshots).

## Behavioural details worth copying (and kept)

- Dry-run-first everywhere; `--yes`/`Execute` checkbox is the consent.
- Registry backup **before** any modification; abort if backup fails.
- Startup disabling is reversible (park, don't delete).
- 1-Click reports before it repairs; checkboxes per category in the
  original correspond to our per-subcommand granularity + `--json`.
- Portable, small footprint: our release CLI is ~2 MB, no installer,
  no background service, no telemetry.
