//! Magic Console shell v0.4 — OpenFiddles console UI.
//! Rust + Slint: real declarative UI elements (cards, pills, focus navigation),
//! software-rendered, no GPU needed.
//!
//! Real local accounts (`acct.json`, see accounts.rs) and real `.airp`
//! packages (see airp.rs): the profile picker, sign-up, PIN entry, Games
//! tiles, security prompt, dock and switcher all reflect actual files and
//! an actual child process. Big-game ports stay honest Porting/Planned.
//!
//! Run:        cargo run --release
//! Screenshot: cargo run --release -- --screenshot out.png [--screen NAME] [--select N]
//! Screens: home launch profiles signup setup keyboard cursor security games switcher dock pin
//! Accounts:   --acct list | --acct add <username> [pin] [color] |
//!             --acct whoami | --acct signin <username> [pin]
//! Packages:   --airp list | --airp launch <name> [--headless-test] [-- args...]
//! Env: FLAIRCON_ACCT, FLAIRCON_AIRP_DIR, FLAIRCON_CACHE, FLAIRCON_LAUNCH_ARGS

mod accounts;
mod airp;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
};
use slint::platform::{Platform, PlatformError, WindowAdapter};
use slint::{ComponentHandle, ModelRc, PhysicalSize, SharedString, VecModel};

slint::include_modules!();

// ---------- shell state (real files + real child process) ----------

struct Shell {
    acct_path: PathBuf,
    accounts: accounts::AcctFile,
    airp_dir: PathBuf,
    packages: Vec<airp::Package>,
    /// Games-tile index -> packages index (None = mock port card).
    game_map: Vec<Option<usize>>,
    running: Option<airp::Running>,
    pending_pkg: Option<usize>,
    sec_return: i32,
    pin_account: Option<usize>,
    pin_buffer: String,
}
type Shared = Rc<RefCell<Shell>>;

fn load_shell() -> Result<Shared, String> {
    let acct_path = accounts::acct_path();
    let accounts = accounts::load_or_seed(&acct_path)?;
    let airp_dir = airp::airp_dir();
    let packages = airp::scan(&airp_dir);
    Ok(Rc::new(RefCell::new(Shell {
        acct_path,
        accounts,
        airp_dir,
        packages,
        game_map: Vec::new(),
        running: None,
        pending_pkg: None,
        sec_return: 0,
        pin_account: None,
        pin_buffer: String::new(),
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

const MOCK_GAMES: &[(&str, &str, &str, &str, &str)] = &[
    ("SuperTuxKart", "Kart racing", "▶", "#2e7fc2", "Porting"),
    ("0 A.D.", "Strategy", "◆", "#b8860b", "Planned"),
    // Luanti is a real .airp package now (airp/luanti-*.airp) — Ready tile comes from the scan.
    ("OpenArena", "Arena shooter", "◎", "#c24f7e", "Planned"),
    ("Xonotic", "Fast FPS", "✦", "#6d4fc2", "Planned"),
    ("RetroArch", "Retro library", "⬢", "#e86a2a", "Porting"),
];

const HOME_TILES: &[(&str, &str, &str, &str)] = &[
    ("FlairiumOS", "Desktop · Plasma", "✦", "#2e7fc2"),
    ("Ember Racer", "Racing · New", "▶", "#e86a2a"),
    ("Games", "Real open games", "◆", "#6d4fc2"),
    ("Qumi", "Your AI friend", "●", "#1f9d8f"),
    ("FruitVM", "Android, virtualized", "▣", "#c24f7e"),
    ("AirP Store", "One big .airp", "⬢", "#2a9dc2"),
    ("Magic WiFi", "Network", "≋", "#3f6fd8"),
    ("Settings", "System", "⚙", "#54677f"),
];

/// Push real state (accounts, packages, running process) into the UI.
fn refresh(app: &AppWindow, shell: &Shared) {
    let mut sh = shell.borrow_mut();

    // Profiles: every acct.json account + Add player card.
    let active_id = sh
        .accounts
        .active()
        .map(|a| a.id.clone())
        .unwrap_or_default();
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
    }

    // Games: real launchable .airp packages first (Ready), mocks after.
    let real: Vec<usize> = sh
        .packages
        .iter()
        .enumerate()
        .filter(|(_, p)| p.is_launchable())
        .map(|(i, _)| i)
        .collect();
    app.set_real_count(real.len() as i32);
    app.set_games_sub(
        format!(
            "{} real .airp package(s) in {} · big ports keep honest chips.",
            real.len(),
            sh.airp_dir.display()
        )
        .into(),
    );
    let mut games: Vec<GameTile> = Vec::new();
    sh.game_map.clear();
    for (n, &idx) in real.iter().take(6).enumerate() {
        let p = &sh.packages[idx];
        let hex = accounts::PALETTE[n % accounts::PALETTE.len()].1;
        let desc = if p.manifest.description.is_empty() {
            format!("v{} · {}", p.manifest.version, p.filename)
        } else {
            format!("v{} · {}", p.manifest.version, p.manifest.description)
        };
        games.push(GameTile {
            name: p.display_name().into(),
            sub: desc.into(),
            glyph: p
                .display_name()
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "▶".to_string())
                .into(),
            c1: color(hex),
            c2: color_light(hex),
            status: "Ready".into(),
            is_real: true,
        });
        sh.game_map.push(Some(idx));
    }
    for (name, sub, glyph, hex, status) in MOCK_GAMES {
        games.push(GameTile {
            name: (*name).into(),
            sub: (*sub).into(),
            glyph: (*glyph).into(),
            c1: color(hex),
            c2: color_light(hex),
            status: (*status).into(),
            is_real: false,
        });
        sh.game_map.push(None);
    }
    let game_count = games.len() as i32;
    app.set_games(ModelRc::new(VecModel::from(games)));
    if app.get_game_focus() >= game_count {
        app.set_game_focus(game_count - 1);
    }

    // Home: tile 1 becomes the first real package when one exists.
    let mut tiles: Vec<Tile> = HOME_TILES
        .iter()
        .map(|(name, sub, glyph, hex)| Tile {
            name: (*name).into(),
            sub: (*sub).into(),
            glyph: (*glyph).into(),
            c1: color(hex),
            c2: color_light(hex),
        })
        .collect();
    if let Some(&idx) = real.first() {
        let p = &sh.packages[idx];
        tiles[1] = Tile {
            name: p.display_name().into(),
            sub: format!("Real .airp · v{} · Ready", p.manifest.version).into(),
            glyph: p
                .display_name()
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "▶".to_string())
                .into(),
            c1: color(accounts::PALETTE[0].1),
            c2: color_light(accounts::PALETTE[0].1),
        };
    }
    app.set_tiles(ModelRc::new(VecModel::from(tiles)));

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
    let mut sh = shell.borrow_mut();
    let p = sh.packages[idx].clone();
    sh.pending_pkg = Some(idx);
    sh.sec_return = return_page;
    drop(sh);
    let m = &p.manifest;
    let mut detail = format!(
        "File: {} ({} · {} bytes)\nSHA-256 (computed by the shell):\n{}\nVersion: {} · Arch: {} · License: {}\nMaintainer: {}\nEntrypoint: {}",
        p.filename,
        airp::human_size(p.size),
        p.size,
        p.file_sha256,
        if m.version.is_empty() { "?" } else { &m.version },
        if m.arch.is_empty() { "any" } else { &m.arch },
        if m.license.is_empty() { "unspecified" } else { &m.license },
        if m.maintainer.is_empty() { "unspecified" } else { &m.maintainer },
        p.entrypoint,
    );
    if !m.description.is_empty() {
        detail.push_str(&format!("\n{}", m.description));
    }
    if let Some(declared) = &m.sha256 {
        detail.push_str(&format!("\nManifest sha256 field: {declared}"));
    }
    detail.push_str(
        "\nAllow extracts it to the cache and runs it with a scrubbed environment (PATH, DISPLAY, HOME, FLAIRCON_*).",
    );
    app.set_sec_real(true);
    app.set_sec_title(p.filename.clone().into());
    app.set_sec_sub("Real .airp package · hash computed locally just now".into());
    app.set_sec_detail(detail.into());
    app.set_sec_error(SharedString::default());
    app.set_page(7);
}

fn show_security_mock(app: &AppWindow, shell: &Shared, name: &str, return_page: i32) {
    {
        let mut sh = shell.borrow_mut();
        sh.pending_pkg = None;
        sh.sec_return = return_page;
    }
    app.set_sec_real(false);
    app.set_sec_title(format!("{name}").into());
    app.set_sec_sub("Mock tile — no real .airp package for this yet".into());
    app.set_sec_detail(
        "This is a designed preview, not a real package: there is no file to hash, \
         extract or run. Drop a real .airp into the airp folder and it appears in \
         Games with a Ready chip and its real SHA-256 here."
            .into(),
    );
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
        "dock" => 0,
        _ => 0,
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
    app.set_selected(selected.clamp(0, 7));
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
    refresh(app, shell);
    app.set_page(page);
    if page == 7 {
        // Screenshot/direct entry: first real package, else mock preview.
        let first_real = shell
            .borrow()
            .packages
            .iter()
            .position(|p| p.is_launchable());
        match first_real {
            Some(idx) => show_security_pkg(app, shell, idx, 0),
            None => show_security_mock(app, shell, "Ember Racer", 0),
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

    // Home / games / security --------------------------------------
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_home_selected(move |i| {
            let Some(app) = weak.upgrade() else { return };
            match i {
                2 => app.set_page(8),
                1 => {
                    let first_real = shell
                        .borrow()
                        .packages
                        .iter()
                        .position(|p| p.is_launchable());
                    match first_real {
                        Some(idx) => show_security_pkg(&app, &shell, idx, 0),
                        None => show_security_mock(&app, &shell, "Ember Racer", 0),
                    }
                }
                _ => {
                    let name = HOME_TILES
                        .get(i.max(0) as usize)
                        .map(|t| t.0)
                        .unwrap_or("App");
                    show_security_mock(&app, &shell, name, 0);
                }
            }
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_game_selected(move |i| {
            let Some(app) = weak.upgrade() else { return };
            let mapped = shell
                .borrow()
                .game_map
                .get(i.max(0) as usize)
                .copied()
                .flatten();
            match mapped {
                Some(idx) => show_security_pkg(&app, &shell, idx, 8),
                None => {
                    let real_shown = shell
                        .borrow()
                        .game_map
                        .iter()
                        .filter(|m| m.is_some())
                        .count();
                    let mock_idx = (i.max(0) as usize).saturating_sub(real_shown);
                    let name = MOCK_GAMES
                        .get(mock_idx)
                        .map(|g| g.0)
                        .unwrap_or("Game");
                    show_security_mock(&app, &shell, name, 8);
                }
            }
        });
    }
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        app.on_security_allow(move || {
            let Some(app) = weak.upgrade() else { return };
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
                None => {
                    // Mock preview launch (no real package behind the tile).
                    let title = app.get_sec_title().to_string();
                    app.set_launch_name(title.clone().into());
                    app.set_launch_sub(
                        format!("Preview only — {title} has no real .airp yet").into(),
                    );
                    app.set_launch_progress(0.0);
                    app.set_page(1);
                }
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

    // Poll the child so dock/switcher show real exit state.
    let timer = slint::Timer::default();
    {
        let (weak, shell) = (weak.clone(), shell.clone());
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(500),
            move || {
                let Some(app) = weak.upgrade() else { return };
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
        _ => Err(
            "usage: --acct list | --acct add <username> [pin] [color] | \
             --acct whoami | --acct signin <username> [pin]"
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
                        "{} v{} — {} [{} · {} · {} · entry {}]\n  file: {} ({} bytes) sha256={}",
                        p.display_name(),
                        p.manifest.version,
                        p.manifest.description,
                        p.manifest.arch,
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

const USAGE: &str = "\
Magic Console shell v0.4
  (no args)                       run the shell window
  --screenshot out.png [--screen NAME] [--select N]
                                  headless screenshot (real accounts/packages)
                                  screens: home launch profiles signup setup
                                  keyboard cursor security games switcher dock pin
  --frames DIR                    animation frame sequence
  --acct list                     list acct.json accounts
  --acct add <username> [pin] [color]
  --acct whoami                   active account
  --acct signin <username> [pin]
  --airp list                     scan + metadata for *.airp
  --airp launch <name> [--headless-test] [-- args...]
  --self-test-ui                  drive signup/PIN/security/launch/close
                                  headless (use a temp FLAIRCON_ACCT!)
Env: FLAIRCON_ACCT, FLAIRCON_AIRP_DIR (default ./airp),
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
    if let Some(pos) = args.iter().position(|a| a == "--airp") {
        if let Err(e) = cli_airp(&args[pos + 1..]) {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return;
    }

    let mut shot: Option<String> = None;
    let mut frames_dir: Option<String> = None;
    let mut selected: i32 = 1;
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
                selected = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(1);
            }
            "--launch" => page = 1,
            "--self-test-ui" => {} // handled below, after arg parsing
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
    let result: Result<(), Box<dyn std::error::Error>> = (|| {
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

