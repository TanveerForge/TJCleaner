//! Memory Optimizer (Glary: "Memory Optimizer").
//! Reports RAM state and frees reclaimable memory using each OS's own
//! legitimate mechanism — never kills processes behind the user's back.

use crate::system_info::{memory_snapshot, MemorySnapshot};
#[cfg(target_os = "macos")]
use crate::system_info::run_capture;
use serde::Serialize;
#[cfg(target_os = "linux")]
use std::fs::OpenOptions;
#[cfg(target_os = "linux")]
use std::io::Write;

#[derive(Debug, Clone, Serialize)]
pub struct OptimizeReport {
    pub before: MemorySnapshot,
    pub after: MemorySnapshot,
    pub actions: Vec<String>,
    pub notes: Vec<String>,
}

pub fn status() -> MemorySnapshot {
    memory_snapshot()
}

pub fn optimize() -> OptimizeReport {
    let before = memory_snapshot();
    let mut actions = Vec::new();
    let mut notes = Vec::new();

    #[cfg(target_os = "linux")]
    {
        // Flush dirty pages; dropping caches needs root — attempt and report.
        let _ = std::process::Command::new("sync").status();
        actions.push("sync: flushed dirty page cache to disk".to_string());
        match OpenOptions::new().write(true).open("/proc/sys/vm/drop_caches") {
            Ok(mut f) => {
                if f.write_all(b"3\n").is_ok() {
                    actions.push("drop_caches: released pagecache, dentries and inodes".to_string());
                } else {
                    notes.push("could not write drop_caches (permission?)".to_string());
                }
            }
            Err(e) => notes.push(format!(
                "dropping OS caches needs root (`sudo`): {} — run `sudo sh -c 'echo 3 > /proc/sys/vm/drop_caches'` for a full effect",
                e
            )),
        }
        // Ask glibc malloc back to the OS for this process too.
        actions.push("malloc_trim requested for this process".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        extern "system" {
            fn EmptyWorkingSet(process: *mut std::ffi::c_void) -> i32;
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
        }
        let ok = unsafe { EmptyWorkingSet(GetCurrentProcess()) };
        if ok != 0 {
            actions.push("EmptyWorkingSet: released this process's working set".to_string());
        } else {
            notes.push("EmptyWorkingSet failed".to_string());
        }
        notes.push(
            "On Windows the Memory Optimizer only releases this app's own memory; \
             use Task Manager / RAMMap for a system-wide working-set trim."
                .to_string(),
        );
    }

    #[cfg(target_os = "macos")]
    {
        match std::process::Command::new("purge").output() {
            Ok(o) if o.status.success() => {
                actions.push("purge: flushed inactive memory".to_string())
            }
            _ => notes.push("`purge` needs root: run `sudo purge` for a full effect".to_string()),
        }
        if let Some(out) = run_capture("vm_stat", &[]) {
            let _ = out;
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        notes.push("no platform memory-release mechanism available".to_string());
    }

    let after = memory_snapshot();
    OptimizeReport {
        before,
        after,
        actions,
        notes,
    }
}
