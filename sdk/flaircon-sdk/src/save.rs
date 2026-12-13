//! Save data: per-player, per-game slots with atomic writes,
//! versioning + migration helper, and a size quota.
//!
//! Layout: `<data>/saves/<game>/<player>/slot-<n>.json`
//! File: `{ "version": 3, "saved_at": <unix>, "data": { ... } }`

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const DEFAULT_QUOTA_BYTES: u64 = 16 * 1024 * 1024; // 16 MiB per game+player

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveFile<T> {
    pub version: u32,
    pub saved_at: u64,
    pub data: T,
}

pub struct SaveStore {
    pub game: String,
    pub player_id: String,
    pub quota_bytes: u64,
    root: PathBuf,
}

fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

impl SaveStore {
    pub fn new(game: &str, player_id: &str) -> Self {
        Self {
            game: sanitize(game),
            player_id: sanitize(player_id),
            quota_bytes: DEFAULT_QUOTA_BYTES,
            root: crate::data_dir().join("saves"),
        }
    }
    pub fn with_root(mut self, root: PathBuf) -> Self {
        self.root = root;
        self
    }
    fn dir(&self) -> PathBuf {
        self.root.join(&self.game).join(&self.player_id)
    }
    fn slot_path(&self, slot: u32) -> PathBuf {
        self.dir().join(format!("slot-{slot}.json"))
    }
    pub fn used_bytes(&self) -> u64 {
        let mut total = 0;
        if let Ok(entries) = std::fs::read_dir(self.dir()) {
            for e in entries.flatten() {
                total += e.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
        total
    }
    pub fn list_slots(&self) -> Vec<u32> {
        let mut slots = vec![];
        if let Ok(entries) = std::fs::read_dir(self.dir()) {
            for e in entries.flatten() {
                if let Some(name) = e.file_name().to_str() {
                    if let Some(n) = name
                        .strip_prefix("slot-")
                        .and_then(|s| s.strip_suffix(".json"))
                        .and_then(|s| s.parse().ok())
                    {
                        slots.push(n);
                    }
                }
            }
        }
        slots.sort();
        slots
    }
    pub fn save<T: Serialize>(&self, slot: u32, version: u32, data: &T) -> Result<(), String> {
        let file = SaveFile {
            version,
            saved_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            data,
        };
        let bytes = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
        let existing = std::fs::metadata(self.slot_path(slot)).map(|m| m.len()).unwrap_or(0);
        if self.used_bytes() - existing + bytes.len() as u64 > self.quota_bytes {
            return Err(format!("save quota exceeded ({} bytes)", self.quota_bytes));
        }
        crate::atomic_write(&self.slot_path(slot), &bytes).map_err(|e| e.to_string())
    }
    pub fn load<T: for<'de> Deserialize<'de>>(&self, slot: u32) -> Result<Option<SaveFile<T>>, String> {
        match std::fs::read_to_string(self.slot_path(slot)) {
            Ok(text) => serde_json::from_str(&text).map(Some).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    /// Load raw JSON and migrate old versions up to `current`:
    /// `migrate(version, data_json) -> data_json` is called once
    /// per version step until current.
    pub fn load_migrated(
        &self,
        slot: u32,
        current: u32,
        mut migrate: impl FnMut(u32, serde_json::Value) -> serde_json::Value,
    ) -> Result<Option<SaveFile<serde_json::Value>>, String> {
        let Some(mut file) = self.load::<serde_json::Value>(slot)? else {
            return Ok(None);
        };
        while file.version < current {
            file.data = migrate(file.version, file.data);
            file.version += 1;
        }
        Ok(Some(file))
    }
    pub fn delete(&self, slot: u32) -> Result<(), String> {
        match std::fs::remove_file(self.slot_path(slot)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn store(name: &str) -> SaveStore {
        let root = std::env::temp_dir().join(format!("flaircon-save-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        SaveStore::new("ember-tri", "aly").with_root(root)
    }
    #[test]
    fn roundtrip_and_slots() {
        let s = store("rt");
        s.save(0, 1, &serde_json::json!({"score": 42})).unwrap();
        s.save(1, 1, &serde_json::json!({"score": 7})).unwrap();
        assert_eq!(s.list_slots(), vec![0, 1]);
        let loaded = s.load::<serde_json::Value>(0).unwrap().unwrap();
        assert_eq!(loaded.data["score"], 42);
        s.delete(0).unwrap();
        assert_eq!(s.list_slots(), vec![1]);
    }
    #[test]
    fn migration_steps() {
        let s = store("mig");
        s.save(0, 1, &serde_json::json!({"hp": 10})).unwrap();
        let f = s
            .load_migrated(0, 3, |v, mut d| {
                if v == 1 {
                    d["mana"] = serde_json::json!(5);
                }
                if v == 2 {
                    d["level"] = serde_json::json!(1);
                }
                d
            })
            .unwrap()
            .unwrap();
        assert_eq!(f.version, 3);
        assert_eq!(f.data["mana"], 5);
        assert_eq!(f.data["level"], 1);
    }
    #[test]
    fn quota_enforced() {
        let mut s = store("quota");
        s.quota_bytes = 100;
        assert!(s.save(0, 1, &"x".repeat(500)).is_err());
    }
}
