//! Accounts: read the current player from the shell's acct.json.
//! Path: `$FLAIRCON_ACCT`, else `~/.config/flaircon/acct.json`.
//! PIN hashes are never exposed to games.

use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize)]
pub struct Player {
    pub id: String,
    pub username: String,
    #[serde(default)]
    pub avatar_color: Option<String>,
    /// Per-user theme/accent color, if the shell stored one.
    #[serde(default)]
    pub theme_color: Option<String>,
    #[serde(default)]
    pub friends: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct AcctFile {
    accounts: Vec<Player>,
    #[serde(default)]
    active_account: Option<String>,
}

pub fn acct_path() -> PathBuf {
    if let Ok(p) = std::env::var("FLAIRCON_ACCT") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".config/flaircon/acct.json")
}

pub fn players() -> Vec<Player> {
    let Ok(text) = std::fs::read_to_string(acct_path()) else {
        return vec![guest()];
    };
    match serde_json::from_str::<AcctFile>(&text) {
        Ok(f) if !f.accounts.is_empty() => f.accounts,
        _ => vec![guest()],
    }
}

pub fn current_player() -> Player {
    let Ok(text) = std::fs::read_to_string(acct_path()) else {
        return guest();
    };
    let Ok(f) = serde_json::from_str::<AcctFile>(&text) else {
        return guest();
    };
    if let Some(active) = &f.active_account {
        if let Some(p) = f.accounts.iter().find(|p| &p.id == active) {
            return p.clone();
        }
    }
    f.accounts.into_iter().next().unwrap_or_else(guest)
}

pub fn guest() -> Player {
    Player {
        id: "guest".into(),
        username: "Guest".into(),
        avatar_color: Some("#54677f".into()),
        theme_color: None,
        friends: vec![],
    }
}

/// Parse "#rrggbb" into linear-ish [r,g,b] 0..1 for clear colors.
pub fn hex_color(hex: &str) -> Option<[f32; 3]> {
    let h = hex.trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([
        ((v >> 16) & 0xff) as f32 / 255.0,
        ((v >> 8) & 0xff) as f32 / 255.0,
        (v & 0xff) as f32 / 255.0,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hex() {
        assert_eq!(hex_color("#ff0000"), Some([1.0, 0.0, 0.0]));
        assert_eq!(hex_color("nope"), None);
    }
    #[test]
    fn guest_fallback() {
        std::env::set_var("FLAIRCON_ACCT", "/nonexistent/acct.json");
        assert_eq!(current_player().id, "guest");
    }
}
