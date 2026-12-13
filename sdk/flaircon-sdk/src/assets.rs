//! Asset pipeline: load textures / fonts / audio / text from a
//! game package — either an extracted package directory or a
//! `.airp` file directly — with an in-memory cache.
//! Paths are package-relative, e.g. `files/share/images/hero.png`.
//! Traversal (`..`, absolute) is refused.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub enum AssetSource {
    Dir(PathBuf),
    Airp(PathBuf),
}

pub struct Assets {
    source: AssetSource,
    cache: HashMap<String, Vec<u8>>,
}

fn check_path(rel: &str) -> Result<(), String> {
    if rel.starts_with('/') || rel.split('/').any(|p| p == "..") {
        return Err(format!("unsafe asset path: {rel}"));
    }
    Ok(())
}

impl Assets {
    pub fn from_dir(dir: impl Into<PathBuf>) -> Self {
        Self { source: AssetSource::Dir(dir.into()), cache: HashMap::new() }
    }
    pub fn from_airp(path: impl Into<PathBuf>) -> Self {
        Self { source: AssetSource::Airp(path.into()), cache: HashMap::new() }
    }
    /// The running game's own assets: `$FLAIRCON_PACKAGE_DIR`,
    /// else current directory.
    pub fn own() -> Self {
        match std::env::var("FLAIRCON_PACKAGE_DIR") {
            Ok(d) if !d.is_empty() => Self::from_dir(d),
            _ => Self::from_dir("."),
        }
    }

    pub fn bytes(&mut self, rel: &str) -> Result<Vec<u8>, String> {
        check_path(rel)?;
        if let Some(hit) = self.cache.get(rel) {
            return Ok(hit.clone());
        }
        let data = match &self.source {
            AssetSource::Dir(dir) => {
                std::fs::read(dir.join(rel)).map_err(|e| format!("{rel}: {e}"))?
            }
            AssetSource::Airp(path) => {
                use std::io::Read;
                let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
                let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
                let mut entry = zip.by_name(rel).map_err(|e| format!("{rel}: {e}"))?;
                let mut buf = Vec::new();
                entry.read_to_end(&mut buf).map_err(|e| e.to_string())?;
                buf
            }
        };
        self.cache.insert(rel.into(), data.clone());
        Ok(data)
    }

    pub fn texture_png(&mut self, rel: &str) -> Result<image::RgbaImage, String> {
        let bytes = self.bytes(rel)?;
        image::load_from_memory(&bytes)
            .map(|i| i.to_rgba8())
            .map_err(|e| e.to_string())
    }
    pub fn text(&mut self, rel: &str) -> Result<String, String> {
        String::from_utf8(self.bytes(rel)?).map_err(|e| e.to_string())
    }
    pub fn sound(&mut self, rel: &str) -> Result<crate::audio::Sound, String> {
        crate::audio::Sound::from_wav_bytes(&self.bytes(rel)?)
    }
    /// Font bytes (TTF/OTF) for your text renderer of choice.
    pub fn font(&mut self, rel: &str) -> Result<Vec<u8>, String> {
        self.bytes(rel)
    }
    pub fn cached_count(&self) -> usize {
        self.cache.len()
    }
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }
    pub fn source_path(&self) -> &Path {
        match &self.source {
            AssetSource::Dir(p) | AssetSource::Airp(p) => p,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dir_assets_and_traversal_guard() {
        let dir = std::env::temp_dir().join(format!("flaircon-assets-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("files/share")).unwrap();
        std::fs::write(dir.join("files/share/hello.txt"), "hi").unwrap();
        let mut a = Assets::from_dir(&dir);
        assert_eq!(a.text("files/share/hello.txt").unwrap(), "hi");
        assert_eq!(a.cached_count(), 1);
        assert!(a.bytes("../secret").is_err());
        assert!(a.bytes("/etc/passwd").is_err());
    }
}
