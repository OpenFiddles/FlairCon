//! Real `.airp` packages: scan, inspect, safely extract, launch.
//!
//! Contract (AirP format 2): a `.airp` is a zip whose root holds
//! `package.json`:
//! ```json
//! { "format": 2, "name": "ember-racer", "version": "1.0.0",
//!   "description": "…", "maintainer": "OpenFiddles", "license": "MIT",
//!   "arch": ["x86_64"], "sha256": "…",
//!   "compat": { "systems": ["flaircon", "flairiumos"],
//!               "arch": ["x86_64"], "min_shell": "0.3",
//!               "codename": "Magic Console" },
//!   "images": { "icon": "files/share/images/icon.png",
//!               "hero": "files/share/images/hero.png",
//!               "screenshots": ["files/share/images/shot1.png"] } }
//! ```
//! `compat` says which OpenFiddles systems a package runs on; absent
//! means unknown (old packages still parse and launch, badged as such).
//! `images` paths live inside the payload; the shell reads them safely
//! (png/jpg only, size-capped) for title-card art.
//! and whose payload entrypoint is `files/bin/<name>` inside the zip.
//! (An optional `entrypoint`/`bin`/`executable` manifest field may name a
//! different file under `files/bin/`; only its basename is honored.)
//!
//! Where packages live: `$FLAIRCON_AIRP_DIR`, else `./airp`.
//! Where they extract: `$FLAIRCON_CACHE`, else `~/.cache/flaircon`,
//! in a `<name>-<version>` subdirectory, freshly extracted per launch.
//!
//! Honesty notes: extraction rejects path-traversal entries and symlinks,
//! and the child runs with a scrubbed environment — but this is NOT a
//! sandbox. The launched program runs as the same user with full access
//! to the filesystem. The security prompt shows the real SHA-256 of the
//! file so a human can verify it; no signature verification exists yet.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command};

fn de_string_or_list<'de, D>(d: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum StringOrList {
        One(String),
        Many(Vec<String>),
    }
    Ok(match Option::<StringOrList>::deserialize(d)? {
        Some(StringOrList::One(s)) => s,
        Some(StringOrList::Many(v)) => v.join(", "),
        None => String::new(),
    })
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Manifest {
    #[serde(default)]
    #[allow(dead_code)] // recorded for format-2 completeness; not enforced yet
    pub format: Option<serde_json::Value>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub maintainer: String,
    #[serde(default)]
    pub license: String,
    /// Real format-2 packages carry `arch` as a list (["x86_64"]); accept
    /// a plain string too and normalize to a comma-joined string.
    #[serde(default, deserialize_with = "de_string_or_list")]
    pub arch: String,
    /// Hash recorded by the packager (of the payload, per AirP tooling).
    /// Displayed for comparison; the shell computes the whole-file hash
    /// itself and does not claim this field verifies the file.
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub entrypoint: Option<String>,
    #[serde(default)]
    pub bin: Option<String>,
    #[serde(default)]
    pub executable: Option<String>,
    #[serde(default)]
    pub compat: Option<Compat>,
    #[serde(default)]
    pub images: Option<Images>,
}


/// This console's identity for compat checks.
pub const SYSTEM_ID: &str = "flaircon";
pub const SYSTEM_LABEL: &str = "FlairCon";
pub const SYSTEM_CODENAME: &str = "Magic Console";
pub const SHELL_VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn system_label(id: &str) -> String {
    match id {
        "flaircon" => "FlairCon".to_string(),
        "flairiumos" => "FlairiumOS".to_string(),
        "flairos" => "FlairOS".to_string(),
        other => other.to_string(),
    }
}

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

#[derive(Debug, Clone, PartialEq)]
pub enum CompatStatus {
    /// Declares this system + arch (+ shell version satisfied).
    Compatible,
    /// No compat block (old package): launchable, badged unknown.
    Unknown,
    /// Declares other systems/arch or needs a newer shell: blocked.
    Incompatible(String),
}

fn version_tuple(v: &str) -> Vec<u64> {
    v.split('.')
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .collect()
}

impl Manifest {
    pub fn compat_status(&self) -> CompatStatus {
        let Some(compat) = &self.compat else {
            return CompatStatus::Unknown;
        };
        if !compat.systems.is_empty()
            && !compat
                .systems
                .iter()
                .any(|s| s.eq_ignore_ascii_case(SYSTEM_ID))
        {
            let list: Vec<String> = compat.systems.iter().map(|s| system_label(s)).collect();
            return CompatStatus::Incompatible(format!(
                "built for {}, not {SYSTEM_LABEL} ({SYSTEM_CODENAME})",
                list.join(", ")
            ));
        }
        let host_arch = std::env::consts::ARCH;
        if !compat.arch.is_empty()
            && !compat
                .arch
                .iter()
                .any(|a| a == "any" || a.eq_ignore_ascii_case(host_arch))
        {
            return CompatStatus::Incompatible(format!(
                "built for {} — this console is {host_arch}",
                compat.arch.join("/")
            ));
        }
        if let Some(min) = &compat.min_shell {
            if version_tuple(SHELL_VERSION) < version_tuple(min) {
                return CompatStatus::Incompatible(format!(
                    "needs shell >= {min} (this shell is {SHELL_VERSION})"
                ));
            }
        }
        CompatStatus::Compatible
    }

    /// Minimal badge line, e.g. "FlairCon ✓ · FlairiumOS ✓ · x86_64".
    pub fn compat_badges(&self) -> String {
        match &self.compat {
            None => "Compatibility unknown".to_string(),
            Some(compat) => {
                let mut parts: Vec<String> = compat
                    .systems
                    .iter()
                    .map(|s| format!("{} ✓", system_label(s)))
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
}

#[derive(Debug, Clone)]
pub struct Package {
    pub path: PathBuf,
    pub filename: String,
    pub size: u64,
    /// SHA-256 of the actual .airp file, computed by the shell.
    pub file_sha256: String,
    pub manifest: Manifest,
    /// Zip path of the entrypoint, e.g. `files/bin/ember-racer`.
    pub entrypoint: String,
    /// Set when the zip/manifest is broken; such packages are listed by
    /// the CLI but never offered as launchable tiles.
    pub error: Option<String>,
}

impl Package {
    pub fn display_name(&self) -> String {
        if self.manifest.name.is_empty() {
            self.filename.trim_end_matches(".airp").to_string()
        } else {
            self.manifest.name.clone()
        }
    }
    pub fn is_launchable(&self) -> bool {
        self.error.is_none()
    }
}

pub fn airp_dir() -> PathBuf {
    match std::env::var("FLAIRCON_AIRP_DIR") {
        Ok(d) if !d.trim().is_empty() => PathBuf::from(d),
        _ => PathBuf::from("./airp"),
    }
}

pub fn cache_base() -> PathBuf {
    if let Ok(d) = std::env::var("FLAIRCON_CACHE") {
        if !d.trim().is_empty() {
            return PathBuf::from(d);
        }
    }
    match std::env::var("HOME") {
        Ok(home) if !home.trim().is_empty() => PathBuf::from(home).join(".cache/flaircon"),
        _ => PathBuf::from("./.flaircon-cache"),
    }
}

fn sanitize(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let out = out.trim_matches(|c| c == '.' || c == '-').to_string();
    if out.is_empty() {
        "package".to_string()
    } else {
        out
    }
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f =
        std::fs::File::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(crate::accounts::hex(&hasher.finalize()))
}

fn inspect(path: &Path) -> Package {
    let filename = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut pkg = Package {
        path: path.to_path_buf(),
        filename,
        size,
        file_sha256: sha256_file(path).unwrap_or_default(),
        manifest: Manifest::default(),
        entrypoint: String::new(),
        error: None,
    };
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) => {
            pkg.error = Some(format!("cannot open: {e}"));
            return pkg;
        }
    };
    let mut zip = match zip::ZipArchive::new(file) {
        Ok(z) => z,
        Err(e) => {
            pkg.error = Some(format!("not a readable zip: {e}"));
            return pkg;
        }
    };
    let manifest_text = {
        let mut entry = match zip.by_name("package.json") {
            Ok(e) => e,
            Err(_) => {
                pkg.error = Some("missing package.json at zip root".to_string());
                return pkg;
            }
        };
        let mut s = String::new();
        if let Err(e) = entry.read_to_string(&mut s) {
            pkg.error = Some(format!("cannot read package.json: {e}"));
            return pkg;
        }
        s
    };
    match serde_json::from_str::<Manifest>(&manifest_text) {
        Ok(m) => pkg.manifest = m,
        Err(e) => {
            pkg.error = Some(format!("package.json is not valid: {e}"));
            return pkg;
        }
    }
    if pkg.manifest.name.is_empty() {
        pkg.error = Some("package.json has no name".to_string());
        return pkg;
    }
    let bin_name = pkg
        .manifest
        .entrypoint
        .clone()
        .or_else(|| pkg.manifest.bin.clone())
        .or_else(|| pkg.manifest.executable.clone())
        .map(|p| {
            Path::new(&p)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or(p)
        })
        .unwrap_or_else(|| pkg.manifest.name.clone());
    pkg.entrypoint = format!("files/bin/{bin_name}");
    if zip.by_name(&pkg.entrypoint).is_err() {
        pkg.error = Some(format!("entrypoint {} not in package", pkg.entrypoint));
    }
    pkg
}

/// Scan a directory for `*.airp` (non-recursive), sorted by filename.
/// A missing directory scans as empty — the shell still runs mock-only.
pub fn scan(dir: &Path) -> Vec<Package> {
    let mut paths: Vec<PathBuf> = match std::fs::read_dir(dir) {
        Ok(entries) => entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .map(|e| e.eq_ignore_ascii_case("airp"))
                    .unwrap_or(false)
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    paths.sort();
    paths.iter().map(|p| inspect(p)).collect()
}

pub fn find<'a>(packages: &'a [Package], name: &str) -> Option<&'a Package> {
    packages.iter().find(|p| {
        p.manifest.name.eq_ignore_ascii_case(name)
            || p.filename.eq_ignore_ascii_case(name)
            || p.filename
                .trim_end_matches(".airp")
                .eq_ignore_ascii_case(name)
    })
}

const MAX_ENTRIES: usize = 20_000;
const MAX_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Extract a package into `<cache>/<name>-<version>/`, freshly.
/// Rejects absolute/`..` paths (zip-slip) and symlink entries.
pub fn extract(pkg: &Package) -> Result<PathBuf, String> {
    let base = cache_base();
    let dest = base.join(format!(
        "{}-{}",
        sanitize(&pkg.manifest.name),
        sanitize(if pkg.manifest.version.is_empty() {
            "0"
        } else {
            &pkg.manifest.version
        })
    ));
    // Only ever clear a direct child of the cache base that we named.
    if dest.parent() != Some(base.as_path()) {
        return Err("refusing to extract outside the cache dir".to_string());
    }
    if dest.exists() {
        std::fs::remove_dir_all(&dest)
            .map_err(|e| format!("cannot clear {}: {e}", dest.display()))?;
    }
    std::fs::create_dir_all(&dest).map_err(|e| format!("cannot create {}: {e}", dest.display()))?;

    let file = std::fs::File::open(&pkg.path)
        .map_err(|e| format!("cannot open {}: {e}", pkg.path.display()))?;
    let mut zip =
        zip::ZipArchive::new(file).map_err(|e| format!("not a readable zip: {e}"))?;
    if zip.len() > MAX_ENTRIES {
        return Err(format!("package has too many entries ({})", zip.len()));
    }
    let mut total: u64 = 0;
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| format!("cannot read zip entry {i}: {e}"))?;
        let Some(rel) = entry.enclosed_name() else {
            return Err(format!(
                "refusing unsafe path in package: {}",
                entry.name()
            ));
        };
        if rel.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(format!("refusing unsafe path in package: {}", entry.name()));
        }
        // Reject symlinks (unix file type 0o120000) — they could point
        // outside the extraction dir for later entries to write through.
        if let Some(mode) = entry.unix_mode() {
            if mode & 0o170_000 == 0o120_000 {
                return Err(format!("refusing symlink in package: {}", entry.name()));
            }
        }
        let out = dest.join(&rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)
                .map_err(|e| format!("cannot create {}: {e}", out.display()))?;
            continue;
        }
        total = total.saturating_add(entry.size());
        if total > MAX_TOTAL_BYTES {
            return Err("package extracts to more than 2 GiB; refusing".to_string());
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        let mut outfile = std::fs::File::create(&out)
            .map_err(|e| format!("cannot write {}: {e}", out.display()))?;
        std::io::copy(&mut entry, &mut outfile)
            .map_err(|e| format!("cannot extract {}: {e}", entry.name()))?;
    }
    let entrypoint = dest.join(&pkg.entrypoint);
    if !entrypoint.is_file() {
        return Err(format!(
            "entrypoint {} missing after extraction",
            pkg.entrypoint
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&entrypoint, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("cannot chmod +x {}: {e}", entrypoint.display()))?;
    }
    Ok(dest)
}

pub struct Running {
    pub child: Child,
    pub name: String,
    pub version: String,
    pub pid: u32,
    pub extract_dir: PathBuf,
}

impl Running {
    /// Some(exit description) once the child has finished.
    pub fn poll_exit(&mut self) -> Option<String> {
        match self.child.try_wait() {
            Ok(Some(status)) => Some(match status.code() {
                Some(code) => format!("exited with code {code}"),
                None => "killed by signal".to_string(),
            }),
            Ok(None) => None,
            Err(e) => Some(format!("wait failed: {e}")),
        }
    }
    pub fn kill(&mut self) -> String {
        // Kill the whole process group (the child is its group leader),
        // so grandchildren (e.g. a game's helpers) don't outlive Close.
        #[cfg(unix)]
        unsafe {
            libc::kill(-(self.pid as i32), libc::SIGKILL);
        }
        let _ = self.child.kill();
        match self.child.wait() {
            Ok(status) => match status.code() {
                Some(code) => format!("killed (exit code {code})"),
                None => "killed by signal".to_string(),
            },
            Err(e) => format!("kill failed: {e}"),
        }
    }
}

/// Extra launch arguments: explicit args win; otherwise
/// `$FLAIRCON_LAUNCH_ARGS` split on whitespace (no quoting — documented).
/// This is how headless proof works, e.g.
/// `FLAIRCON_LAUNCH_ARGS="--screenshot /tmp/game.png"`.
pub fn launch_args(explicit: &[String]) -> Vec<String> {
    if !explicit.is_empty() {
        return explicit.to_vec();
    }
    std::env::var("FLAIRCON_LAUNCH_ARGS")
        .map(|s| s.split_whitespace().map(|w| w.to_string()).collect())
        .unwrap_or_default()
}

/// Extract + spawn with a scrubbed environment: only PATH, DISPLAY, HOME
/// and FLAIRCON_* pass through (plus FLAIRCON_ACCOUNT/AIRP_NAME/VERSION
/// set by the shell). cwd is the extraction dir.
pub fn launch(pkg: &Package, args: &[String], account: &str) -> Result<Running, String> {
    if let Some(err) = &pkg.error {
        return Err(format!("{} is not launchable: {err}", pkg.filename));
    }
    if let CompatStatus::Incompatible(reason) = pkg.manifest.compat_status() {
        return Err(format!(
            "{} cannot run here: {reason}",
            pkg.display_name()
        ));
    }
    let dir = extract(pkg)?;
    let entrypoint = dir.join(&pkg.entrypoint);
    let mut cmd = Command::new(&entrypoint);
    cmd.args(args)
        .current_dir(&dir)
        .env_clear()
        .env(
            "PATH",
            std::env::var("PATH").unwrap_or_else(|_| "/usr/local/bin:/usr/bin:/bin".to_string()),
        )
        .env("FLAIRCON_ACCOUNT", account)
        .env("FLAIRCON_AIRP_NAME", &pkg.manifest.name)
        .env("FLAIRCON_AIRP_VERSION", &pkg.manifest.version)
        .env("FLAIRCON_CACHE", cache_base());
    if let Ok(home) = std::env::var("HOME") {
        cmd.env("HOME", home);
    }
    if let Ok(display) = std::env::var("DISPLAY") {
        cmd.env("DISPLAY", display);
    }
    for (k, v) in std::env::vars() {
        if k.starts_with("FLAIRCON_") && k != "FLAIRCON_LAUNCH_ARGS" {
            cmd.env(k, v);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0); // own group: kill() takes the whole tree
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("cannot launch {}: {e}", entrypoint.display()))?;
    let pid = child.id();
    Ok(Running {
        child,
        name: pkg.display_name(),
        version: pkg.manifest.version.clone(),
        pid,
        extract_dir: dir,
    })
}


const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;

/// Read a declared image entry from the package zip, safely: path must
/// be a relative files/ path with a png/jpg/jpeg extension, entry size
/// capped, magic bytes checked. Returns (bytes, extension).
pub fn read_image(pkg: &Package, rel: &str) -> Option<(Vec<u8>, String)> {
    let lower = rel.to_lowercase();
    let ext = if lower.ends_with(".png") {
        "png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "jpg"
    } else {
        return None;
    };
    if rel.starts_with('/') || rel.split('/').any(|p| p == ".." || p.is_empty()) {
        return None;
    }
    if !rel.starts_with("files/") {
        return None;
    }
    let file = std::fs::File::open(&pkg.path).ok()?;
    let mut zip = zip::ZipArchive::new(file).ok()?;
    let mut entry = zip.by_name(rel).ok()?;
    if entry.size() > MAX_IMAGE_BYTES {
        return None;
    }
    if let Some(mode) = entry.unix_mode() {
        if mode & 0o170_000 == 0o120_000 {
            return None; // symlink
        }
    }
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes).ok()?;
    let magic_ok = match ext {
        "png" => bytes.starts_with(&[0x89, b'P', b'N', b'G']),
        _ => bytes.starts_with(&[0xFF, 0xD8, 0xFF]),
    };
    if !magic_ok {
        return None;
    }
    Some((bytes, ext.to_string()))
}

/// Extract hero/icon art to the cache and return file paths for the UI
/// image loader. Cached by package file hash so rescans are cheap.
pub fn art_paths(pkg: &Package) -> (Option<PathBuf>, Option<PathBuf>) {
    let Some(images) = &pkg.manifest.images else {
        return (None, None);
    };
    let dir = cache_base().join("art");
    let stem = format!(
        "{}-{}",
        sanitize(&pkg.manifest.name),
        &pkg.file_sha256[..12.min(pkg.file_sha256.len())]
    );
    let mut extract_one = |rel: &Option<String>, kind: &str| -> Option<PathBuf> {
        let rel = rel.as_ref()?;
        let (bytes, ext) = read_image(pkg, rel)?;
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join(format!("{stem}-{kind}.{ext}"));
        if !path.is_file() {
            std::fs::write(&path, &bytes).ok()?;
        }
        Some(path)
    };
    let hero = extract_one(&images.hero, "hero")
        .or_else(|| extract_one(&images.screenshots.first().cloned(), "hero"));
    let icon = extract_one(&images.icon, "icon");
    (hero, icon)
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KiB", "MiB", "GiB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}
