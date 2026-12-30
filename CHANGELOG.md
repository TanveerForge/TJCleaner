# TJCleaner Changelog

## v0.2.0 — "proper UI, all modules"

### GUI (complete rebuild)
- Grouped sidebar mirroring the classic categories: Maintenance,
  Optimize & Improve, Privacy & Security, Files & Folders, System Tools.
- Real pages per module: description, toolbar, summary counts, and
  **tables with per-row selection** — you tick exactly what to clean
  before anything happens.
- Header health-score pill + progress bar; "SAFE MODE (dry-run)" vs
  "LIVE MODE" indicator (dry-run remains the default).
- Confirmation modal before every destructive action; Esc cancels.
- Startup Manager and Context Menu Manager now have **working toggles**
  in the GUI (previously CLI-only), with boot-impact ratings.
- Process Manager: sort by memory/CPU/PID/name, filter, confirm-kill.
- Disk Tools page with space-analyzer bars, large-files, empty-folder
  selection, and disk-check summary.
- Log console at the bottom narrating every action; copyable system report.

### New modules
- **Drivers Manager** (`drivers`) — read-only driver inventory.
- **Software Update** (`updates`) — available updates via winget/apt/dnf/pacman/softwareupdate.
- **System Restore** (`restore`) — restore points / Timeshift / APFS snapshots (read-only).
- **File Undelete** (`recover list/restore/purge`) — Trash & Recycle Bin recovery, no-overwrite safety.
- **Scheduled Maintenance** (`schedule install/status/remove`) — weekly 1-click care via the OS scheduler.

### Bug fixes
- Shredder now reports the real byte count for single files (was 0).
- File Encryptor format v2 (`TJCLEAN2`): wrong passwords and corruption
  are detected and write nothing (v1 files still decrypt); salts now
  come from the OS crypto RNG instead of a time-seeded PRNG.
- Linux startup toggling correctly updates both `Hidden=` and
  `X-GNOME-autostart-enabled=` inside `[Desktop Entry]` (unit-tested).
- Junk cleaner no longer scans `/var/log` (undeletable system logs only
  caused failures).
- Health-score formula is properly sensitive to junk volume/count.
- Removed the legacy `$SPARK_CLEAN_PASSWORD` env fallback (fresh product,
  one canonical `$TJCLEANER_PASSWORD`).
- macOS/Windows builds are now warning-free.

## v0.1.0
- Initial release: 1-Click Maintenance, Disk/Registry Cleaners,
  Shortcuts Fixer, Startup/Uninstall/Context-Menu Managers, Memory
  Optimizer, Tracks Eraser, Shredder, Encryptor, Duplicate Finder,
  Disk Analyzer, Process Manager, System Information — CLI + egui GUI.
- GitHub Releases with Windows/Linux installers and portables
  (macOS packages via the manual "Release macOS packages" workflow).
