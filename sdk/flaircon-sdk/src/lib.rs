//! FlairCon SDK — one developer API for the Magic Console.
//!
//! Graphics: Vulkan primary, OpenGL/GLES fallback, CPU software
//! fallback, all behind [`gfx::Renderer`] (wgpu under the hood).
//! Plus input (keyboard + any standard controller), accounts,
//! saves, achievements, presence, audio, LAN networking, assets,
//! store/update checks and shell toasts. See `sdk/README.md`.

pub mod achievements;
pub mod acct;
pub mod airp_meta;
pub mod assets;
pub mod audio;
pub mod backend;
pub mod gfx;
pub mod input;
pub mod net;
pub mod presence;
pub mod save;
pub mod software;
pub mod store;
pub mod toast;

pub use backend::{BackendKind, BackendPreference, Capabilities};
pub use gfx::{Renderer, Scene};

use std::path::PathBuf;

/// FlairCon per-user data directory.
/// `$FLAIRCON_DATA_DIR`, else `$XDG_DATA_HOME/flaircon`,
/// else `~/.local/share/flaircon`.
pub fn data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("FLAIRCON_DATA_DIR") {
        if !d.is_empty() {
            return PathBuf::from(d);
        }
    }
    if let Ok(d) = std::env::var("XDG_DATA_HOME") {
        if !d.is_empty() {
            return PathBuf::from(d).join("flaircon");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".local/share/flaircon")
}

/// Atomic file write: write to a temp sibling, fsync, rename.
/// A crash mid-write never leaves a torn save/config file.
pub fn atomic_write(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp-write");
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}
