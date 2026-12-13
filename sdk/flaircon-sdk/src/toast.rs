//! Notifications/toasts: a game requests a shell toast by writing
//! one JSON file per toast into `<data>/toasts/`:
//! `{ "title": "...", "body": "...", "game": "...", "ts": <unix> }`
//! The shell watches that directory, shows the toast, deletes the
//! file. (Shell-side watcher is a follow-up; the protocol is this.)

use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Toast {
    pub title: String,
    pub body: String,
    pub game: String,
    pub ts: u64,
}

pub fn toast(game: &str, title: &str, body: &str) -> Result<std::path::PathBuf, String> {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let t = Toast {
        title: title.into(),
        body: body.into(),
        game: game.into(),
        ts,
    };
    let dir = crate::data_dir().join("toasts");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Unique-ish name: ts + pid + title hash length.
    let path = dir.join(format!("toast-{ts}-{}-{}.json", std::process::id(), title.len()));
    let bytes = serde_json::to_vec_pretty(&t).map_err(|e| e.to_string())?;
    crate::atomic_write(&path, &bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    #[test]
    fn toast_writes_protocol_file() {
        let dir = std::env::temp_dir().join(format!("flaircon-toast-test-{}", std::process::id()));
        std::env::set_var("FLAIRCON_DATA_DIR", &dir);
        let path = super::toast("ember-tri", "Achievement", "First Spin").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["title"], "Achievement");
        assert_eq!(v["game"], "ember-tri");
    }
}
