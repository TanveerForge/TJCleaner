//! Context Menu Manager (Glary: "Context Menu Manager").
//! Windows-only surface: verbs under HKCR `*\shell`, `Directory\shell`,
//! `Directory\Background\shell`, `Folder\shell`. Listing only in this
//! engine version — disabling a verb is done by renaming its key, which
//! we expose here as a separate, explicit operation.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ContextMenuItem {
    pub scope: String,
    /// Registry subkey under HKCR (Windows) — needed to toggle the verb.
    pub scope_subkey: String,
    pub verb: String,
    pub command: String,
    pub disabled: bool,
    pub hive: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContextMenuReport {
    pub items: Vec<ContextMenuItem>,
    pub note: String,
}

pub fn list_context_menu() -> ContextMenuReport {
    #[cfg(windows)]
    {
        return windows_list();
    }
    #[cfg(not(windows))]
    {
        ContextMenuReport {
            items: Vec::new(),
            note: "Context-menu verbs are a Windows registry concept; on this platform there is no equivalent registry-backed list.".to_string(),
        }
    }
}

#[cfg(windows)]
fn windows_list() -> ContextMenuReport {
    use winreg::enums::HKEY_CLASSES_ROOT;
    use winreg::RegKey;
    let scopes = [
        (r"*\shell", "Files"),
        (r"Directory\shell", "Folders"),
        (r"Directory\Background\shell", "Folder background"),
        (r"Folder\shell", "Folder (toolbar)"),
    ];
    let mut items = Vec::new();
    let hkcr = RegKey::predef(HKEY_CLASSES_ROOT);
    for (sub, label) in scopes {
        let Ok(root) = hkcr.open_subkey(sub) else { continue };
        for verb in root.enum_keys().flatten() {
            let disabled = verb.starts_with('-');
            let cmd = hkcr
                .open_subkey(format!(r"{}\{}\command", sub, verb))
                .and_then(|k| k.get_value::<String, _>(""))
                .unwrap_or_default();
            items.push(ContextMenuItem {
                scope: label.to_string(),
                scope_subkey: sub.to_string(),
                verb: verb.clone(),
                command: cmd,
                disabled,
                hive: "HKCR".to_string(),
            });
        }
    }
    ContextMenuReport {
        items,
        note: "Verbs prefixed with '-' are disabled (Windows honours the leading-dash convention).".to_string(),
    }
}

/// Disable/enable a verb by renaming its HKCR key with the '-'
/// prefix convention (same mechanism Windows itself uses for
/// Explorer's built-in verbs). Windows only.
pub fn set_context_menu_enabled(scope_subkey: &str, verb: &str, enabled: bool) -> anyhow::Result<String> {
    #[cfg(windows)]
    {
        use anyhow::anyhow;
        let current = format!(r"{}\{}", scope_subkey, verb);
        let target_name = if enabled {
            verb.trim_start_matches('-').to_string()
        } else if verb.starts_with('-') {
            verb.to_string()
        } else {
            format!("-{}", verb)
        };
        // Renaming a key with subkeys requires PowerShell/Reg API tree
        // copy; use reg.exe rename which preserves subkeys.
        let status = std::process::Command::new("reg")
            .args([
                "rename",
                &format!(r"HKEY_CLASSES_ROOT\{}", current),
                &target_name,
            ])
            .status()
            .map_err(|e| anyhow!("reg rename failed: {}", e))?;
        if status.success() {
            Ok(format!("verb '{}' -> '{}'", verb, target_name))
        } else {
            Err(anyhow!("reg rename exited {:?}", status.code()))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (scope_subkey, verb, enabled);
        Err(anyhow::anyhow!("context menu management is Windows-only"))
    }
}
