//! AirP Store — local-first package index.
//!
//! The store reads `index.json` from `$FLAIRCON_STORE_DIR`, else
//! `./airp-store`. Each entry names a `.airp` payload file relative to
//! the store dir, its size and SHA-256, and its compat block. Install
//! copies the payload into the shell's airp dir after verifying the
//! hash, so the package registers as a tile immediately; uninstall
//! removes it and the tile disappears. Entries with no file are
//! "coming soon" catalogue cards (big ports), never fake installs.
//!
//! There is no remote store server yet. The index format is ready for
//! one: point `$FLAIRCON_STORE_INDEX_URL` at a hosted index later and
//! payloads become downloads instead of local copies. Nothing here
//! invents a live server.

use serde::Deserialize;
use std::path::{Path, PathBuf};

use crate::airp::{self, Compat, Package};

#[derive(Debug, Clone, Deserialize)]
pub struct IndexEntry {
    pub name: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub license: String,
    /// Payload path relative to the store dir; empty = coming soon.
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub size: u64,
    /// SHA-256 of the payload file; verified before install.
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub compat: Option<Compat>,
    /// "ready" | "porting" | "planned"
    #[serde(default)]
    pub status: String,
}

impl IndexEntry {
    pub fn title(&self) -> String {
        if self.display_name.is_empty() {
            self.name.clone()
        } else {
            self.display_name.clone()
        }
    }
    pub fn is_available(&self) -> bool {
        !self.file.is_empty()
    }
    pub fn compat_badges(&self) -> String {
        match &self.compat {
            None => "Compatibility unknown".to_string(),
            Some(compat) => {
                let mut parts: Vec<String> = compat
                    .systems
                    .iter()
                    .map(|s| format!("{} ✓", airp::system_label(s)))
                    .collect();
                if !compat.arch.is_empty() {
                    parts.push(compat.arch.join("/"));
                }
                if parts.is_empty() {
                    "Compatibility unknown".to_string()
                } else {
                    parts.join(" · ")
                }
            }
        }
    }
    /// Would this entry run on this console? (Same rules as packages.)
    pub fn compatible_here(&self) -> bool {
        let manifest = airp::Manifest {
            compat: self.compat.clone(),
            ..Default::default()
        };
        !matches!(
            manifest.compat_status(),
            airp::CompatStatus::Incompatible(_)
        )
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Index {
    #[serde(default)]
    pub format: u32,
    #[serde(default)]
    pub store: String,
    #[serde(default)]
    pub packages: Vec<IndexEntry>,
}

pub fn store_dir() -> PathBuf {
    match std::env::var("FLAIRCON_STORE_DIR") {
        Ok(d) if !d.trim().is_empty() => PathBuf::from(d),
        _ => PathBuf::from("./airp-store"),
    }
}

pub fn load_index(dir: &Path) -> Result<Index, String> {
    let path = dir.join("index.json");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read store index {}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{} is not a valid store index: {e}", path.display()))
}

#[derive(Debug, Clone, PartialEq)]
pub enum InstallState {
    Installed,
    UpdateAvailable { installed: String },
    NotInstalled,
    ComingSoon,
    Incompatible,
}

pub fn state_for(entry: &IndexEntry, installed: &[Package]) -> InstallState {
    if !entry.is_available() {
        return InstallState::ComingSoon;
    }
    if !entry.compatible_here() {
        return InstallState::Incompatible;
    }
    match installed
        .iter()
        .find(|p| p.manifest.name.eq_ignore_ascii_case(&entry.name))
    {
        Some(pkg) => {
            if pkg.manifest.version == entry.version {
                InstallState::Installed
            } else {
                InstallState::UpdateAvailable {
                    installed: pkg.manifest.version.clone(),
                }
            }
        }
        None => InstallState::NotInstalled,
    }
}

impl InstallState {
    pub fn label(&self) -> String {
        match self {
            InstallState::Installed => "Installed".to_string(),
            InstallState::UpdateAvailable { installed } => {
                format!("Update (have {installed})")
            }
            InstallState::NotInstalled => "Install".to_string(),
            InstallState::ComingSoon => "Coming soon".to_string(),
            InstallState::Incompatible => "Not for this system".to_string(),
        }
    }
}

/// Install: verify payload hash against the index, copy into the airp
/// dir (atomically via temp + rename), return the destination path.
/// The caller rescans so the tile registers immediately.
pub fn install(entry: &IndexEntry, store: &Path, airp_dir: &Path) -> Result<PathBuf, String> {
    if !entry.is_available() {
        return Err(format!("{} is not available yet (coming soon)", entry.title()));
    }
    if !entry.compatible_here() {
        return Err(format!(
            "{} is not compatible with {} ({})",
            entry.title(),
            airp::SYSTEM_LABEL,
            entry.compat_badges()
        ));
    }
    // Payload path must stay inside the store dir.
    if entry.file.starts_with('/') || entry.file.split('/').any(|p| p == "..") {
        return Err(format!("unsafe payload path in index: {}", entry.file));
    }
    let src = store.join(&entry.file);
    if !src.is_file() {
        return Err(format!(
            "payload {} not found in store {}",
            entry.file,
            store.display()
        ));
    }
    if !entry.sha256.is_empty() {
        let actual = airp::sha256_file(&src)?;
        if actual != entry.sha256.to_lowercase() {
            return Err(format!(
                "hash mismatch for {}: index says {}…, file is {}… — refusing to install",
                entry.title(),
                &entry.sha256[..12.min(entry.sha256.len())],
                &actual[..12]
            ));
        }
    }
    std::fs::create_dir_all(airp_dir)
        .map_err(|e| format!("cannot create {}: {e}", airp_dir.display()))?;
    let filename = Path::new(&entry.file)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| format!("{}-{}.airp", entry.name, entry.version));
    let dest = airp_dir.join(&filename);
    let tmp = airp_dir.join(format!(".{filename}.tmp"));
    std::fs::copy(&src, &tmp).map_err(|e| format!("cannot copy {}: {e}", src.display()))?;
    std::fs::rename(&tmp, &dest)
        .map_err(|e| format!("cannot install to {}: {e}", dest.display()))?;
    Ok(dest)
}

/// Uninstall: remove the installed .airp file(s) for this package name
/// from the airp dir. Returns how many files were removed.
pub fn uninstall(name: &str, airp_dir: &Path) -> Result<usize, String> {
    let packages = airp::scan(airp_dir);
    let mut removed = 0;
    for pkg in packages
        .iter()
        .filter(|p| p.manifest.name.eq_ignore_ascii_case(name))
    {
        std::fs::remove_file(&pkg.path)
            .map_err(|e| format!("cannot remove {}: {e}", pkg.path.display()))?;
        removed += 1;
    }
    if removed == 0 {
        return Err(format!("{name} is not installed"));
    }
    Ok(removed)
}
