//! Real local accounts stored in `acct.json` (no server, no plaintext PINs).
//!
//! Path resolution, in order:
//!   1. `$FLAIRCON_ACCT` (explicit file path)
//!   2. `~/.config/flaircon/acct.json`
//!   3. `./acct.json` when `HOME` is unset/empty
//!
//! Schema (version 1):
//! ```json
//! { "version": 1,
//!   "accounts": [ { "id": "guest", "username": "Guest",
//!                   "avatar_color": "#54677f",
//!                   "pin_hash": null, "salt": null,
//!                   "created_at": 0, "last_played": null } ],
//!   "active_account": "guest" }
//! ```
//! `pin_hash` is hex(SHA-256(salt_hex + ":" + pin)) with a per-account
//! random salt (hex, from /dev/urandom). The PIN itself is never stored.
//! This is a local profile lock, not a credential vault: a short PIN is
//! brute-forceable offline, so do not reuse a real password as a PIN.
//!
//! First run seeds exactly one account: Guest (no PIN). No other account
//! is hardcoded; players create their own via sign-up or `--acct add`.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const SCHEMA_VERSION: u32 = 1;

/// Default shell accent (softened fiery orange) when an account has no
/// theme color yet — older acct.json files simply omit the field.
pub const DEFAULT_THEME: &str = "#ff8c42";

/// Theme palette offered in Settings (also accepted by name on the CLI).
/// Curated to stay readable on the dark neutral shell.
pub const THEME_PALETTE: &[(&str, &str)] = &[
    ("ember", "#ff8c42"),
    ("sky", "#87cefa"),
    ("violet", "#a17fe8"),
    ("green", "#7ee2a8"),
    ("pink", "#f07fae"),
    ("gold", "#ffd166"),
    ("teal", "#4fd8c4"),
    ("red", "#ff9a9a"),
];

/// Avatar palette offered at sign-up (also accepted by name on the CLI).
pub const PALETTE: &[(&str, &str)] = &[
    ("ember", "#e86a2a"),
    ("sky", "#2e7fc2"),
    ("teal", "#1f9d8f"),
    ("pink", "#c24f7e"),
    ("violet", "#6d4fc2"),
    ("gold", "#b8860b"),
    ("slate", "#54677f"),
    ("green", "#2e9e5b"),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub username: String,
    pub avatar_color: String,
    /// Per-user shell accent color ("#rrggbb"). Absent in older
    /// acct.json files -> DEFAULT_THEME. Backward compatible.
    #[serde(default = "default_theme")]
    pub theme_color: String,
    #[serde(default)]
    pub pin_hash: Option<String>,
    #[serde(default)]
    pub salt: Option<String>,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub last_played: Option<i64>,
}

fn default_theme() -> String {
    DEFAULT_THEME.to_string()
}

impl Account {
    pub fn has_pin(&self) -> bool {
        self.pin_hash.is_some()
    }
    pub fn initial(&self) -> String {
        self.username
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "?".to_string())
    }
    pub fn check_pin(&self, pin: &str) -> bool {
        match (&self.pin_hash, &self.salt) {
            (Some(hash), Some(salt)) => &pin_hash(salt, pin) == hash,
            (None, _) => true, // no PIN set: nothing to check
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcctFile {
    pub version: u32,
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub active_account: Option<String>,
}

impl AcctFile {
    pub fn seeded() -> Self {
        AcctFile {
            version: SCHEMA_VERSION,
            accounts: vec![Account {
                id: "guest".to_string(),
                username: "Guest".to_string(),
                avatar_color: "#54677f".to_string(),
                theme_color: DEFAULT_THEME.to_string(),
                pin_hash: None,
                salt: None,
                created_at: now_unix(),
                last_played: None,
            }],
            active_account: Some("guest".to_string()),
        }
    }
    pub fn active(&self) -> Option<&Account> {
        self.active_account
            .as_ref()
            .and_then(|id| self.accounts.iter().find(|a| &a.id == id))
            .or_else(|| self.accounts.first())
    }
    pub fn find(&self, username: &str) -> Option<&Account> {
        self.accounts
            .iter()
            .find(|a| a.username.eq_ignore_ascii_case(username))
    }
}

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `YYYY-MM-DD` (UTC) for a unix timestamp, for "last played" labels.
pub fn date_utc(unix: i64) -> String {
    // Civil-from-days algorithm (Howard Hinnant), no chrono needed.
    let days = unix.div_euclid(86_400) + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn acct_path() -> PathBuf {
    if let Ok(p) = std::env::var("FLAIRCON_ACCT") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    match std::env::var("HOME") {
        Ok(home) if !home.trim().is_empty() => {
            PathBuf::from(home).join(".config/flaircon/acct.json")
        }
        _ => PathBuf::from("./acct.json"),
    }
}

/// Load acct.json; seed + persist a Guest-only file on first run.
/// A corrupt file is reported, never silently overwritten.
pub fn load_or_seed(path: &PathBuf) -> Result<AcctFile, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let file: AcctFile = serde_json::from_str(&text)
                .map_err(|e| format!("{} is not valid acct.json: {e}", path.display()))?;
            if file.version != SCHEMA_VERSION {
                return Err(format!(
                    "{} has schema version {}, this shell understands {}",
                    path.display(),
                    file.version,
                    SCHEMA_VERSION
                ));
            }
            if file.accounts.is_empty() {
                return Err(format!("{} contains no accounts", path.display()));
            }
            Ok(file)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let file = AcctFile::seeded();
            save(path, &file)?;
            Ok(file)
        }
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

/// Atomic save: write a sibling temp file, then rename over the target.
pub fn save(path: &PathBuf, file: &AcctFile) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
    }
    let text = serde_json::to_string_pretty(file).map_err(|e| e.to_string())? + "\n";
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("cannot replace {}: {e}", path.display()))
}

pub fn validate_username(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.len() < 2 || name.len() > 24 {
        return Err("Username must be 2–24 characters.".to_string());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err("Username can use letters, numbers, _ - . only.".to_string());
    }
    if name.eq_ignore_ascii_case("add player") {
        return Err("That name is reserved.".to_string());
    }
    Ok(name.to_string())
}

pub fn validate_pin(pin: &str) -> Result<(), String> {
    if pin.is_empty() {
        return Ok(()); // PIN is optional
    }
    if !(4..=8).contains(&pin.len()) || !pin.chars().all(|c| c.is_ascii_digit()) {
        return Err("PIN must be 4–8 digits (or leave it empty).".to_string());
    }
    Ok(())
}

/// Accept a palette name ("ember") or a "#rrggbb" hex color.
pub fn resolve_color(input: &str) -> Result<String, String> {
    let input = input.trim();
    if let Some((_, hex)) = PALETTE
        .iter()
        .chain(THEME_PALETTE.iter())
        .find(|(n, _)| n.eq_ignore_ascii_case(input))
    {
        return Ok(hex.to_string());
    }
    let hex = input.strip_prefix('#').unwrap_or(input);
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Ok(format!("#{}", hex.to_lowercase()));
    }
    Err(format!(
        "Unknown color '{input}' (use #rrggbb or one of: {})",
        PALETTE.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")
    ))
}

fn random_salt_hex() -> String {
    let mut buf = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        if f.read_exact(&mut buf).is_ok() {
            return hex(&buf);
        }
    }
    // Fallback (no /dev/urandom): time + pid, hashed. Weaker, but a salt
    // only needs to be unique per account, not secret.
    let seed = format!("{}:{}", now_unix(), std::process::id());
    hex(&Sha256::digest(seed.as_bytes())[..16])
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn pin_hash(salt_hex: &str, pin: &str) -> String {
    hex(&Sha256::digest(format!("{salt_hex}:{pin}").as_bytes()))
}

fn make_id(file: &AcctFile, username: &str) -> String {
    let base: String = username
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let base = base.trim_matches('-');
    let base = if base.is_empty() { "player" } else { base };
    if !file.accounts.iter().any(|a| a.id == base) {
        return base.to_string();
    }
    for n in 2.. {
        let id = format!("{base}-{n}");
        if !file.accounts.iter().any(|a| a.id == id) {
            return id;
        }
    }
    unreachable!()
}

/// Create an account (validates + enforces uniqueness). Does not save;
/// the caller persists with `save` so UI and CLI share one path.
pub fn add_account(
    file: &mut AcctFile,
    username: &str,
    pin: &str,
    color: &str,
) -> Result<Account, String> {
    let username = validate_username(username)?;
    validate_pin(pin)?;
    let avatar_color = resolve_color(color)?;
    if file.find(&username).is_some() {
        return Err(format!("'{username}' is already taken on this console."));
    }
    let (pin_hash_v, salt) = if pin.is_empty() {
        (None, None)
    } else {
        let salt = random_salt_hex();
        (Some(pin_hash(&salt, pin)), Some(salt))
    };
    let account = Account {
        id: make_id(file, &username),
        username,
        theme_color: DEFAULT_THEME.to_string(),
        avatar_color,
        pin_hash: pin_hash_v,
        salt,
        created_at: now_unix(),
        last_played: None,
    };
    file.accounts.push(account.clone());
    Ok(account)
}

/// Sign in: verify PIN (if set), set active + last_played. Caller saves.
pub fn sign_in(file: &mut AcctFile, username: &str, pin: &str) -> Result<Account, String> {
    let idx = file
        .accounts
        .iter()
        .position(|a| a.username.eq_ignore_ascii_case(username.trim()))
        .ok_or_else(|| format!("No account named '{username}' on this console."))?;
    if file.accounts[idx].has_pin() && !file.accounts[idx].check_pin(pin) {
        return Err("Wrong PIN.".to_string());
    }
    file.accounts[idx].last_played = Some(now_unix());
    file.active_account = Some(file.accounts[idx].id.clone());
    Ok(file.accounts[idx].clone())
}

/// Set an account's theme/accent color (palette name or #rrggbb).
/// Caller saves. Returns the resolved hex.
pub fn set_theme(file: &mut AcctFile, username: &str, color: &str) -> Result<String, String> {
    let hex = resolve_color(color)?;
    let account = file
        .accounts
        .iter_mut()
        .find(|a| a.username.eq_ignore_ascii_case(username.trim()))
        .ok_or_else(|| format!("No account named '{username}' on this console."))?;
    account.theme_color = hex.clone();
    Ok(hex)
}
