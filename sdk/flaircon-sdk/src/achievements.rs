//! Achievements: defined in package.json `"achievements"`,
//! progress persisted per account in a shell-readable file:
//! `<data>/achievements/<game>/<player>.json`
//! `{ "game": "...", "player": "...", "unlocked": {"id": <unix>},
//!    "progress": {"id": <count>} }`
//! The shell can read this directly to show trophy screens.

use crate::airp_meta::AchievementDef;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AchievementState {
    pub game: String,
    pub player: String,
    #[serde(default)]
    pub unlocked: BTreeMap<String, u64>,
    #[serde(default)]
    pub progress: BTreeMap<String, u64>,
}

pub struct Achievements {
    pub defs: Vec<AchievementDef>,
    pub state: AchievementState,
    path: PathBuf,
}

impl Achievements {
    pub fn open(game: &str, player_id: &str, defs: Vec<AchievementDef>) -> Self {
        let path = crate::data_dir()
            .join("achievements")
            .join(game)
            .join(format!("{player_id}.json"));
        Self::open_at(path, game, player_id, defs)
    }
    pub fn open_at(path: PathBuf, game: &str, player_id: &str, defs: Vec<AchievementDef>) -> Self {
        let state = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_else(|| AchievementState {
                game: game.into(),
                player: player_id.into(),
                ..Default::default()
            });
        Self { defs, state, path }
    }
    fn persist(&self) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(&self.state).map_err(|e| e.to_string())?;
        crate::atomic_write(&self.path, &bytes).map_err(|e| e.to_string())
    }
    pub fn is_unlocked(&self, id: &str) -> bool {
        self.state.unlocked.contains_key(id)
    }
    /// Unlock now. Returns true if this call unlocked it (toast time!).
    pub fn unlock(&mut self, id: &str) -> Result<bool, String> {
        if self.is_unlocked(id) {
            return Ok(false);
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.state.unlocked.insert(id.into(), now);
        self.persist()?;
        Ok(true)
    }
    /// Add progress toward a targeted achievement; auto-unlocks at
    /// the def's target. Returns true if this call unlocked it.
    pub fn add_progress(&mut self, id: &str, amount: u64) -> Result<bool, String> {
        let entry = self.state.progress.entry(id.into()).or_insert(0);
        *entry += amount;
        let value = *entry;
        self.persist()?;
        if let Some(def) = self.defs.iter().find(|d| d.id == id) {
            if let Some(target) = def.target {
                if value >= target {
                    return self.unlock(id);
                }
            }
        }
        Ok(false)
    }
    pub fn list(&self) -> Vec<(&AchievementDef, bool, u64)> {
        self.defs
            .iter()
            .map(|d| {
                (
                    d,
                    self.is_unlocked(&d.id),
                    self.state.progress.get(&d.id).copied().unwrap_or(0),
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unlock_and_progress_persist() {
        let path = std::env::temp_dir()
            .join(format!("flaircon-ach-test-{}", std::process::id()))
            .join("aly.json");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        let defs = vec![
            AchievementDef { id: "first".into(), title: "First".into(), description: "".into(), target: None },
            AchievementDef { id: "spin10".into(), title: "Spin 10".into(), description: "".into(), target: Some(10) },
        ];
        let mut a = Achievements::open_at(path.clone(), "ember-tri", "aly", defs.clone());
        assert!(a.unlock("first").unwrap());
        assert!(!a.unlock("first").unwrap()); // already unlocked
        assert!(!a.add_progress("spin10", 9).unwrap());
        assert!(a.add_progress("spin10", 1).unwrap()); // hits target
        // Reload from disk: shell-readable file kept everything.
        let b = Achievements::open_at(path, "ember-tri", "aly", defs);
        assert!(b.is_unlocked("first") && b.is_unlocked("spin10"));
        assert_eq!(b.list().len(), 2);
    }
}
