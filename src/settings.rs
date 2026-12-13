//! System settings (`settings.json`) — everything that is not per-player.
//!
//! Per-player data (accounts, PINs, theme color) lives in `acct.json`
//! (see accounts.rs). This file holds console-wide state, including
//! developer mode: unlocked by tapping Build 10 times in
//! Settings → System info, then it stays on — across restarts —
//! until the user disables it in Developer options.
//!
//! Developer mode never bypasses the .airp launch prompt or any
//! bootloader lock; it only adds diagnostics.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const BUILD_NUMBER: &str = concat!("flaircon-", env!("CARGO_PKG_VERSION"), "+magic-console");
/// Taps on the Build row needed to unlock developer mode.
pub const DEV_UNLOCK_TAPS: u32 = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "one")]
    pub version: u32,
    #[serde(default)]
    pub developer_mode: bool,
    #[serde(default)]
    pub dev_overlay: bool,
    #[serde(default)]
    pub dev_fps: bool,
    #[serde(default)]
    pub dev_verbose: bool,
    /// Future remote store index URL. Empty = local-first store only.
    #[serde(default)]
    pub store_index_url: String,
    /// Bootloader lock state, written by the bootloader (Ctrl+D admin
    /// menu), only read/displayed by the shell. Locked by default;
    /// the owner may unlock with the admin password + warnings.
    /// Developer mode is separate and never unlocks this by itself.
    #[serde(default)]
    pub bootloader_unlocked: bool,
}

fn one() -> u32 {
    1
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: 1,
            developer_mode: false,
            dev_overlay: false,
            dev_fps: false,
            dev_verbose: false,
            store_index_url: String::new(),
            bootloader_unlocked: false,
        }
    }
}

pub fn settings_path() -> PathBuf {
    if let Ok(p) = std::env::var("FLAIRCON_SETTINGS") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config/flaircon/settings.json");
    }
    PathBuf::from("settings.json")
}

pub fn load(path: &PathBuf) -> Settings {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => Settings::default(),
    }
}

pub fn save(path: &PathBuf, settings: &Settings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
    }
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::write(path, text + "\n").map_err(|e| format!("write {}: {e}", path.display()))
}

/// One tap on the Build row. Returns a toast message, if any.
/// `taps` is the running count this session; unlock is permanent
/// (persisted) until disabled in Developer options.
pub fn build_tap(settings: &mut Settings, taps: &mut u32) -> Option<String> {
    if settings.developer_mode {
        return Some("You are already in developer mode".to_string());
    }
    *taps += 1;
    if *taps >= DEV_UNLOCK_TAPS {
        settings.developer_mode = true;
        *taps = 0;
        return Some("Developer mode unlocked — see Settings → Developer options".to_string());
    }
    let left = DEV_UNLOCK_TAPS - *taps;
    if left <= 4 {
        return Some(format!(
            "You are now {left} step{} away from developer mode",
            if left == 1 { "" } else { "s" }
        ));
    }
    None
}

pub fn disable_developer_mode(settings: &mut Settings) {
    settings.developer_mode = false;
    settings.dev_overlay = false;
    settings.dev_fps = false;
    settings.dev_verbose = false;
}
