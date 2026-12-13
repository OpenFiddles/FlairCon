//! Presence & friends — LOCAL ONLY. No online server exists yet,
//! and this module does not pretend otherwise: friends come from
//! the `friends` list in acct.json (local accounts), and
//! "now playing" is a file the shell reads:
//! `<data>/presence/now-playing.json`
//! `{ "player": "...", "game": "...", "since": <unix> }`

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NowPlaying {
    pub player: String,
    pub username: String,
    pub game: String,
    pub since: u64,
}

fn presence_path() -> PathBuf {
    crate::data_dir().join("presence/now-playing.json")
}

/// Announce "I'm playing this" to the shell (local file).
pub fn set_now_playing(game: &str) -> Result<(), String> {
    let player = crate::acct::current_player();
    let np = NowPlaying {
        player: player.id,
        username: player.username,
        game: game.into(),
        since: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    };
    let bytes = serde_json::to_vec_pretty(&np).map_err(|e| e.to_string())?;
    crate::atomic_write(&presence_path(), &bytes).map_err(|e| e.to_string())
}

pub fn clear_now_playing() {
    let _ = std::fs::remove_file(presence_path());
}

pub fn now_playing() -> Option<NowPlaying> {
    serde_json::from_str(&std::fs::read_to_string(presence_path()).ok()?).ok()
}

/// Local friends: accounts listed in the current player's
/// `friends` array in acct.json, resolved to player records.
/// Online status is NOT available (no server) — every friend is
/// a local account on this console.
pub fn friends() -> Vec<crate::acct::Player> {
    let me = crate::acct::current_player();
    let all = crate::acct::players();
    me.friends
        .iter()
        .filter_map(|id| all.iter().find(|p| &p.id == id).cloned())
        .collect()
}
