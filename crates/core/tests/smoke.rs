//! Integration smoke tests against temp directories — the core engine
//! is exercised exactly as the CLI/GUI use it.

use tjcleaner_core::crypto::{decrypt_file, encrypt_file};
use tjcleaner_core::disk::{analyze_disk, find_empty_folders, find_large_files};
use tjcleaner_core::duplicates::{find_duplicates, KeepStrategy};
use tjcleaner_core::junk::{clean_junk, scan_junk_in};
use tjcleaner_core::shredder::shred_path;
use tjcleaner_core::util::format_bytes;
use std::fs;
use std::path::PathBuf;

fn write(path: &std::path::Path, data: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, data).unwrap();
}

#[test]
fn junk_scan_and_dry_run_clean() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("cache");
    write(&root.join("a.tmp"), b"hello junk");
    write(&root.join("sub/b.log"), b"logdata");
    let report = scan_junk_in(&[root.clone()], "Test Cache", 0);
    assert_eq!(report.total_items, 2);
    assert_eq!(report.total_bytes, 10 + 7);

    let dry = clean_junk(&report, true);
    assert!(dry.dry_run);
    assert_eq!(dry.deleted, 2);
    assert!(root.join("a.tmp").exists(), "dry-run must not delete");

    let real = clean_junk(&report, false);
    assert_eq!(real.deleted, 2);
    assert!(!root.join("a.tmp").exists());
}

#[test]
fn duplicates_found_and_cleaned() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("x/copy1.bin"), b"duplicate-content-12345");
    write(&dir.path().join("y/copy2.bin"), b"duplicate-content-12345");
    write(&dir.path().join("y/unique.bin"), b"something else entirely!!");
    let report = find_duplicates(&[dir.path().to_path_buf()], 1);
    assert_eq!(report.groups.len(), 1);
    assert_eq!(report.groups[0].files.len(), 2);
    assert_eq!(report.wasted_bytes, 23);

    let rep = tjcleaner_core::duplicates::clean_duplicates(&report, KeepStrategy::ShortestPath, false);
    assert_eq!(rep.deleted, 1);
    let remaining: Vec<_> = report
        .groups[0]
        .files
        .iter()
        .filter(|f| f.exists())
        .collect();
    assert_eq!(remaining.len(), 1, "exactly one copy must survive");
}

#[test]
fn disk_analyzer_and_large_and_empty() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("big/blob.bin"), &vec![7u8; 5000]);
    write(&dir.path().join("small/tiny.bin"), &vec![1u8; 10]);
    fs::create_dir_all(dir.path().join("hollow/nested")).unwrap();

    let rows = analyze_disk(dir.path(), 10);
    assert_eq!(rows[0].path, dir.path().join("big"));
    assert_eq!(rows[0].size_bytes, 5000);

    let large = find_large_files(dir.path(), 1000, 10);
    assert_eq!(large.len(), 1);
    assert!(large[0].path.ends_with("blob.bin"));

    let empty = find_empty_folders(dir.path());
    assert!(empty.contains(&dir.path().join("hollow")));
    assert!(!empty.contains(&dir.path().join("big")));
}

#[test]
fn shredder_removes_file() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("secret.txt");
    write(&f, b"top secret contents");
    let rep = shred_path(&f, 3).unwrap();
    assert_eq!(rep.files_shredded, 1);
    assert_eq!(rep.total_bytes, 19, "single-file shred must report real size");
    assert!(!f.exists());
}

#[test]
fn shredder_refuses_root() {
    assert!(shred_path(&PathBuf::from("/"), 1).is_err());
}

#[test]
fn encrypt_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("notes.txt");
    write(&f, b"meet at noon");
    let enc = encrypt_file(&f, "correct horse battery").unwrap();
    assert!(enc.exists());
    // original ciphertext differs from plaintext
    let cipher = fs::read(&enc).unwrap();
    assert!(!cipher.windows(5).any(|w| w == b"meet "));
    fs::remove_file(&f).unwrap();
    let dec = decrypt_file(&enc, "correct horse battery").unwrap();
    assert_eq!(fs::read(&dec).unwrap(), b"meet at noon");
    // v2 check value: wrong password must FAIL and write nothing.
    // (remove the correctly-decrypted output first so we can prove the
    // failed attempt does not recreate it)
    fs::remove_file(&dec).unwrap();
    assert!(decrypt_file(&enc, "wrong password").is_err(), "wrong password must be detected via check value");
    assert!(!f.exists(), "failed decrypt must not write output");
}

#[test]
fn format_bytes_sanity() {
    assert_eq!(format_bytes(0), "0 B");
    assert_eq!(format_bytes(1023), "1023 B");
    assert_eq!(format_bytes(1024), "1.00 KB");
    assert_eq!(format_bytes(1024 * 1024 * 1024), "1.00 GB");
}

#[cfg(target_os = "linux")]
#[test]
fn startup_lists_and_toggles() {
    // Read-only list must never panic on a real machine.
    let items = tjcleaner_core::startup::list_startup();
    // toggling a bogus entry must error cleanly, not panic
    assert!(tjcleaner_core::startup::set_startup_enabled("definitely-not-real-xyz", false).is_err());
    let _ = items;
}

#[test]
fn system_and_memory_do_not_panic() {
    let info = tjcleaner_core::system_info::collect();
    assert!(!info.os.is_empty());
    let mem = tjcleaner_core::memory::status();
    let _ = mem; // values are platform-dependent; must not panic
    let procs = tjcleaner_core::processes::list_processes();
    assert!(!procs.is_empty(), "at least this test process should list");
    assert!(tjcleaner_core::processes::kill_process(0, false).is_err());
}
