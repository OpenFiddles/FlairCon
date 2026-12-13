//! .airp package metadata: read your own package.json
//! (compat systems/arch, images, achievements) and check
//! compatibility with the running system.

use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Compat {
    #[serde(default)]
    pub systems: Vec<String>,
    #[serde(default)]
    pub arch: Vec<String>,
    #[serde(default)]
    pub min_shell: Option<String>,
    #[serde(default)]
    pub codename: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Images {
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub hero: Option<String>,
    #[serde(default)]
    pub screenshots: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AchievementDef {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub target: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PackageMeta {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub compat: Option<Compat>,
    #[serde(default)]
    pub images: Option<Images>,
    #[serde(default)]
    pub achievements: Vec<AchievementDef>,
}

impl PackageMeta {
    pub fn from_json(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| e.to_string())
    }
    pub fn from_dir(dir: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(dir.join("package.json")).map_err(|e| e.to_string())?;
        Self::from_json(&text)
    }
    /// Read package.json from inside a .airp (zip) file.
    pub fn from_airp(path: &Path) -> Result<Self, String> {
        use std::io::Read;
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
        let mut entry = zip.by_name("package.json").map_err(|e| e.to_string())?;
        let mut text = String::new();
        entry.read_to_string(&mut text).map_err(|e| e.to_string())?;
        Self::from_json(&text)
    }

    /// Can this package run on `system` (e.g. "flaircon") + `arch`
    /// (e.g. "x86_64")? Missing compat block = unknown, allowed
    /// (backward compatible), reported via `CompatVerdict::Unknown`.
    pub fn check_compat(&self, system: &str, arch: &str) -> CompatVerdict {
        let Some(c) = &self.compat else {
            return CompatVerdict::Unknown;
        };
        if !c.systems.is_empty() && !c.systems.iter().any(|s| s == system) {
            return CompatVerdict::Incompatible(format!(
                "needs one of {:?}, this is {system}",
                c.systems
            ));
        }
        if !c.arch.is_empty() && !c.arch.iter().any(|a| a == arch) {
            return CompatVerdict::Incompatible(format!(
                "needs arch {:?}, this is {arch}",
                c.arch
            ));
        }
        CompatVerdict::Compatible
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompatVerdict {
    Compatible,
    Unknown,
    Incompatible(String),
}

pub fn current_arch() -> &'static str {
    std::env::consts::ARCH
}

/// Compare dotted versions: -1 / 0 / 1. Non-numeric parts = 0.
pub fn compare_versions(a: &str, b: &str) -> i32 {
    let pa: Vec<u64> = a.split('.').map(|p| p.parse().unwrap_or(0)).collect();
    let pb: Vec<u64> = b.split('.').map(|p| p.parse().unwrap_or(0)).collect();
    for i in 0..pa.len().max(pb.len()) {
        let (x, y) = (pa.get(i).copied().unwrap_or(0), pb.get(i).copied().unwrap_or(0));
        if x != y {
            return if x < y { -1 } else { 1 };
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compat_checks() {
        let m = PackageMeta::from_json(
            r#"{"name":"g","version":"1.0.0","compat":{"systems":["flaircon"],"arch":["x86_64"]}}"#,
        )
        .unwrap();
        assert_eq!(m.check_compat("flaircon", "x86_64"), CompatVerdict::Compatible);
        assert!(matches!(
            m.check_compat("flairiumos", "x86_64"),
            CompatVerdict::Incompatible(_)
        ));
        let old = PackageMeta::from_json(r#"{"name":"g"}"#).unwrap();
        assert_eq!(old.check_compat("flaircon", "x86_64"), CompatVerdict::Unknown);
    }
    #[test]
    fn versions() {
        assert_eq!(compare_versions("1.2.0", "1.10.0"), -1);
        assert_eq!(compare_versions("2.0", "2.0.0"), 0);
        assert_eq!(compare_versions("1.0.1", "1.0.0"), 1);
    }
}
