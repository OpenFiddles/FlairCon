//! Store / update API: read a store index (local file or
//! already-downloaded JSON), check whether a newer version of
//! your package exists, and whether it is compatible here.
//! Index format (same family as the shell's airp-store):
//! `{ "packages": [ { "name": "...", "version": "...",
//!    "compat": {...}, "size": 123, "sha256": "..." } ] }`

use crate::airp_meta::{compare_versions, Compat, CompatVerdict, PackageMeta};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct StoreEntry {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub compat: Option<Compat>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct StoreIndex {
    #[serde(default)]
    pub packages: Vec<StoreEntry>,
}

impl StoreIndex {
    pub fn from_json(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| e.to_string())
    }
    pub fn from_file(path: &std::path::Path) -> Result<Self, String> {
        Self::from_json(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)
    }
    pub fn find(&self, name: &str) -> Option<&StoreEntry> {
        self.packages.iter().find(|p| p.name == name)
    }
    /// Newer version of `meta` available? Returns the entry.
    pub fn update_available(&self, meta: &PackageMeta) -> Option<&StoreEntry> {
        let entry = self.find(&meta.name)?;
        if compare_versions(&entry.version, &meta.version) > 0 {
            Some(entry)
        } else {
            None
        }
    }
}

/// Would this store entry run on system/arch?
pub fn entry_compat(entry: &StoreEntry, system: &str, arch: &str) -> CompatVerdict {
    let meta = PackageMeta {
        name: entry.name.clone(),
        version: entry.version.clone(),
        compat: entry.compat.clone(),
        ..Default::default()
    };
    meta.check_compat(system, arch)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn update_check() {
        let index = StoreIndex::from_json(
            r#"{"packages":[{"name":"ember-tri","version":"1.1.0",
               "compat":{"systems":["flaircon"],"arch":["x86_64"]}}]}"#,
        )
        .unwrap();
        let mine = PackageMeta::from_json(r#"{"name":"ember-tri","version":"1.0.0"}"#).unwrap();
        let upd = index.update_available(&mine).unwrap();
        assert_eq!(upd.version, "1.1.0");
        assert_eq!(entry_compat(upd, "flaircon", "x86_64"), CompatVerdict::Compatible);
        assert!(matches!(
            entry_compat(upd, "flairiumos", "x86_64"),
            CompatVerdict::Incompatible(_)
        ));
        let current = PackageMeta::from_json(r#"{"name":"ember-tri","version":"1.1.0"}"#).unwrap();
        assert!(index.update_available(&current).is_none());
    }
}
