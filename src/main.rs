//! FlairCon shell v0.5 — OpenFiddles console (codename Magic Console).
//! Xbox-style art-first UI: hero art from .airp metadata fills Home,
//! LB/RB tabs, Guide dock, real local Store, per-user theme color,
//! custom cursor, any-standard-controller input, full Settings with
//! Android-style developer mode (tap Build 10 times).
//! Rust + Slint: real declarative UI elements (cards, pills, focus navigation),
//! software-rendered, no GPU needed.
//!
//! Real local accounts (`acct.json`, see accounts.rs), real `.airp`
//! packages with compat + images metadata (see airp.rs), a local-first
//! Store (see store.rs), system settings (see settings.rs) and evdev
//! controllers (see controller.rs). Tiles exist ONLY for packages
//! actually on disk — if it isn't on the console, it isn't shown.
//!
//! Run:        cargo run --release
//! Screenshot: cargo run --release -- --screenshot out.png [--screen NAME] [--select N]
//! Screens: home launch profiles signup setup keyboard cursor security games switcher dock pin store settings dev padtest store settings dev padtest
//! Accounts:   --acct list | --acct add <username> [pin] [color] |
//!             --acct whoami | --acct signin <username> [pin]
//! Packages:   --airp list | --airp launch <name> [--headless-test] [-- args...]
//! Store:      --store list | --store install <name> | --store uninstall <name>
//! Theme:      --acct theme <username> <#hex|name>
//! Demo:       --demo-register (scripted proof-video flow, real callbacks)
//! Env: FLAIRCON_ACCT, FLAIRCON_AIRP_DIR, FLAIRCON_CACHE, FLAIRCON_STORE_DIR,
//!      FLAIRCON_SETTINGS, FLAIRCON_LAUNCH_ARGS

mod accounts;
mod airp;
mod controller;
mod settings;
mod store;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
};
use slint::platform::{Platform, PlatformError, WindowAdapter};
use slint::{ComponentHandle, Model, ModelRc, PhysicalSize, SharedString, VecModel};

slint::include_modules!();

// ---------- shell state (real files + real child process) ----------

struct Shell {
    acct_path: PathBuf,
    accounts: accounts::AcctFile,
    settings_path: PathBuf,
    settings: settings::Settings,
    airp_dir: PathBuf,
    packages: Vec<airp::Package>,
    /// Games-tile index -> packages index. Only real installed packages.
    game_map: Vec<usize>,
    /// Home-card index -> packages index (None = the Store card).
    home_map: Vec<Option<usize>>,
    store_entries: Vec<store::IndexEntry>,
    running: Option<airp::Running>,
    pending_pkg: Option<usize>,
    sec_return: i32,
    pin_account: Option<usize>,
    pin_buffer: String,
    build_taps: u32,
    pad: Option<controller::Controller>,
    airp_sig: String,
    demo_step: i32,
}
type Shared = Rc<RefCell<Shell>>;

fn load_shell() -> Result<Shared, String> {
    let acct_path = accounts::acct_path();
    let accounts = accounts::load_or_seed(&acct_path)?;
    let settings_path = settings::settings_path();
    let settings = settings::load(&settings_path);
    let airp_dir = airp::airp_dir();
    let packages = airp::scan(&airp_dir);
    let store_entries = store::load_index(&store::store_dir())
        .map(|i| i.packages)
        .unwrap_or_default();
    let airp_sig = airp_signature(&airp_dir);
    Ok(Rc::new(RefCell::new(Shell {
        acct_path,
        accounts,
        settings_path,
        settings,
        airp_dir,
        packages,
        game_map: Vec::new(),
        home_map: Vec::new(),
        store_entries,
        running: None,
        pending_pkg: None,
        sec_return: 0,
        pin_account: None,
        pin_buffer: String::new(),
        build_taps: 0,
        pad: None,
        airp_sig,
        demo_step: -1,
    })))
}

fn parse_hex(s: &str) -> (u8, u8, u8) {
    let h = s.trim_start_matches('#');
    let v = u32::from_str_radix(h, 16).unwrap_or(0x54677f);
    ((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
fn color(s: &str) -> slint::Color {
    let (r, g, b) = parse_hex(s);
    slint::Color::from_rgb_u8(r, g, b)
}
fn color_light(s: &str) -> slint::Color {
    let (r, g, b) = parse_hex(s);
    let f = |c: u8| (c as f32 + (255.0 - c as f32) * 0.45) as u8;
    slint::Color::from_rgb_u8(f(r), f(g), f(b))
}

/// Stable per-package fallback color (packages without art still look
/// clean: solid Ember-family color + title, no fake art).
fn pkg_color(name: &str) -> &'static str {
    const COLORS: &[&str] = &[
        "#e86a2a", "#2e7fc2", "#1f9d8f", "#6d4fc2", "#c24f7e", "#b8860b", "#3f6fd8", "#2a9dc2",
    ];
    let h: usize = name.bytes().map(|b| b as usize).sum();
    COLORS[h % COLORS.len()]
}

fn glyph_of(name: &str) -> String {
    name.chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "▶".to_string())
}

/// Cheap directory signature for dynamic registration: rescan when the
/// set of .airp files (names + sizes) changes — add/remove a file and
/// tiles follow without a restart.
fn airp_signature(dir: &std::path::Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.to_lowercase().ends_with(".airp") {
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                parts.push(format!("{name}:{size}"));
            }
        }
    }
    parts.sort();
    parts.join("|")
}

/// Rescan packages + store index from disk and refresh the UI.
fn rescan(app: &AppWindow, shell: &Shared) {
    {
        let mut sh = shell.borrow_mut();
        sh.packages = airp::scan(&sh.airp_dir.clone());
        sh.store_entries = store::load_index(&store::store_dir())
            .map(|i| i.packages)
            .unwrap_or_default();
        sh.airp_sig = airp_signature(&sh.airp_dir.clone());
    }
    refresh(app, shell);
}

fn hero_image(pkg: &airp::Package) -> (slint::Image, bool) {
    let (hero, _icon) = airp::art_paths(pkg);
    match hero {
        Some(path) => match slint::Image::load_from_path(&path) {
            Ok(img) => (img, true),
            Err(_) => (slint::Image::default(), false),
        },
        None => (slint::Image::default(), false),
    }
}

/// Push real state (accounts, theme, packages, store, settings,
/// running process, controller) into the UI.
fn refresh(app: &AppWindow, shell: &Shared) {
    let mut sh = shell.borrow_mut();

    // Profiles: every acct.json account + Add player card.
    let active_id = sh.accounts.active().map(|a| a.id.clone()).unwrap_or_default();
    let mut profiles: Vec<Profile> = sh
        .accounts
        .accounts
        .iter()
        .map(|a| {
            let sub = if a.id == active_id {
                match a.last_played {
                    Some(t) => format!("Signed in · last played {}", accounts::date_utc(t)),
                    None => "Signed in".to_string(),
                }
            } else if a.username.eq_ignore_ascii_case("guest") {
                "Play without saving".to_string()
            } else if a.has_pin() {
                "Local account · PIN protected".to_string()
            } else {
                "Local account".to_string()
            };
            Profile {
                name: a.username.clone().into(),
                initial: a.initial().into(),
                sub: sub.into(),
                c1: color(&a.avatar_color),
                c2: color_light(&a.avatar_color),
            }
        })
        .collect();
    profiles.push(Profile {
        name: "Add player".into(),
        initial: "+".into(),
        sub: "Create a local account".into(),
        c1: color("#1f9d8f"),
        c2: color_light("#1f9d8f"),
    });
    let profile_count = profiles.len() as i32;
    app.set_profiles(ModelRc::new(VecModel::from(profiles)));
    if app.get_profile() >= profile_count {
        app.set_profile(profile_count - 1);
    }
    if let Some(a) = sh.accounts.active() {
        app.set_active_name(a.username.clone().into());
        app.set_active_initial(a.initial().into());
        app.set_active_c1(color(&a.avatar_color));
        app.set_active_c2(color_light(&a.avatar_color));
        // Per-user theme color drives the whole shell accent.
        app.set_accent(color(&a.theme_color));
        app.set_accent_hex(a.theme_color.clone().into());
        if let Some(i) = accounts::THEME_PALETTE
            .iter()
            .position(|(_, hex)| hex.eq_ignore_ascii_case(&a.theme_color))
        {
            app.set_theme_focus(i as i32);
        }
    }

    // Installed packages: ONLY .airp files actually on disk.
    let installed: Vec<usize> = sh
        .packages
        .iter()
        .enumerate()
        .filter(|(_, p)| p.is_launchable())
        .map(|(i, _)| i)
        .collect();
    app.set_real_count(installed.len() as i32);
    app.set_games_sub(
        format!(
            "{} installed · {} · R rescans — not on disk, not shown.",
            installed.len(),
            sh.airp_dir.display()
        )
        .into(),
    );

    // My games & apps grid.
    let mut games: Vec<GameTile> = Vec::new();
    sh.game_map.clear();
    for &idx in installed.iter().take(12) {
        let p = &sh.packages[idx];
        let hex = pkg_color(&p.manifest.name);
        let (hero, has_art) = hero_image(p);
        let desc = if p.manifest.description.is_empty() {
            format!("v{}", p.manifest.version)
        } else {
            format!("v{} · {}", p.manifest.version, p.manifest.description)
        };
        games.push(GameTile {
            name: p.display_name().into(),
            sub: desc.into(),
            glyph: glyph_of(&p.display_name()).into(),
            c1: color(hex),
            c2: color_light(hex),
            status: "Ready".into(),
            hero,
            has_art,
            compat: p.manifest.compat_badges().into(),
            compatible: matches!(
                p.manifest.compat_status(),
                airp::CompatStatus::Compatible | airp::CompatStatus::Unknown
            ),
        });
        sh.game_map.push(idx);
    }
    let game_count = games.len() as i32;
    app.set_games(ModelRc::new(VecModel::from(games)));
    if game_count > 0 && app.get_game_focus() >= game_count {
        app.set_game_focus(game_count - 1);
    }

    // Home: installed games first (art cards), Store card last.
    let mut tiles: Vec<Tile> = Vec::new();
    sh.home_map.clear();
    for &idx in installed.iter().take(5) {
        let p = &sh.packages[idx];
        let hex = pkg_color(&p.manifest.name);
        let (hero, has_art) = hero_image(p);
        tiles.push(Tile {
            name: p.display_name().into(),
            sub: format!("v{} · {}", p.manifest.version, p.manifest.compat_badges()).into(),
            glyph: glyph_of(&p.display_name()).into(),
            c1: color(hex),
            c2: color_light(hex),
            hero,
            has_art,
            is_store: false,
        });
        sh.home_map.push(Some(idx));
    }
    tiles.push(Tile {
        name: "AirP Store".into(),
        sub: "Get games · local index".into(),
        glyph: "⬢".into(),
        c1: color("#2a9dc2"),
        c2: color_light("#2a9dc2"),
        hero: slint::Image::default(),
        has_art: false,
        is_store: true,
    });
    sh.home_map.push(None);
    let tile_count = tiles.len() as i32;
    app.set_tiles(ModelRc::new(VecModel::from(tiles)));
    if app.get_selected() >= tile_count {
        app.set_selected(tile_count - 1);
    }
    if app.get_selected() < 0 {
        app.set_selected(0);
    }

    // Store: index entries with real install state from disk.
    let mut items: Vec<StoreItem> = Vec::new();
    for entry in &sh.store_entries {
        let state = store::state_for(entry, &sh.packages);
        let hex = pkg_color(&entry.name);
        // Art: from the installed copy if present, else from the store
        // payload file itself (read-only peek, nothing installed).
        let art_pkg = sh
            .packages
            .iter()
            .find(|p| p.manifest.name == entry.name)
            .cloned()
            .or_else(|| {
                if entry.is_available() {
                    let path = store::store_dir().join(&entry.file);
                    airp::scan(path.parent()?)
                        .into_iter()
                        .find(|p| p.path == path)
                } else {
                    None
                }
            });
        let (hero, has_art) = match &art_pkg {
            Some(p) => hero_image(p),
            None => (slint::Image::default(), false),
        };
        let size = if entry.size > 0 {
            format!(" · {}", airp::human_size(entry.size))
        } else {
            String::new()
        };
        items.push(StoreItem {
            name: entry.title().into(),
            sub: format!("v{}{} · {}", entry.version, size, entry.description).into(),
            glyph: glyph_of(&entry.title()).into(),
            c1: color(hex),
            c2: color_light(hex),
            hero,
            has_art,
            compat: entry.compat_badges().into(),
            state: state.label().into(),
            actionable: matches!(
                state,
                store::InstallState::Installed
                    | store::InstallState::UpdateAvailable { .. }
                    | store::InstallState::NotInstalled
            ),
        });
    }
    let store_count = items.len() as i32;
    app.set_store_items(ModelRc::new(VecModel::from(items)));
    if store_count > 0 && app.get_store_focus() >= store_count {
        app.set_store_focus(store_count - 1);
    }
    app.set_store_sub(
        format!(
            "Local index {} · installs verify SHA-256, then register on Home. No remote server yet.",
            store::store_dir().join("index.json").display()
        )
        .into(),
    );

    // Settings / developer mode.
    app.set_dev_mode(sh.settings.developer_mode);
    app.set_dev_overlay(sh.settings.dev_overlay);
    app.set_dev_fps(sh.settings.dev_fps);
    app.set_dev_verbose(sh.settings.dev_verbose);
    app.set_build_number(settings::BUILD_NUMBER.into());
    app.set_system_info(
        format!(
            "FlairCon {} (Magic Console)\n{} · {} · shell v{}\nAccounts: {} · Settings: {}",
            env!("CARGO_PKG_VERSION"),
            emberken_status(),
            std::env::consts::ARCH,
            airp::SHELL_VERSION,
            sh.acct_path.display(),
            sh.settings_path.display()
        )
        .into(),
    );
    app.set_display_info("1280×720 · software renderer (no GPU needed)".into());
    app.set_audio_info("Output follows the system / game. No mixer in this build.".into());
    app.set_network_info(format!(
        "Store index: local ({}){}",
        store::store_dir().display(),
        if sh.settings.store_index_url.is_empty() {
            " · remote URL not set".to_string()
        } else {
            format!(" · remote: {}", sh.settings.store_index_url)
        }
    ).into());
    let total: u64 = sh.packages.iter().map(|p| p.size).sum();
    app.set_storage_info(
        format!(
            "{} package(s), {} in {}\nCache: {}",
            sh.packages.len(),
            airp::human_size(total),
            sh.airp_dir.display(),
            airp::cache_base().display()
        )
        .into(),
    );
    app.set_security_info(
        format!(
            "Bootloader: {} — locked by default. The owner can unlock it in the Ctrl+D admin menu with the admin password (with clear warnings); whoever owns it next decides. Unlock state shows here and at boot; relock from the same menu. Developer mode is separate and does not unlock the bootloader. Compatibility is checked against FlairCon (Magic Console) · {} before launch.",
            if sh.settings.bootloader_unlocked {
                "UNLOCKED ⚠"
            } else {
                "locked"
            },
            std::env::consts::ARCH
        )
        .into(),
    );
    if let Some(pad) = &sh.pad {
        app.set_controller_status(pad.status().into());
    }

    // Running process (dock / switcher).
    match &sh.running {
        Some(r) => {
            app.set_has_running(true);
            app.set_running_name(r.name.clone().into());
            app.set_running_sub(format!("v{} · pid {} · running", r.version, r.pid).into());
        }
        None => app.set_has_running(false),
    }
}

fn show_security_pkg(app: &AppWindow, shell: &Shared, idx: usize, return_page: i32) {
    let p = {
        let mut sh = shell.borrow_mut();
        sh.pending_pkg = Some(idx);
        sh.sec_return = return_page;
        sh.packages[idx].clone()
    };
    let m = &p.manifest;
    let status = m.compat_status();
    let blocked = matches!(status, airp::CompatStatus::Incompatible(_));
    let compat_line = match &status {
        airp::CompatStatus::Compatible => format!("Runs on {}", m.compat_badges()),
        airp::CompatStatus::Unknown => {
            "Compatibility unknown — older package without compat metadata".to_string()
        }
        airp::CompatStatus::Incompatible(why) => format!("✗ {why}"),
    };
    let mut detail = format!(
        "File: {} ({} · {} bytes)\nSHA-256 (computed by the shell):\n{}\nVersion: {} · License: {}\nMaintainer: {} · Entrypoint: {}",
        p.filename,
        airp::human_size(p.size),
        p.size,
        p.file_sha256,
        if m.version.is_empty() { "?" } else { &m.version },
        if m.license.is_empty() { "unspecified" } else { &m.license },
        if m.maintainer.is_empty() { "unspecified" } else { &m.maintainer },
        p.entrypoint,
    );
    if !m.description.is_empty() {
        detail.push_str(&format!("\n{}", m.description));
    }
    if blocked {
        detail.push_str("\nThis package declares it cannot run here, so FlairCon will not launch it.");
    } else {
        detail.push_str(
            "\nAllow extracts it to the cache and runs it with a scrubbed environment (PATH, DISPLAY, HOME, FLAIRCON_*).",
        );
    }
    let (hero, has_art) = hero_image(&p);
    app.set_launch_hero(hero);
    app.set_launch_has_art(has_art);
    app.set_launch_c1(color(pkg_color(&m.name)));
    app.set_launch_c2(color_light(pkg_color(&m.name)));
    app.set_launch_glyph(glyph_of(&p.display_name()).into());
    app.set_sec_real(true);
    app.set_sec_blocked(blocked);
    app.set_sec_title(p.display_name().into());
    app.set_sec_sub(format!("{} · hash computed locally just now", p.filename).into());
    app.set_sec_compat(compat_line.into());
    app.set_sec_detail(detail.into());
    app.set_sec_error(SharedString::default());
    app.set_page(7);
}

fn sign_in_index(app: &AppWindow, shell: &Shared, idx: usize, pin: &str) -> Result<(), String> {
    let mut sh = shell.borrow_mut();
    let username = sh.accounts.accounts[idx].username.clone();
    accounts::sign_in(&mut sh.accounts, &username, pin)?;
    accounts::save(&sh.acct_path.clone(), &sh.accounts)?;
    drop(sh);
    app.set_profile(idx as i32);
    refresh(app, shell);
    app.set_page(0);
    Ok(())
}

fn emberken_status() -> String {
    if let Ok(v) = std::env::var("EMBERKEN_VERSION") {
        if !v.trim().is_empty() {
            return format!("EmberKen {} · latest release", v.trim());
        }
    }
    if let Ok(v) = std::fs::read_to_string("emberken.version") {
        if !v.trim().is_empty() {
            return format!("EmberKen {} · latest release", v.trim());
        }
    }
    // TODO: dynamically pull the newest EmberKen release and compare.
    "EmberKen: checking latest release…".to_string()
}

fn clock_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (h, m) = ((secs / 3600) % 24, (secs / 60) % 60);
    format!("{:02}:{:02}", h, m)
}

fn page_for_screen(screen: &str) -> i32 {
    match screen {
        "home" => 0,
        "launch" => 1,
        "profiles" => 2,
        "signup" => 3,
        "setup" => 4,
        "keyboard" => 5,
        "cursor" => 6,
        "security" => 7,
        "games" => 8,
        "switcher" => 9,
        "pin" => 10,
        "store" => 11,
        "settings" => 12,
        "dev" => 12,
        "padtest" => 14,
        "dock" => 0,
        _ => 0,
    }
}


/// Apply + persist a theme color for the active account.
fn apply_theme(app: &AppWindow, shell: &Shared, hex: &str, name: &str) {
    let result = (|| -> Result<String, String> {
        let mut sh = shell.borrow_mut();
        let username = sh
            .accounts
            .active()
            .map(|a| a.username.clone())
            .ok_or("no active account")?;
        let applied = accounts::set_theme(&mut sh.accounts, &username, hex)?;
        accounts::save(&sh.acct_path.clone(), &sh.accounts)?;
        Ok(format!("{username}'s color: {name} {applied} ✓"))
    })();
    match result {
        Ok(msg) => app.set_settings_msg(msg.into()),
        Err(e) => app.set_settings_msg(format!("Color: {e}").into()),
    }
    refresh(app, shell);
}

/// Route one controller action through the same UI state the keyboard
/// uses. Any standard pad (Xbox/PlayStation/Switch Pro/8BitDo/generic
/// HID) arrives here already mapped positionally by controller.rs.
fn pad_action(app: &AppWindow, shell: &Shared, action: controller::PadAction) {
    use controller::PadAction as A;
    app.set_pad_readout(format!("Last input: {action:?}").into());
    let page = app.get_page();
    match action {
        A::PrevSection | A::NextSection => {
            let cur = match page {
                0 => 0,
                8 => 1,
                11 => 2,
                12 => 3,
                _ => 0,
            };
            let next = if action == A::NextSection {
                (cur + 1) % 4
            } else {
                (cur + 3) % 4
            };
            app.invoke_tab_selected(next);
        }
        A::Dock => {
            if page == 0 {
                app.set_dock_open(!app.get_dock_open());
            } else {
                app.set_page(0);
                app.set_dock_open(true);
            }
        }
        A::Store => app.invoke_tab_selected(2),
        A::Profiles => app.set_page(2),
        A::Back => match page {
            7 => app.invoke_security_deny(),
            10 => app.set_page(2),
            0 => app.set_dock_open(false),
            _ => app.set_page(0),
        },
        A::Select => match page {
            0 => {
                if app.get_dock_open() {
                    app.set_dock_open(false);
                } else if app.get_tiles().row_count() > 0 {
                    app.invoke_home_selected(app.get_selected());
                }
            }
            2 => app.invoke_profile_selected(app.get_profile()),
            8 => {
                if app.get_games().row_count() > 0 {
                    app.invoke_game_selected(app.get_game_focus());
                }
            }
            11 => {
                if app.get_store_items().row_count() > 0 {
                    app.invoke_store_selected(app.get_store_focus());
                }
            }
            12 => {
                if app.get_settings_section() == 1 {
                    app.invoke_theme_selected(app.get_theme_focus());
                } else if app.get_settings_section() == 9 {
                    app.invoke_build_tapped();
                }
            }
            7 => app.invoke_security_allow(),
            _ => {}
        },
        A::Left | A::Right | A::Up | A::Down => {
            let (dx, dy) = match action {
                A::Left => (-1, 0),
                A::Right => (1, 0),
                A::Up => (0, -1),
                _ => (0, 1),
            };
            match page {
                0 => {
                    let n = app.get_tiles().row_count() as i32;
                    if n > 0 {
                        app.set_selected((app.get_selected() + dx).clamp(0, n - 1));
                    }
                }
                2 => {
                    let n = app.get_profiles().row_count() as i32;
                    if n > 0 {
                        app.set_profile((app.get_profile() + dx).clamp(0, n - 1));
                    }
                }
                8 => {
                    let n = app.get_games().row_count() as i32;
                    if n > 0 {
                        app.set_game_focus(
                            (app.get_game_focus() + dx + dy * 4).clamp(0, n - 1),
                        );
                    }
                }
                11 => {
                    let n = app.get_store_items().row_count() as i32;
                    if n > 0 {
                        app.set_store_focus((app.get_store_focus() + dy).clamp(0, n - 1));
                    }
                }
                12 => {
                    if dy != 0 {
                        let max = if shell.borrow().settings.developer_mode { 11 } else { 10 };
                        app.invoke_settings_selected(
                            (app.get_settings_section() + dy).clamp(0, max),
                        );
                    } else if app.get_settings_section() == 1 {
                        app.set_theme_focus((app.get_theme_focus() + dx).clamp(0, 7));
                    }
                }
                5 => {
                    app.set_kb_focus((app.get_kb_focus() + dx + dy * 10).clamp(0, 29));
                }
                6 => {
                    app.set_cursor_x((app.get_cursor_x() + dx as f32 * 36.0).clamp(20.0, 1240.0));
                    app.set_cursor_y((app.get_cursor_y() + dy as f32 * 36.0).clamp(20.0, 680.0));
                }
                _ => {}
            }
        }
    }
}


/// Scripted proof-video flow (--demo-register): drives the REAL UI
/// callbacks on a timer so x11grab can record it. Assumes Luanti is
/// NOT installed at start (demo airp dir) and IS in the store index.
/// Steps: Games (no Luanti) → Store → install Luanti → Games (tile
/// registered) → security prompt → Allow → Luanti runs → guide dock.
fn demo_tick(app: &AppWindow, shell: &Shared, tick: u32) {
    let step = shell.borrow().demo_step;
    if step < 0 {
        return;
    }
    // ~120 ms ticks; schedule in seconds.
    let at = |sec: u32| tick == sec * 8;
    let set_step = |n: i32| shell.borrow_mut().demo_step = n;
    if at(1) && step == 0 {
        app.invoke_tab_selected(1); // My games & apps — no Luanti tile
        app.set_toast("Luanti is not on this console yet — no tile".into());
        set_step(1);
    } else if at(6) && step == 1 {
        app.invoke_tab_selected(2); // Store
        // Focus the Luanti entry.
        let idx = shell
            .borrow()
            .store_entries
            .iter()
            .position(|e| e.name.eq_ignore_ascii_case("luanti"))
            .unwrap_or(0);
        app.set_store_focus(idx as i32);
        set_step(2);
    } else if at(10) && step == 2 {
        app.invoke_store_selected(app.get_store_focus()); // Install (hash-verified)
        set_step(3);
    } else if at(14) && step == 3 {
        app.invoke_tab_selected(1); // Games — Luanti tile now registered
        let idx = shell
            .borrow()
            .game_map
            .iter()
            .position(|&pi| {
                shell.borrow().packages[pi]
                    .manifest
                    .name
                    .eq_ignore_ascii_case("luanti")
            })
            .unwrap_or(0);
        app.set_game_focus(idx as i32);
        app.set_toast("Luanti registered ✓ — it is on disk now".into());
        set_step(4);
    } else if at(19) && step == 4 {
        app.invoke_game_selected(app.get_game_focus()); // security prompt
        set_step(5);
    } else if at(24) && step == 5 {
        app.invoke_security_allow(); // launch Luanti for real
        set_step(6);
    } else if at(34) && step == 6 {
        app.set_page(0);
        app.set_dock_open(true); // guide: Luanti running/connected
        set_step(7);
    } else if at(40) && step == 7 {
        app.set_dock_open(false);
        app.invoke_tab_selected(0); // Home with Luanti art card
        // Focus Luanti card for the hero-art shot.
        let idx = shell
            .borrow()
            .home_map
            .iter()
            .position(|m| {
                m.map(|pi| {
                    shell.borrow().packages[pi]
                        .manifest
                        .name
                        .eq_ignore_ascii_case("luanti")
                })
                .unwrap_or(false)
            })
            .unwrap_or(0);
        app.set_selected(idx as i32);
        set_step(8);
    } else if at(46) && step == 8 {
        set_step(9);
        let _ = slint::quit_event_loop();
    }
}

/// Wire every UI callback to real behavior. Returns the poll timer
/// (keep it alive for the life of the window).
fn configure(
    app: &AppWindow,
    selected: i32,
    page: i32,
    dock: bool,
    shell: &Shared,
) -> slint::Timer {
    app.set_selected(selected.max(0));
    app.set_intro(1.0);
    app.set_dock_open(dock);
    if page == 6 {
        app.set_cursor_mode(true);
    }
    app.set_emberken_status(emberken_status().into());
    app.set_clock(clock_utc().into());
    // Profile focus starts on the active account.
    {
        let sh = shell.borrow();
        if let Some(active) = sh.accounts.active() {
            if let Some(i) = sh.accounts.accounts.iter().position(|a| a.id == active.id) {
                app.set_profile(i as i32);
            }
        }
    }
    if shell.borrow().pad.is_none() {
        shell.borrow_mut().pad = Some(controller::Controller::start());
    }
    refresh(app, shell);
    app.set_page(page);
    if page == 7 {
        // Screenshot/direct entry: first installed package's real prompt.
        let first_real = shell
            .borrow()
            .packages
            .iter()
            .position(|p| p.is_launchable());
        match first_real {
            Some(idx) => show_security_pkg(app, shell, idx, 0),
            None => app.set_page(11),
        }
    }
    if page == 12 {
        if let Ok(sec) = std::env::var("FLAIRCON_SETTINGS_SECTION") {
            if let Ok(n) = sec.parse::<i32>() {
                app.set_settings_section(n.clamp(0, 11));
            }
        }
    }
    if page == 12 && shell.borrow().settings.developer_mode {
        // --screen dev lands on Developer options when unlocked.
        if std::env::var("FLAIRCON_SCREEN_DEV").is_ok() {
            app.set_settings_section(11);
        }
    }
    if page == 10 {
        // PIN screenshot: first PIN account, else active account.
        let sh = shell.borrow();
        let idx = sh
            .accounts
            .accounts
            .iter()
            .position(|a| a.has_pin())
            .unwrap_or(0);
        if let Some(a) = sh.accounts.accounts.get(idx) {
            app.set_pin_name(a.username.clone().into());
            app.set_pin_initial(a.initial().into());
            app.set_pin_c1(color(&a.avatar_color));
            app.set_pin_c2(color_light(&a.avatar_color));
        }
    }

    let weak = app.as_weak();
    app.on_quit(|| {
        let _ = slint::quit_event_loop();
    });

    // Profiles ------------------------------------------------------
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_profile_selected(move |i| {
            let Some(app) = weak.upgrade() else { return };
            let idx = i.max(0) as usize;
            let account = shell.borrow().accounts.accounts.get(idx).cloned();
            match account {
                None => app.set_page(3), // Add player card
                Some(a) if a.has_pin() => {
                    {
                        let mut sh = shell.borrow_mut();
                        sh.pin_account = Some(idx);
                        sh.pin_buffer.clear();
                    }
                    app.set_pin_name(a.username.clone().into());
                    app.set_pin_initial(a.initial().into());
                    app.set_pin_c1(color(&a.avatar_color));
                    app.set_pin_c2(color_light(&a.avatar_color));
                    app.set_pin_length(0);
                    app.set_pin_error(SharedString::default());
                    app.set_page(10);
                }
                Some(_) => {
                    if let Err(e) = sign_in_index(&app, &shell, idx, "") {
                        eprintln!("sign-in failed: {e}");
                    }
                }
            }
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_guest_selected(move || {
            let Some(app) = weak.upgrade() else { return };
            let idx = shell
                .borrow()
                .accounts
                .accounts
                .iter()
                .position(|a| a.username.eq_ignore_ascii_case("guest"))
                .unwrap_or(0);
            app.invoke_profile_selected(idx as i32);
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_pin_key(move |key| {
            let Some(app) = weak.upgrade() else { return };
            let key = key.to_string();
            match key.as_str() {
                "Escape" => {
                    shell.borrow_mut().pin_buffer.clear();
                    app.set_pin_length(0);
                    app.set_page(2);
                }
                "\r" | "\n" | "✓" => {
                    let (idx, pin) = {
                        let sh = shell.borrow();
                        (sh.pin_account, sh.pin_buffer.clone())
                    };
                    match idx {
                        Some(idx) => match sign_in_index(&app, &shell, idx, &pin) {
                            Ok(()) => {
                                shell.borrow_mut().pin_buffer.clear();
                                app.set_pin_length(0);
                                app.set_pin_error(SharedString::default());
                            }
                            Err(e) => {
                                shell.borrow_mut().pin_buffer.clear();
                                app.set_pin_length(0);
                                app.set_pin_error(e.into());
                            }
                        },
                        None => app.set_page(2),
                    }
                }
                "\u{8}" | "\u{7f}" | "⌫" => {
                    let mut sh = shell.borrow_mut();
                    sh.pin_buffer.pop();
                    app.set_pin_length(sh.pin_buffer.len() as i32);
                }
                d if d.len() == 1 && d.chars().all(|c| c.is_ascii_digit()) => {
                    let mut sh = shell.borrow_mut();
                    if sh.pin_buffer.len() < 8 {
                        sh.pin_buffer.push_str(d);
                    }
                    app.set_pin_length(sh.pin_buffer.len() as i32);
                }
                _ => {}
            }
        });
    }

    // Sign up -------------------------------------------------------
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_signup_edited(move || {
            let Some(app) = weak.upgrade() else { return };
            let name = app.get_signup_username().to_string();
            app.set_signup_initial(
                name.trim()
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_else(|| "?".to_string())
                    .into(),
            );
            app.set_signup_error(SharedString::default());
            let hint = match accounts::validate_username(&name) {
                Err(e) => e,
                Ok(valid) => {
                    if shell.borrow().accounts.find(&valid).is_some() {
                        format!("'{valid}' is already taken on this console.")
                    } else {
                        format!("'{valid}' is available ✓")
                    }
                }
            };
            app.set_signup_hint(hint.into());
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_create_account(move || {
            let Some(app) = weak.upgrade() else { return };
            let username = app.get_signup_username().to_string();
            let pin = app.get_signup_pin().to_string();
            let color_idx = (app.get_signup_color().max(0) as usize)
                .min(accounts::PALETTE.len() - 1);
            let color_name = accounts::PALETTE[color_idx].0;
            let result = (|| -> Result<usize, String> {
                let mut sh = shell.borrow_mut();
                let account =
                    accounts::add_account(&mut sh.accounts, &username, &pin, color_name)?;
                accounts::save(&sh.acct_path.clone(), &sh.accounts)?;
                let idx = sh
                    .accounts
                    .accounts
                    .iter()
                    .position(|a| a.id == account.id)
                    .unwrap_or(0);
                Ok(idx)
            })();
            match result {
                Ok(idx) => {
                    app.set_signup_username(SharedString::default());
                    app.set_signup_pin(SharedString::default());
                    app.set_signup_error(SharedString::default());
                    if let Err(e) = sign_in_index(&app, &shell, idx, &pin) {
                        app.set_signup_error(e.into());
                    }
                }
                Err(e) => app.set_signup_error(e.into()),
            }
        });
    }

    // Home / games / store / settings ------------------------------
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_tab_selected(move |i| {
            let Some(app) = weak.upgrade() else { return };
            app.set_dock_open(false);
            match i {
                1 => {
                    rescan(&app, &shell);
                    app.set_page(8);
                }
                2 => {
                    rescan(&app, &shell);
                    app.set_page(11);
                }
                3 => {
                    refresh(&app, &shell);
                    app.set_page(12);
                }
                _ => {
                    rescan(&app, &shell);
                    app.set_page(0);
                }
            }
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_rescan(move || {
            let Some(app) = weak.upgrade() else { return };
            rescan(&app, &shell);
            let n = shell.borrow().packages.iter().filter(|p| p.is_launchable()).count();
            app.set_toast(format!("Rescanned — {n} installed package(s)").into());
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_home_selected(move |i| {
            let Some(app) = weak.upgrade() else { return };
            let mapped = shell.borrow().home_map.get(i.max(0) as usize).copied().flatten();
            match mapped {
                Some(idx) => show_security_pkg(&app, &shell, idx, 0),
                None => {
                    rescan(&app, &shell);
                    app.set_page(11); // Store card
                }
            }
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_game_selected(move |i| {
            let Some(app) = weak.upgrade() else { return };
            let mapped = shell.borrow().game_map.get(i.max(0) as usize).copied();
            if let Some(idx) = mapped {
                show_security_pkg(&app, &shell, idx, 8);
            }
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_store_selected(move |i| {
            let Some(app) = weak.upgrade() else { return };
            let (entry, state, airp_dir) = {
                let sh = shell.borrow();
                let Some(entry) = sh.store_entries.get(i.max(0) as usize).cloned() else {
                    return;
                };
                let state = store::state_for(&entry, &sh.packages);
                (entry, state, sh.airp_dir.clone())
            };
            let result = match state {
                store::InstallState::NotInstalled | store::InstallState::UpdateAvailable { .. } => {
                    store::install(&entry, &store::store_dir(), &airp_dir)
                        .map(|_| format!("{} installed — registered on Home ✓", entry.title()))
                }
                store::InstallState::Installed => store::uninstall(&entry.name, &airp_dir)
                    .map(|n| format!("{} uninstalled ({n} file) — tile removed", entry.title())),
                store::InstallState::ComingSoon => {
                    Ok(format!("{} is coming soon — not installable yet", entry.title()))
                }
                store::InstallState::Incompatible => Ok(format!(
                    "{} can't run on FlairCon ({}) — not installed",
                    entry.title(),
                    std::env::consts::ARCH
                )),
            };
            match result {
                Ok(msg) => app.set_toast(msg.into()),
                Err(e) => app.set_toast(format!("Store: {e}").into()),
            }
            rescan(&app, &shell);
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_theme_selected(move |i| {
            let Some(app) = weak.upgrade() else { return };
            let idx = (i.max(0) as usize).min(accounts::THEME_PALETTE.len() - 1);
            let (name, hex) = accounts::THEME_PALETTE[idx];
            apply_theme(&app, &shell, hex, name);
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_theme_custom(move |hex| {
            let Some(app) = weak.upgrade() else { return };
            apply_theme(&app, &shell, &hex.to_string(), "custom");
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_settings_selected(move |i| {
            let Some(app) = weak.upgrade() else { return };
            let max = if shell.borrow().settings.developer_mode { 11 } else { 10 };
            app.set_settings_section(i.clamp(0, max));
            refresh(&app, &shell);
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_build_tapped(move || {
            let Some(app) = weak.upgrade() else { return };
            let msg = {
                let mut sh = shell.borrow_mut();
                let mut taps = sh.build_taps;
                let msg = settings::build_tap(&mut sh.settings, &mut taps);
                sh.build_taps = taps;
                if sh.settings.developer_mode {
                    let _ = settings::save(&sh.settings_path.clone(), &sh.settings);
                }
                msg
            };
            if let Some(msg) = msg {
                app.set_toast(msg.into());
            }
            refresh(&app, &shell);
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_dev_toggle(move |i| {
            let Some(app) = weak.upgrade() else { return };
            match i {
                3 => {
                    let path = shell.borrow().acct_path.clone();
                    let text = std::fs::read_to_string(&path)
                        .unwrap_or_else(|e| format!("(cannot read {}: {e})", path.display()));
                    app.set_dev_viewer(text.into());
                    return;
                }
                4 => {
                    let path = shell.borrow().settings_path.clone();
                    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| {
                        "(no settings.json yet — defaults in use)".to_string()
                    });
                    app.set_dev_viewer(text.into());
                    return;
                }
                _ => {}
            }
            {
                let mut sh = shell.borrow_mut();
                match i {
                    0 => sh.settings.dev_overlay = !sh.settings.dev_overlay,
                    1 => sh.settings.dev_fps = !sh.settings.dev_fps,
                    2 => sh.settings.dev_verbose = !sh.settings.dev_verbose,
                    5 => {
                        settings::disable_developer_mode(&mut sh.settings);
                        sh.build_taps = 0;
                    }
                    _ => {}
                }
                let _ = settings::save(&sh.settings_path.clone(), &sh.settings);
            }
            if i == 5 {
                app.set_settings_section(9);
                app.set_toast("Developer mode off".into());
            }
            refresh(&app, &shell);
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_clear_cache(move || {
            let Some(app) = weak.upgrade() else { return };
            let cache = airp::cache_base();
            let mut removed = 0usize;
            if let Ok(entries) = std::fs::read_dir(&cache) {
                for e in entries.flatten() {
                    let p = e.path();
                    if p.is_dir() && std::fs::remove_dir_all(&p).is_ok() {
                        removed += 1;
                    }
                }
            }
            app.set_settings_msg(
                format!("Cleared {removed} cached extraction(s) from {}", cache.display()).into(),
            );
            refresh(&app, &shell);
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_security_allow(move || {
            let Some(app) = weak.upgrade() else { return };
            if app.get_sec_blocked() {
                app.set_sec_error("Blocked: this package cannot run on this system.".into());
                return;
            }
            let pending = shell.borrow().pending_pkg;
            match pending {
                Some(idx) => {
                    let (pkg, account) = {
                        let sh = shell.borrow();
                        (
                            sh.packages[idx].clone(),
                            sh.accounts
                                .active()
                                .map(|a| a.username.clone())
                                .unwrap_or_else(|| "Guest".to_string()),
                        )
                    };
                    // One real app at a time: close the previous child.
                    if let Some(mut old) = shell.borrow_mut().running.take() {
                        let how = old.kill();
                        eprintln!("closing previous app {}: {how}", old.name);
                    }
                    let args = airp::launch_args(&[]);
                    match airp::launch(&pkg, &args, &account) {
                        Ok(running) => {
                            app.set_launch_name(running.name.clone().into());
                            app.set_launch_sub(
                                format!(
                                    "Running {} v{} · pid {} · extracted to {}",
                                    running.name,
                                    running.version,
                                    running.pid,
                                    running.extract_dir.display()
                                )
                                .into(),
                            );
                            app.set_launch_glyph(
                                running
                                    .name
                                    .chars()
                                    .next()
                                    .map(|c| c.to_uppercase().to_string())
                                    .unwrap_or_else(|| "▶".to_string())
                                    .into(),
                            );
                            shell.borrow_mut().running = Some(running);
                            shell.borrow_mut().pending_pkg = None;
                            app.set_launch_progress(0.0);
                            refresh(&app, &shell);
                            app.set_page(1);
                        }
                        Err(e) => app.set_sec_error(format!("Launch failed: {e}").into()),
                    }
                }
                None => app.set_page(0),
            }
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_security_deny(move || {
            let Some(app) = weak.upgrade() else { return };
            let back = {
                let mut sh = shell.borrow_mut();
                sh.pending_pkg = None;
                sh.sec_return
            };
            app.set_page(back);
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_close_running(move || {
            let Some(app) = weak.upgrade() else { return };
            let taken = shell.borrow_mut().running.take();
            if let Some(mut running) = taken {
                let result = running.kill();
                eprintln!("closed {} (pid {}): {result}", running.name, running.pid);
                app.set_launch_sub(format!("{} closed: {result}", running.name).into());
            }
            refresh(&app, &shell);
        });
    }

    // Poll: child exit, controller input, dynamic registration
    // (airp dir signature), clock, and the scripted demo flow.
    let timer = slint::Timer::default();
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        let tick = Rc::new(Cell::new(0u32));
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(120),
            move || {
                let Some(app) = weak.upgrade() else { return };
                tick.set(tick.get() + 1);
                // Controller (any standard pad, hotplug handled inside).
                let actions = {
                    let mut sh = shell.borrow_mut();
                    match sh.pad.as_mut() {
                        Some(pad) => pad.poll(),
                        None => Vec::new(),
                    }
                };
                for action in actions {
                    pad_action(&app, &shell, action);
                }
                if tick.get() % 8 == 0 {
                    let status = shell
                        .borrow()
                        .pad
                        .as_ref()
                        .map(|p| p.status())
                        .unwrap_or_else(|| "No controller".to_string());
                    app.set_controller_status(status.into());
                    app.set_clock(clock_utc().into());
                    // Dynamic registration: files added/removed on disk
                    // change tiles without a restart.
                    let sig = airp_signature(&shell.borrow().airp_dir.clone());
                    if sig != shell.borrow().airp_sig {
                        rescan(&app, &shell);
                        app.set_toast("Packages changed on disk — rescanned".into());
                    }
                }
                // Child exit state for dock/switcher.
                let exited = {
                    let mut sh = shell.borrow_mut();
                    match sh.running.as_mut() {
                        Some(r) => r.poll_exit().map(|how| (r.name.clone(), how)),
                        None => None,
                    }
                };
                if let Some((name, how)) = exited {
                    shell.borrow_mut().running = None;
                    eprintln!("{name} {how}");
                    if app.get_page() == 1 {
                        app.set_launch_sub(format!("{name} {how}").into());
                    }
                    refresh(&app, &shell);
                }
                demo_tick(&app, &shell, tick.get());
            },
        );
    }
    timer
}


// ---------- headless screenshot platform (software renderer, no display) ----------
struct HeadlessPlatform {
    slot: Rc<RefCell<Option<Rc<MinimalSoftwareWindow>>>>,
    clock: Rc<Cell<std::time::Duration>>,
}

impl Platform for HeadlessPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        window.set_size(PhysicalSize::new(1280, 720));
        *self.slot.borrow_mut() = Some(window.clone());
        Ok(window)
    }
    fn duration_since_start(&self) -> std::time::Duration {
        self.clock.get()
    }
}

fn render_frame(
    window: &MinimalSoftwareWindow,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    slint::platform::update_timers_and_animations();
    window.request_redraw();
    let (w, h) = (1280usize, 720usize);
    let mut buffer = vec![PremultipliedRgbaColor::default(); w * h];
    let mut rendered = false;
    window.draw_if_needed(|renderer| {
        renderer.render(&mut buffer, w);
        rendered = true;
    });
    if !rendered {
        return Err("software renderer produced no frame".into());
    }
    let mut rgb = Vec::with_capacity(w * h * 3);
    for px in &buffer {
        rgb.extend_from_slice(&[px.red, px.green, px.blue]);
    }
    Ok(png_encode(&rgb, w as u32, h as u32))
}

fn headless_app(
    selected: i32,
    page: i32,
    dock: bool,
    shell: &Shared,
) -> Result<
    (
        AppWindow,
        Rc<MinimalSoftwareWindow>,
        Rc<Cell<std::time::Duration>>,
        slint::Timer,
    ),
    Box<dyn std::error::Error>,
> {
    let slot: Rc<RefCell<Option<Rc<MinimalSoftwareWindow>>>> = Rc::new(RefCell::new(None));
    let clock = Rc::new(Cell::new(std::time::Duration::ZERO));
    slint::platform::set_platform(Box::new(HeadlessPlatform {
        slot: slot.clone(),
        clock: clock.clone(),
    }))
    .map_err(|e| format!("set_platform: {e:?}"))?;
    let app = AppWindow::new()?;
    let timer = configure(&app, selected, page, dock, shell);
    app.show()?;
    let window = slot
        .borrow()
        .clone()
        .ok_or("window adapter was not created")?;
    Ok((app, window, clock, timer))
}

/// Render an animation sequence: entrance, focus spring, launch transition.
fn frames(dir: &str, shell: &Shared) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(dir)?;
    let (app, window, clock, _timer) = headless_app(1, 0, false, shell)?;
    app.set_intro(0.0);
    for frame in 0..66u32 {
        clock.set(std::time::Duration::from_millis((frame as u64) * 33));
        if frame == 1 {
            app.set_intro(1.0); // entrance animation
        }
        if frame == 26 {
            app.set_selected(2); // focus springs to Games
        }
        if frame == 44 {
            app.set_launch_progress(0.0);
            app.set_page(1); // launch transition
        }
        let png = render_frame(&window)?;
        std::fs::write(format!("{dir}/frame_{frame:03}.png"), png)?;
    }
    println!("wrote 66 frames to {dir}");
    Ok(())
}


/// Proof-video frames: drive the REAL callbacks headlessly (the
/// sandbox lacks libxkbcommon-x11 for a live winit window) and render
/// each step. Luanti itself is captured separately under Xvfb and the
/// segments are assembled with ffmpeg — see README "Proof video".
fn demo_frames(dir: &str, shell: &Shared) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(dir)?;
    let (app, window, clock, _timer) = headless_app(0, 0, false, shell)?;
    let mut n = 0;
    let mut shot = |app: &AppWindow, label: &str| -> Result<(), Box<dyn std::error::Error>> {
        n += 1;
        clock.set(std::time::Duration::from_millis(2000 + n as u64 * 400));
        let png = render_frame(&window)?;
        let path = format!("{dir}/{n:02}-{label}.png");
        std::fs::write(&path, png)?;
        println!("frame {path} (page {})", app.get_page());
        Ok(())
    };
    // (a) Games WITHOUT luanti.airp on disk — no Luanti tile.
    app.invoke_tab_selected(1);
    app.set_toast("Luanti is not on this console yet — no tile".into());
    shot(&app, "games-no-luanti")?;
    // (b) Store → install Luanti (hash-verified) → tile registers.
    app.invoke_tab_selected(2);
    let ei = shell
        .borrow()
        .store_entries
        .iter()
        .position(|e| e.name.eq_ignore_ascii_case("luanti"))
        .ok_or("luanti not in store index")?;
    app.set_store_focus(ei as i32);
    shot(&app, "store-luanti")?;
    app.invoke_store_selected(ei as i32);
    shot(&app, "store-installed")?;
    app.invoke_tab_selected(1);
    let gi = shell
        .borrow()
        .game_map
        .iter()
        .position(|&pi| {
            shell.borrow().packages[pi]
                .manifest
                .name
                .eq_ignore_ascii_case("luanti")
        })
        .ok_or("luanti did not register after install")?;
    app.set_game_focus(gi as i32);
    app.set_toast("Luanti registered ✓ — it is on disk now".into());
    shot(&app, "games-luanti-registered")?;
    // (c) Security prompt with compat + real hash.
    app.invoke_game_selected(gi as i32);
    shot(&app, "security-luanti")?;
    // (d) Allow → real launch (Luanti window captured separately).
    app.invoke_security_allow();
    app.set_launch_progress(0.65);
    shot(&app, "launch-luanti")?;
    // (e) Guide dock showing it running, then Home hero art.
    app.set_page(0);
    app.set_dock_open(true);
    shot(&app, "dock-running")?;
    app.set_dock_open(false);
    app.invoke_tab_selected(0);
    let hi = shell
        .borrow()
        .home_map
        .iter()
        .position(|m| {
            m.map(|pi| {
                shell.borrow().packages[pi]
                    .manifest
                    .name
                    .eq_ignore_ascii_case("luanti")
            })
            .unwrap_or(false)
        })
        .unwrap_or(0);
    app.set_selected(hi as i32);
    shot(&app, "home-luanti-hero")?;
    // Cursor close-up.
    app.set_page(6);
    app.set_cursor_x(640.0);
    app.set_cursor_y(360.0);
    shot(&app, "cursor")?;
    if let Some(mut running) = shell.borrow_mut().running.take() {
        let how = running.kill();
        println!("demo child closed: {how}");
    }
    println!("demo frames done: {n}");
    Ok(())
}

fn screenshot(
    path: &str,
    selected: i32,
    page: i32,
    dock: bool,
    shell: &Shared,
) -> Result<(), Box<dyn std::error::Error>> {
    // Screenshots reflect real data: acct.json accounts on profiles,
    // real .airp tiles on games, first real package's hash on security.
    {
        let sh = shell.borrow();
        let names: Vec<&str> = sh
            .accounts
            .accounts
            .iter()
            .map(|a| a.username.as_str())
            .collect();
        println!(
            "accounts ({}): {} · active: {}",
            sh.acct_path.display(),
            names.join(", "),
            sh.accounts
                .active()
                .map(|a| a.username.as_str())
                .unwrap_or("none")
        );
        let real: Vec<String> = sh
            .packages
            .iter()
            .filter(|p| p.is_launchable())
            .map(|p| format!("{} v{}", p.display_name(), p.manifest.version))
            .collect();
        println!(
            "airp ({}): {}",
            sh.airp_dir.display(),
            if real.is_empty() {
                "no real packages".to_string()
            } else {
                real.join(", ")
            }
        );
    }
    let (app, window, clock, _timer) = headless_app(selected, page, dock, shell)?;
    app.set_intro(1.0);
    if page == 1 {
        app.set_launch_progress(0.65);
    }
    // settle animations at t=2s
    clock.set(std::time::Duration::from_millis(2000));
    let png = render_frame(&window)?;
    std::fs::write(path, png)?;
    println!("wrote {path} (1280x720)");
    Ok(())
}

/// Headless end-to-end proof of the real UI callbacks: create an account
/// through the sign-up form, sign back in through the PIN pad (wrong PIN
/// rejected first), open the first real .airp's security prompt, Allow it
/// (real extraction + subprocess), then close it. Mutates acct.json, so
/// point FLAIRCON_ACCT at a temp file. Launch args come from
/// FLAIRCON_LAUNCH_ARGS (e.g. "--screenshot /tmp/game.png").
fn self_test_ui(shell: &Shared) -> Result<(), Box<dyn std::error::Error>> {
    let (app, _window, _clock, _timer) = headless_app(1, 2, false, shell)?;
    let check = |cond: bool, label: &str| -> Result<(), Box<dyn std::error::Error>> {
        if cond {
            println!("PASS {label}");
            Ok(())
        } else {
            Err(format!("{label}").into())
        }
    };
    let user = std::env::var("FLAIRCON_SELFTEST_USER")
        .unwrap_or_else(|_| "selftest".to_string());
    // Sign up through the form fields + callback.
    app.set_page(3);
    app.set_signup_username(user.clone().into());
    app.set_signup_pin("2468".into());
    app.set_signup_color(2);
    app.invoke_create_account();
    check(app.get_page() == 0, "signup creates account and signs in")?;
    check(
        app.get_active_name() == user.as_str(),
        "home chip shows the new account",
    )?;
    check(
        shell.borrow().accounts.find(&user).is_some(),
        "account persisted in acct.json model",
    )?;
    // Sign in again via PIN pad: wrong PIN rejected, right PIN accepted.
    let idx = shell
        .borrow()
        .accounts
        .accounts
        .iter()
        .position(|a| a.username == user)
        .ok_or("selftest account vanished")?;
    app.set_page(2);
    app.invoke_profile_selected(idx as i32);
    check(app.get_page() == 10, "PIN account opens PIN pad")?;
    for d in ["1", "1", "1", "1", "✓"] {
        app.invoke_pin_key(d.into());
    }
    check(
        app.get_page() == 10 && !app.get_pin_error().is_empty(),
        "wrong PIN rejected",
    )?;
    for d in ["2", "4", "6", "8", "✓"] {
        app.invoke_pin_key(d.into());
    }
    check(app.get_page() == 0, "right PIN signs in")?;
    // First real .airp: security prompt carries its real hash, Allow runs it.
    let first_real = shell
        .borrow()
        .packages
        .iter()
        .position(|p| p.is_launchable());
    match first_real {
        Some(pkg_idx) => {
            let sha = shell.borrow().packages[pkg_idx].file_sha256.clone();
            app.set_page(8);
            app.invoke_game_selected(0);
            check(
                app.get_page() == 7 && app.get_sec_real(),
                "games tile opens real security prompt",
            )?;
            check(
                app.get_sec_detail().contains(&sha),
                "security prompt shows real SHA-256",
            )?;
            app.invoke_security_deny();
            check(app.get_page() == 8, "Deny returns to Games")?;
            app.invoke_game_selected(0);
            app.invoke_security_allow();
            check(app.get_page() == 1, "Allow goes to launch screen")?;
            check(app.get_has_running(), "dock/switcher state: running")?;
            let pid = shell
                .borrow()
                .running
                .as_ref()
                .map(|r| r.pid)
                .ok_or("no child process tracked")?;
            println!("child pid={pid}");
            // Give a fast-exiting game (e.g. --screenshot) a moment, then close.
            for _ in 0..40 {
                let exited = shell
                    .borrow_mut()
                    .running
                    .as_mut()
                    .and_then(|r| r.poll_exit());
                if let Some(how) = exited {
                    println!("child {how}");
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            app.invoke_close_running();
            check(!app.get_has_running(), "close terminates the child")?;
            check(shell.borrow().running.is_none(), "running state cleared")?;
        }
        None => println!("SKIP no real .airp package to launch"),
    }

    // Theme color: apply, persists per account in acct.json.
    app.invoke_theme_selected(2); // violet
    check(
        shell.borrow().accounts.active().map(|a| a.theme_color.clone())
            == Some(accounts::THEME_PALETTE[2].1.to_string()),
        "theme color applies to active account",
    )?;
    let reloaded = accounts::load_or_seed(&shell.borrow().acct_path.clone())
        .map_err(|e| e)?;
    check(
        reloaded.active().map(|a| a.theme_color.clone())
            == Some(accounts::THEME_PALETTE[2].1.to_string()),
        "theme color persists in acct.json",
    )?;

    // Developer mode: 10 Build taps unlock, persisted; disable works.
    app.set_page(12);
    app.invoke_settings_selected(9);
    for _ in 0..9 {
        app.invoke_build_tapped();
    }
    check(!app.get_dev_mode(), "9 build taps: still locked")?;
    check(
        app.get_toast().contains("1 step away"),
        "countdown toast at 9 taps",
    )?;
    app.invoke_build_tapped();
    check(app.get_dev_mode(), "10th build tap unlocks developer mode")?;
    let saved = settings::load(&shell.borrow().settings_path.clone());
    check(saved.developer_mode, "developer mode persisted in settings.json")?;
    app.invoke_settings_selected(11);
    check(app.get_settings_section() == 11, "developer options section opens")?;
    app.invoke_dev_toggle(5);
    check(!app.get_dev_mode(), "disable developer mode works")?;
    check(
        !settings::load(&shell.borrow().settings_path.clone()).developer_mode,
        "developer mode off persisted",
    )?;

    // Dynamic registration + store: install registers a tile,
    // uninstall removes it — without restarting the shell.
    {
        let entry_idx = shell
            .borrow()
            .store_entries
            .iter()
            .position(|e| e.is_available());
        if let Some(ei) = entry_idx {
            let name = shell.borrow().store_entries[ei].name.clone();
            let was_installed = shell
                .borrow()
                .packages
                .iter()
                .any(|p| p.manifest.name.eq_ignore_ascii_case(&name));
            app.invoke_tab_selected(2);
            if was_installed {
                app.invoke_store_selected(ei as i32); // uninstall
                check(
                    !shell.borrow().packages.iter().any(|p| {
                        p.manifest.name.eq_ignore_ascii_case(&name)
                    }),
                    "store uninstall removes the package (tile gone)",
                )?;
            }
            app.invoke_store_selected(ei as i32); // install
            check(
                shell
                    .borrow()
                    .packages
                    .iter()
                    .any(|p| p.manifest.name.eq_ignore_ascii_case(&name)),
                "store install registers the package (tile appears)",
            )?;
            check(
                app.get_games().row_count() > 0,
                "games grid shows registered tiles only",
            )?;
        } else {
            println!("SKIP no store index entry to install");
        }
    }

    // Incompatible package: blocked at the security prompt + launch.
    {
        let mut manifest = airp::Manifest::default();
        manifest.name = "incompatible-test".to_string();
        manifest.compat = Some(airp::Compat {
            systems: vec!["flairos".to_string()],
            arch: vec!["aarch64".to_string()],
            min_shell: None,
            codename: None,
        });
        check(
            matches!(
                manifest.compat_status(),
                airp::CompatStatus::Incompatible(_)
            ),
            "incompatible compat metadata detected",
        )?;
    }
    println!("SELF-TEST OK");
    Ok(())
}

// ---------- CLI: --acct / --airp (scriptable proof, no display) ----------

fn cli_acct(args: &[String]) -> Result<(), String> {
    let path = accounts::acct_path();
    let mut file = accounts::load_or_seed(&path)?;
    match args.first().map(|s| s.as_str()) {
        Some("list") => {
            println!("acct.json: {}", path.display());
            let active = file.active().map(|a| a.id.clone()).unwrap_or_default();
            for a in &file.accounts {
                println!(
                    "{} {} (id={}, color={}, pin={}, created={}, last_played={})",
                    if a.id == active { "*" } else { " " },
                    a.username,
                    a.id,
                    a.avatar_color,
                    if a.has_pin() { "set" } else { "none" },
                    accounts::date_utc(a.created_at),
                    a.last_played
                        .map(accounts::date_utc)
                        .unwrap_or_else(|| "never".to_string())
                );
            }
            Ok(())
        }
        Some("whoami") => match file.active() {
            Some(a) => {
                println!("{} (id={}, color={})", a.username, a.id, a.avatar_color);
                Ok(())
            }
            None => Err("no active account".to_string()),
        },
        Some("add") => {
            let username = args.get(1).ok_or("usage: --acct add <username> [pin] [color]")?;
            let mut pin = "";
            let mut color = "ember";
            for extra in &args[2..] {
                if (4..=8).contains(&extra.len())
                    && extra.chars().all(|c| c.is_ascii_digit())
                    && pin.is_empty()
                {
                    pin = extra;
                } else {
                    color = extra;
                }
            }
            let account = accounts::add_account(&mut file, username, pin, color)?;
            accounts::save(&path, &file)?;
            println!(
                "created {} (id={}, color={}, pin={}) in {}",
                account.username,
                account.id,
                account.avatar_color,
                if account.has_pin() { "set" } else { "none" },
                path.display()
            );
            Ok(())
        }
        Some("signin") => {
            let username = args.get(1).ok_or("usage: --acct signin <username> [pin]")?;
            let pin = args.get(2).map(|s| s.as_str()).unwrap_or("");
            let account = accounts::sign_in(&mut file, username, pin)?;
            accounts::save(&path, &file)?;
            println!("signed in as {} (id={})", account.username, account.id);
            Ok(())
        }
        Some("theme") => {
            let username = args.get(1).ok_or("usage: --acct theme <username> <#hex|name>")?;
            let hex = args.get(2).ok_or("usage: --acct theme <username> <#hex|name>")?;
            let applied = accounts::set_theme(&mut file, username, hex)?;
            accounts::save(&path, &file)?;
            println!("{username} theme color: {applied}");
            Ok(())
        }
        _ => Err(
            "usage: --acct list | --acct add <username> [pin] [color] | \
             --acct whoami | --acct signin <username> [pin] | \
             --acct theme <username> <#hex|name>"
                .to_string(),
        ),
    }
}

fn cli_airp(args: &[String]) -> Result<(), String> {
    let dir = airp::airp_dir();
    let packages = airp::scan(&dir);
    match args.first().map(|s| s.as_str()) {
        Some("list") => {
            println!("airp dir: {} ({} package(s))", dir.display(), packages.len());
            for p in &packages {
                match &p.error {
                    Some(err) => println!("! {} ({}): {err}", p.filename, airp::human_size(p.size)),
                    None => println!(
                        "{} v{} — {} [runs on: {} · {} · {} · entry {}]\n  file: {} ({} bytes) sha256={}",
                        p.display_name(),
                        p.manifest.version,
                        p.manifest.description,
                        p.manifest.compat_badges(),
                        p.manifest.license,
                        p.manifest.maintainer,
                        p.entrypoint,
                        p.filename,
                        p.size,
                        p.file_sha256
                    ),
                }
            }
            Ok(())
        }
        Some("launch") => {
            let name = args
                .get(1)
                .ok_or("usage: --airp launch <name> [--headless-test] [-- args...]")?;
            let headless_test = args.iter().any(|a| a == "--headless-test");
            let explicit: Vec<String> = match args.iter().position(|a| a == "--") {
                Some(pos) => args[pos + 1..].to_vec(),
                None => Vec::new(),
            };
            let pkg = airp::find(&packages, name)
                .ok_or_else(|| format!("no .airp package named '{name}' in {}", dir.display()))?
                .clone();
            let acct_path = accounts::acct_path();
            let account = accounts::load_or_seed(&acct_path)?
                .active()
                .map(|a| a.username.clone())
                .unwrap_or_else(|| "Guest".to_string());
            let launch_args = airp::launch_args(&explicit);
            println!(
                "launching {} v{} ({}, sha256={}) as {} with args {:?}",
                pkg.display_name(),
                pkg.manifest.version,
                pkg.filename,
                pkg.file_sha256,
                account,
                launch_args
            );
            let mut running = airp::launch(&pkg, &launch_args, &account)?;
            println!(
                "pid={} cwd={}",
                running.pid,
                running.extract_dir.display()
            );
            if headless_test {
                // Scriptable proof without a display: give it a moment
                // (games exit fast with --screenshot), then report + kill.
                let wait_ms: u64 = std::env::var("FLAIRCON_TEST_WAIT_MS")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1500);
                let deadline = std::time::Instant::now()
                    + std::time::Duration::from_millis(wait_ms);
                loop {
                    if let Some(how) = running.poll_exit() {
                        println!("{} (pid {}) {how}", running.name, running.pid);
                        return Ok(());
                    }
                    if std::time::Instant::now() >= deadline {
                        println!(
                            "{} (pid {}) still running after {wait_ms}ms; killing",
                            running.name, running.pid
                        );
                        println!("{}", running.kill());
                        return Ok(());
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            }
            let status = running
                .child
                .wait()
                .map_err(|e| format!("wait failed: {e}"))?;
            println!("{} {status}", running.name);
            match status.code() {
                Some(0) | None => Ok(()),
                Some(code) => Err(format!("{} exited with code {code}", running.name)),
            }
        }
        _ => Err(
            "usage: --airp list | --airp launch <name> [--headless-test] [-- args...]"
                .to_string(),
        ),
    }
}


fn cli_store(args: &[String]) -> Result<(), String> {
    let dir = store::store_dir();
    let index = store::load_index(&dir)?;
    let airp_dir = airp::airp_dir();
    let packages = airp::scan(&airp_dir);
    match args.first().map(|s| s.as_str()) {
        Some("list") => {
            println!("store index: {} ({} entries)", dir.join("index.json").display(), index.packages.len());
            for e in &index.packages {
                let state = store::state_for(e, &packages);
                println!(
                    "{} v{} — {} [{}] {}",
                    e.title(),
                    e.version,
                    e.description,
                    e.compat_badges(),
                    state.label()
                );
            }
            Ok(())
        }
        Some("install") => {
            let name = args.get(1).ok_or("usage: --store install <name>")?;
            let entry = index
                .packages
                .iter()
                .find(|e| e.name.eq_ignore_ascii_case(name))
                .ok_or_else(|| format!("no store entry named '{name}'"))?;
            let path = store::install(entry, &dir, &airp_dir)?;
            println!("installed {} -> {} (registered)", entry.title(), path.display());
            Ok(())
        }
        Some("uninstall") => {
            let name = args.get(1).ok_or("usage: --store uninstall <name>")?;
            let n = store::uninstall(name, &airp_dir)?;
            println!("uninstalled {name} ({n} file(s) removed)");
            Ok(())
        }
        _ => Err("usage: --store list | --store install <name> | --store uninstall <name>".to_string()),
    }
}

const USAGE: &str = "\
FlairCon shell v0.5 (Magic Console)
  (no args)                       run the shell window
  --screenshot out.png [--screen NAME] [--select N]
                                  headless screenshot (real accounts/packages)
                                  screens: home launch profiles signup setup
                                  keyboard cursor security games switcher dock pin store settings dev padtest
  --frames DIR                    animation frame sequence
  --acct list                     list acct.json accounts
  --acct add <username> [pin] [color]
  --acct whoami                   active account
  --acct signin <username> [pin]
  --airp list                     scan + metadata for *.airp
  --airp launch <name> [--headless-test] [-- args...]
  --store list | --store install <name> | --store uninstall <name>
  --acct theme <username> <#hex|name>
  --demo-register                 scripted proof-video flow (real callbacks)
  --self-test-ui                  drive signup/PIN/security/launch/close
                                  headless (use a temp FLAIRCON_ACCT!)
Env: FLAIRCON_ACCT, FLAIRCON_AIRP_DIR (default ./airp), FLAIRCON_STORE_DIR, FLAIRCON_SETTINGS,
     FLAIRCON_CACHE, FLAIRCON_LAUNCH_ARGS, FLAIRCON_TEST_WAIT_MS";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--acct") {
        if let Err(e) = cli_acct(&args[pos + 1..]) {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--store") {
        if let Err(e) = cli_store(&args[pos + 1..]) {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--airp") {
        if let Err(e) = cli_airp(&args[pos + 1..]) {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return;
    }

    let mut shot: Option<String> = None;
    let mut frames_dir: Option<String> = None;
    let mut demo_frames_dir: Option<String> = None;
    let mut selected: i32 = 0;
    let mut page: i32 = 0;
    let mut dock = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" => {
                i += 1;
                shot = args.get(i).cloned();
            }
            "--select" => {
                i += 1;
                selected = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(0);
            }
            "--launch" => page = 1,
            "--self-test-ui" => {} // handled below, after arg parsing
            "--demo-register" => {} // handled below, after load_shell
            "--demo-frames" => {
                i += 1;
                demo_frames_dir = args.get(i).cloned();
            }
            "--screen" => {
                i += 1;
                if let Some(name) = args.get(i) {
                    page = page_for_screen(name);
                    dock = name == "dock";
                }
            }
            "--frames" => {
                i += 1;
                frames_dir = args.get(i).cloned();
            }
            other => eprintln!("ignoring unknown argument: {other}"),
        }
        i += 1;
    }

    if args.iter().any(|a| a == "--self-test-ui") {
        let shell = match load_shell() {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        };
        if let Err(e) = self_test_ui(&shell) {
            eprintln!("SELF-TEST FAIL: {e}");
            std::process::exit(1);
        }
        return;
    }
    let shell = match load_shell() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };
    if args.iter().any(|a| a == "--demo-register") {
        shell.borrow_mut().demo_step = 0;
    }
    if args.iter().any(|a| a == "dev") && page == 12 {
        std::env::set_var("FLAIRCON_SCREEN_DEV", "1");
    }
    let result: Result<(), Box<dyn std::error::Error>> = (|| {
        if let Some(dir) = demo_frames_dir {
            return demo_frames(&dir, &shell);
        }
        if let Some(dir) = frames_dir {
            return frames(&dir, &shell);
        }
        if let Some(path) = shot {
            return screenshot(&path, selected, page, dock, &shell);
        }
        let app = AppWindow::new()?;
        let _timer = configure(&app, selected, page, dock, &shell);
        app.run()?;
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

// ---------- minimal PNG encoder (zlib + fixed-Huffman deflate, std only) ----------
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

struct BitWriter {
    out: Vec<u8>,
    acc: u32,
    nbits: u32,
}
impl BitWriter {
    fn bits(&mut self, val: u32, n: u32) {
        self.acc |= val << self.nbits;
        self.nbits += n;
        while self.nbits >= 8 {
            self.out.push((self.acc & 0xFF) as u8);
            self.acc >>= 8;
            self.nbits -= 8;
        }
    }
    fn huff(&mut self, code: u32, n: u32) {
        // Huffman codes are written most-significant-bit first.
        self.bits(code.reverse_bits() >> (32 - n), n);
    }
    fn finish(mut self) -> Vec<u8> {
        if self.nbits > 0 {
            self.out.push((self.acc & 0xFF) as u8);
        }
        self.out
    }
}

fn deflate_fixed(data: &[u8]) -> Vec<u8> {
    fn lit_code(sym: u16) -> (u32, u32) {
        match sym {
            0..=143 => (0x30 + sym as u32, 8),
            144..=255 => (0x190 + (sym as u32 - 144), 9),
            256..=279 => (sym as u32 - 256, 7),
            _ => (0xC0 + (sym as u32 - 280), 8),
        }
    }
    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99,
        115, 131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u32; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025,
        1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u32; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12,
        12, 13, 13,
    ];

    let mut bw = BitWriter {
        out: Vec::new(),
        acc: 0,
        nbits: 0,
    };
    bw.bits(1, 1); // BFINAL
    bw.bits(0b01, 2); // BTYPE = fixed Huffman

    const HASH_SIZE: usize = 1 << 15;
    let mut table: Vec<Vec<u32>> = vec![Vec::new(); HASH_SIZE];
    let hash = |d: &[u8], i: usize| -> usize {
        let v = (d[i] as usize) << 16 | (d[i + 1] as usize) << 8 | d[i + 2] as usize;
        (v.wrapping_mul(0x9E37_79B1) >> 17) & (HASH_SIZE - 1)
    };
    let mut insert = |table: &mut Vec<Vec<u32>>, data: &[u8], j: usize| {
        if j + 3 <= data.len() {
            let h = hash(data, j);
            table[h].push(j as u32);
            if table[h].len() > 64 {
                table[h].remove(0);
            }
        }
    };

    let mut i = 0usize;
    while i < data.len() {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        if i + 3 <= data.len() {
            let h = hash(data, i);
            for &pos in table[h].iter().rev().take(32) {
                let pos = pos as usize;
                if pos >= i || i - pos > 32768 {
                    continue;
                }
                let max = (data.len() - i).min(258);
                let mut len = 0;
                while len < max && data[pos + len] == data[i + len] {
                    len += 1;
                }
                if len > best_len {
                    best_len = len;
                    best_dist = i - pos;
                    if len >= 258 {
                        break;
                    }
                }
            }
        }
        if best_len >= 3 {
            let len = best_len;
            let mut sym = 28usize;
            while sym > 0 && (LEN_BASE[sym] as usize) > len {
                sym -= 1;
            }
            let (code, n) = lit_code(257 + sym as u16);
            bw.huff(code, n);
            if LEN_EXTRA[sym] > 0 {
                bw.bits((len - LEN_BASE[sym] as usize) as u32, LEN_EXTRA[sym]);
            }
            let mut dsym = 29usize;
            while dsym > 0 && (DIST_BASE[dsym] as usize) > best_dist {
                dsym -= 1;
            }
            bw.huff(dsym as u32, 5);
            if DIST_EXTRA[dsym] > 0 {
                bw.bits(
                    (best_dist - DIST_BASE[dsym] as usize) as u32,
                    DIST_EXTRA[dsym],
                );
            }
            for j in i..i + len {
                insert(&mut table, data, j);
            }
            i += len;
        } else {
            let (code, n) = lit_code(data[i] as u16);
            bw.huff(code, n);
            insert(&mut table, data, i);
            i += 1;
        }
    }
    let (code, n) = lit_code(256);
    bw.huff(code, n);
    bw.finish()
}

fn png_encode(rgb: &[u8], w: u32, h: u32) -> Vec<u8> {
    let stride = (w * 3) as usize;
    let mut raw = Vec::with_capacity((stride + 1) * h as usize);
    for y in 0..h as usize {
        raw.push(1u8); // Sub filter
        for x in 0..stride {
            let cur = rgb[y * stride + x];
            let left = if x >= 3 { rgb[y * stride + x - 3] } else { 0 };
            raw.push(cur.wrapping_sub(left));
        }
    }
    let mut idat = vec![0x78, 0x9C];
    idat.extend_from_slice(&deflate_fixed(&raw));
    idat.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
    let mut chunk = |png: &mut Vec<u8>, name: &[u8; 4], data: &[u8]| {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend_from_slice(name);
        png.extend_from_slice(data);
        let crc = crc32(&png[start..]);
        png.extend_from_slice(&crc.to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit RGB
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &idat);
    chunk(&mut png, b"IEND", &[]);
    png
}

