//! TJCleaner core engine (crate: tjcleaner-core) — clean-room engine behind the tjcleaner PC
//! maintenance suite (a Rust reimplementation inspired by the module
//! layout of Glary Utilities: 1-Click care, junk/registry cleaners,
//! startup & uninstall managers, memory optimizer, tracks eraser,
//! duplicate & disk analyzers, shredder, encryptor, process manager).
//!
//! Safety model, mirroring the original's design principles:
//! every destructive module is scan -> review -> clean, defaults to
//! dry-run, backs up before registry changes, and is fully reversible
//! where the platform allows (disabled startup entries are parked,
//! not deleted; Linux registry-equivalents are renamed to `.bak`).

pub mod context_menu;
pub mod drivers;
pub mod crypto;
pub mod disk;
pub mod duplicates;
pub mod junk;
pub mod memory;
pub mod oneclick;
pub mod privacy;
pub mod processes;
pub mod registry;
pub mod shortcuts;
pub mod shredder;
pub mod startup;
pub mod system_info;
pub mod uninstall;
pub mod updates;
pub mod restore;
pub mod recover;
pub mod scheduler;
pub mod util;

pub use util::{format_bytes, CleanReport};
