# TJCleaner utilities (Rust)

A clean-room reimplementation, built from scratch in Rust, of the kind of
all-in-one PC maintenance suite sold as **Glary Utilities by Glarysoft**
(<https://www.glarysoft.com/>). No code, assets, branding or documentation
from the original were copied — we studied its publicly described feature
set (see [`docs/REVERSE_ENGINEERING.md`](docs/REVERSE_ENGINEERING.md)),
mapped each module to an equivalent platform mechanism, and implemented it
from scratch. **Not affiliated with Glarysoft.**

![built with Rust](https://img.shields.io/badge/built%20with-Rust-orange)
![release CLI size](https://img.shields.io/badge/release%20CLI-~2MB-lightgrey)

## What you get

| Glary Utilities module | tjcleaner equivalent | Status |
|---|---|---|
| 1-Click Maintenance | `oneclick` — scan + health score (0–100) + one-pass repair | ✅ Win/Linux/macOS |
| Disk Cleaner / Temporary Files Cleaner | `junk` — categorised temp/cache/log/trash scan | ✅ all platforms |
| Registry Cleaner | `registry` — dead Run values & orphaned uninstall entries, **backed up first** | ✅ Windows; Linux equivalent (dead `.desktop` refs, renamed to `.bak`) |
| Shortcuts Fixer | `shortcuts` — broken symlinks / dead Exec targets / corrupt `.lnk` | ✅ (`.lnk` target parsing needs COM — flagged in docs) |
| Startup Manager | `startup list/disable/enable` — reversible toggles | ✅ Win (Run keys + Startup folder), Linux (autostart), macOS (launchd) |
| Uninstall Manager | `uninstall list/run` — incl. entries hidden from Settings | ✅ list all; run = Windows, guidance on Linux |
| Memory Optimizer | `memory status/optimize` | ✅ per-OS mechanism, never kills processes |
| Tracks Eraser (Privacy) | `privacy` — browser/system traces; history only with `--include-history` | ✅ |
| Duplicate Files Finder | `duplicates` — size-group → SHA-256 pipeline (parallel) | ✅ |
| Disk Space Analyzer | `disk analyze` | ✅ |
| Large Files Finder | `disk large` | ✅ |
| Empty Folders Finder | `disk empty` | ✅ |
| Disk Repair | `disk check` — capacity + walk anomalies, points at `chkdsk`/`fsck` | ✅ (honest: no fake "repair") |
| File Shredder | `shred --yes` — multi-pass overwrite + random rename + unlink | ✅ (SSD caveat documented) |
| File Encryptor | `encrypt` — password-based `.tjcenc` files (v2 detects wrong passwords) | ✅ study-grade scheme, documented |
| Process Manager | `processes list/kill` | ✅ native per-OS, no heavy deps |
| Context Menu Manager | `context-menu` list + enable/disable toggles | ✅ Windows; n/a elsewhere |
| System Information | `sys-info` | ✅ pure-std per-OS readers |
| Drivers Manager | `drivers` — read-only loaded-driver inventory (`driverquery` / `/proc/modules` / `kextstat`) | ✅ v0.2 |
| Software Update | `updates` — available updates from the OS package tool (winget / apt / dnf / pacman / softwareupdate) | ✅ v0.2, read-only listing |
| System Restore | `restore` — restore points / Timeshift snapshots / APFS snapshots, read-only | ✅ v0.2 |
| File Undelete | `recover` — restore/purge items still in Trash / Recycle Bin (original paths, no-overwrite) | ✅ v0.2 (deep disk carving deliberately not faked) |
| Scheduled Maintenance | `schedule install/status/remove` — weekly `oneclick --yes` via Task Scheduler / crontab / LaunchAgent | ✅ v0.2 (free; a paid "Pro" feature elsewhere) |
| Registry Defrag / Malware Hunter | — | 🚧 roadmap, see docs (boot-time hive compaction / AV signature engine — must not be faked) |

## Safety model (same philosophy as the original)

- **Scan → review → clean.** Every destructive command is a dry-run
  unless you pass `--yes`. In the GUI, deletions stay dry-run until you
  tick *“Execute deletions”*.
- **Registry changes always back up first** (`reg export` on Windows,
  file copies on Linux); if the backup fails, nothing is changed.
- **Startup toggles are reversible**: disabling parks the entry
  (a `RunDisabledByTJCleaner` vault key on Windows, `Hidden=true`
  override on Linux) — it never deletes your entries.
- **History is sacred by default**: the Tracks Eraser skips browser
  history unless you explicitly pass `--include-history`.
- Dangerous paths (`/`, home dir) are refused by the shredder/cleaner.

## Quick start

```sh
# engine + CLI (always builds, ~2 MB release binary)
cargo build --release
./target/release/tjcleaner --help
./target/release/tjcleaner oneclick            # 1-Click scan + health score
./target/release/tjcleaner oneclick --yes      # repair pass
./target/release/tjcleaner junk --root ~/Downloads --min-age-days 30
./target/release/tjcleaner duplicates --root ~/Pictures --min-size-kb 100
./target/release/tjcleaner startup list
./target/release/tjcleaner memory optimize
./target/release/tjcleaner sysinfo --json
```

Example (real output from this build, Linux sandbox):

```
$ tjcleaner oneclick
1-Click Maintenance scan (dry-run — add --yes to repair)
Health score: 100 (Excellent)  |  scanned in 13 ms
  Temporary / Junk files                 29 item(s)      11.59 MB  2 category(ies)
  Registry issues                         0 item(s)             —  none found
  Broken shortcuts                        0 item(s)             —  dead targets / broken links
  Privacy traces                          0 item(s)             —  0 source(s)
  Startup items (enabled)                 0 item(s)             —  review in Startup Manager before disabling
Total fixable items: 29 (11.59 MB)
```

Every command accepts `--json` for scripting/automation.

### GUI (Windows-first, like the original)

```sh
cargo build --release -p tjcleaner-gui --locked
./target/release/tjcleaner-gui        # or tjcleaner-gui.exe on Windows
```

Pure-Rust `egui`/`eframe` window whose sidebar mirrors the original
categories (1-Click Maintenance · Clean & Repair · Optimize & Improve ·
Privacy & Security · Files & Folders · System Tools) and calls the exact
same engine as the CLI. The GUI uses egui's lightweight `glow`
renderer (no wgpu/accesskit), so the first build is a couple of
hundred crates via winit/glutin and takes a few minutes — normal
for egui. `Cargo.lock` is pinned so the GUI also builds on Rust 1.85.

On Windows just run [`build-windows.bat`](build-windows.bat); on
Linux/macOS run [`build-linux.sh`](build-linux.sh).

## Releases (GitHub Actions)

Pushing a `v*` tag (or running the workflow manually from the Actions tab)
builds **TJCleaner** for Windows, Linux and macOS and publishes all
packages — plus `SHA256SUMS.txt` — to a GitHub Release:

| Platform | Installable software | Portable (no install) |
|---|---|---|
| Windows x64 | `TJCleaner-vX.Y.Z-windows-x64-setup.exe` (Inno Setup) | `TJCleaner-vX.Y.Z-windows-x64-portable.zip` |
| Linux x64 | `TJCleaner-vX.Y.Z-linux-x64.deb` (`dpkg -i`) | `TJCleaner-vX.Y.Z-linux-x64-portable.tar.gz` |
| macOS (Apple Silicon + Intel) | `TJCleaner-vX.Y.Z-macos-arm64.dmg` / `-macos-x64.dmg` | `TJCleaner-vX.Y.Z-macos-…-portable.zip` (the `.app`) |

Workflow: [`.github/workflows/release.yml`](.github/workflows/release.yml)
(packaging scripts live in [`packaging/`](packaging/) — Windows Inno Setup
script, Linux `.deb`/portable builders, macOS `.app`/DMG builders).
A matching `ci.yml` just tests/builds on push & PR.

To cut a release: bump `version` in the root `Cargo.toml`, then
`git tag v0.1.0 && git push origin v0.1.0` — or run the *Release TJCleaner*
workflow manually with a tag name. Builds are not code-signed
(macOS is ad-hoc signed: right-click → Open once; Windows shows the
usual SmartScreen prompt by reputation absence).

## Repository layout

```
Cargo.toml                  workspace (core + cli default; gui opt-in)
crates/core/                the engine — one module per Glary tool
  src/junk.rs               Disk / Temporary Files Cleaner
  src/registry.rs           Registry Cleaner (+ backup)
  src/shortcuts.rs          Shortcuts Fixer
  src/startup.rs            Startup Manager
  src/uninstall.rs          Uninstall Manager
  src/memory.rs             Memory Optimizer
  src/privacy.rs            Tracks Eraser
  src/duplicates.rs         Duplicate Files Finder (size→SHA-256, rayon)
  src/disk.rs               Disk Analyzer / Large / Empty / Disk Repair
  src/shredder.rs           File Shredder
  src/crypto.rs             File Encryptor
  src/processes.rs          Process Manager
  src/context_menu.rs       Context Menu Manager (Windows)
  src/system_info.rs        System Information (+ memory snapshot)
  src/oneclick.rs           1-Click Maintenance + health score
  src/util.rs               byte formatting, walking, .desktop parsing…
  tests/smoke.rs            9 integration tests (all passing)
crates/cli/src/main.rs      tjcleaner CLI — one subcommand per module
crates/gui/src/main.rs      tjcleaner-gui — egui desktop app
docs/REVERSE_ENGINEERING.md feature-by-feature mapping + honest limitations
packaging/                  windows .iss, linux deb/portable, macos app/dmg builders
.github/workflows/          release.yml (build+publish) · ci.yml (test/build)
```

## Design notes

- **No heavyweight crates where std works**: system info, memory and
  processes are parsed natively per-OS (`/proc`, `GlobalMemoryStatusEx`,
  `tasklist`, `ps`, `sysctl`). The whole CLI release binary is ~2 MB.
- **Windows is a first-class citizen** (`cfg(windows)` paths using
  `winreg`, FFI for working-set/memory APIs, Startup-folder handling),
  but the engine is genuinely cross-platform: Linux gets the
  *equivalent* surface (autostart `.desktop` files instead of Run keys,
  etc.) and the behaviour is exercised by tests on Linux CI.
- **Health score** (documented in `oneclick.rs`): start at 100, subtract
  capped penalties for junk GB, registry issues, broken shortcuts,
  privacy bytes and excess startup items.
- **Encryptor honesty**: `crypto.rs` is a SHA-256-derived keystream
  construction with a stretched key — fine for learning, **not** an
  audited scheme. For real secrets use `age` or XChaCha20-Poly1305.
  The shredder likewise documents that SSD wear-levelling means
  overwriting cannot guarantee physical erasure.

## Tests

```sh
cargo test -p tjcleaner-core -p tjcleaner-cli
# 9 integration tests: junk scan/dry-run, duplicates, disk tools,
# shredder (+ root refusal), encrypt round-trip, startup, processes…
```

## License

MIT — see [LICENSE](LICENSE). Trademarks belong to their owners;
“Glary Utilities”/“Glarysoft” are mentioned only to describe what this
independent project re-implements from scratch.
