//! FlairCon game-controller input: ANY standard pad, no new crates.
//!
//! Reads Linux evdev (`/dev/input/event*`) directly with `std` + `libc`
//! (already a shell dependency, `cfg(unix)`). No gilrs/SDL/udev.
//!
//! # Why one mapping fits every pad
//!
//! The kernel's gamepad drivers (`xpad`, `hid-playstation`, `hid-nintendo`,
//! `hid-generic`, Bluetooth HID, ...) all report the same positional
//! `BTN_*` / `ABS_*` codes, so Xbox One/Series, DualShock 4, DualSense,
//! Switch Pro, 8BitDo (XInput/DInput/Switch modes) and generic USB/Bluetooth
//! HID pads all land on the table below. Mapping is **positional**, not by
//! printed label: the south button always selects, even on a Switch Pro
//! where that button is printed "B".
//!
//! | Physical control              | evdev code        | [`PadAction`] |
//! |-------------------------------|-------------------|---------------|
//! | D-pad / left stick / right stick | `ABS_HAT0X/Y`, `ABS_X/Y`, `ABS_RX/RY` | Up/Down/Left/Right |
//! | South (A / Cross / B)         | `BTN_SOUTH` 0x130 | `Select`      |
//! | East (B / Circle / A)         | `BTN_EAST` 0x131  | `Back`        |
//! | West (X / Square / Y)         | `BTN_WEST` 0x134  | `Dock`        |
//! | North (Y / Triangle / X)      | `BTN_NORTH` 0x133 | `Store`       |
//! | LB/L1/L, LT/L2/ZL (digital)   | `BTN_TL`/`BTN_TL2`| `PrevSection` |
//! | RB/R1/R, RT/R2/ZR (digital)   | `BTN_TR`/`BTN_TR2`| `NextSection` |
//! | Start/Options/Menu/+          | `BTN_START` 0x13b | `Dock`        |
//! | Guide/PS/Home                 | `BTN_MODE` 0x13c  | `Dock`        |
//! | Select/Share/View/−           | `BTN_SELECT` 0x13a| `Profiles`    |
//!
//! Rationale: X(west)=Dock and Start=Dock because both read as "open the
//! launcher/dock"; Y(north)=Store is the "go get stuff" face button;
//! Select/Share=Profiles because it is the least-used system button and
//! profile switching is rare. Stick clicks (`BTN_THUMBL/R`) and analog
//! trigger axes (`ABS_Z/RZ`) are deliberately unmapped: too easy to hit by
//! accident while navigating.
//!
//! Held directions repeat: first repeat after ~400 ms, then every ~150 ms.
//! Buttons never repeat. A quick tap always registers exactly once, even if
//! press+release both land between two [`Controller::poll`] calls.
//!
//! # Wiring (parent shell)
//!
//! ```ignore
//! mod controller;
//! use controller::{Controller, PadAction};
//!
//! let mut pad = Controller::start(); // once, at startup; spawns threads
//! // in the existing UI timer tick:
//! for action in pad.poll() {
//!     match action { PadAction::Select => { /* ... */ } _ => {} }
//! }
//! status_label.set_text(pad.status().into()); // e.g. "Xbox Wireless Controller"
//! ```
//!
//! # Behaviour / honesty
//!
//! - Hotplug: `/dev/input` is rescanned every ~2 s; pads can be plugged in
//!   or paired after launch, and unplugging just drops them from `status()`.
//! - Only gamepad-looking devices are opened for reading: the device must
//!   report `BTN_SOUTH` (or legacy `BTN_TRIGGER`) capability via
//!   `EVIOCGBIT`; if that ioctl fails, a name heuristic is the fallback.
//!   Keyboards/mice/touchpads are therefore ignored. Devices are never
//!   grabbed (`EVIOCGRAB`), so games still see the pad too.
//! - Permission errors are silent, never a panic: if `/dev/input` is missing
//!   (sandbox) or unreadable (user not in the `input` group / no udev rule),
//!   `status()` is `"No controller"` and `poll()` returns nothing. On a real
//!   FlairiumOS install the shell user needs read access to
//!   `/dev/input/event*` for pads to appear.
//! - Multiple pads work at once; directions are reference-counted across
//!   pads and across D-pad+sticks, so releasing one source does not cancel
//!   another still-held source.
//! - Non-Unix builds get a stub that always reports no controller, so the
//!   shell still compiles off Linux.
//! - Mapping/repeat logic is pure and unit-tested below with synthetic
//!   evdev events; physical pads are NOT yet tested on hardware.

use std::time::Instant;

#[cfg(unix)]
use std::collections::HashMap;
#[cfg(unix)]
use std::path::PathBuf;
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(unix)]
use std::sync::{mpsc, Arc, Mutex};
#[cfg(unix)]
use std::time::Duration;

/// Delay before a held direction starts repeating.
pub const REPEAT_DELAY_MS: u64 = 400;
/// Interval between repeats once repeating.
pub const REPEAT_INTERVAL_MS: u64 = 150;
/// Normalized stick deflection needed to enter a direction.
pub const STICK_ENTER: f32 = 0.55;
/// Normalized stick deflection below which a held direction releases
/// (hysteresis, so a stick resting near the threshold does not flicker).
pub const STICK_EXIT: f32 = 0.35;

// ---- evdev constants (linux/input-event-codes.h) ----
const EV_KEY: u16 = 0x01;
const EV_ABS: u16 = 0x03;

const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_RX: u16 = 0x03;
const ABS_RY: u16 = 0x04;
const ABS_HAT0X: u16 = 0x10;
const ABS_HAT0Y: u16 = 0x11;

const BTN_TRIGGER: u16 = 0x120; // legacy generic joystick
const BTN_THUMB: u16 = 0x121;
const BTN_TOP: u16 = 0x123;
const BTN_TOP2: u16 = 0x124;
const BTN_SOUTH: u16 = 0x130;
const BTN_EAST: u16 = 0x131;
const BTN_NORTH: u16 = 0x133;
const BTN_WEST: u16 = 0x134;
const BTN_TL: u16 = 0x136;
const BTN_TR: u16 = 0x137;
const BTN_TL2: u16 = 0x138;
const BTN_TR2: u16 = 0x139;
const BTN_SELECT: u16 = 0x13a;
const BTN_START: u16 = 0x13b;
const BTN_MODE: u16 = 0x13c;
const BTN_DPAD_UP: u16 = 0x220; // some pads report the D-pad as buttons
const BTN_DPAD_DOWN: u16 = 0x221;
const BTN_DPAD_LEFT: u16 = 0x222;
const BTN_DPAD_RIGHT: u16 = 0x223;

/// One shell-navigation action from any pad. See the module table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PadAction {
    Up,
    Down,
    Left,
    Right,
    /// South face button (A / Cross).
    Select,
    /// East face button (B / Circle).
    Back,
    /// West face button (X / Square), Start, or Guide/Home.
    Dock,
    /// North face button (Y / Triangle).
    Store,
    /// Left bumper/trigger.
    PrevSection,
    /// Right bumper/trigger.
    NextSection,
    /// Select/Share/View button.
    Profiles,
}

impl PadAction {
    pub fn is_direction(self) -> bool {
        matches!(
            self,
            PadAction::Up | PadAction::Down | PadAction::Left | PadAction::Right
        )
    }

    fn direction_index(self) -> Option<usize> {
        match self {
            PadAction::Up => Some(0),
            PadAction::Down => Some(1),
            PadAction::Left => Some(2),
            PadAction::Right => Some(3),
            _ => None,
        }
    }
}

/// Pure button-code -> action mapping (position-based; see module table).
/// `None` for unmapped buttons (stick clicks, paddles, touchpad click...).
pub fn button_action(code: u16) -> Option<PadAction> {
    Some(match code {
        BTN_SOUTH | BTN_TRIGGER => PadAction::Select,
        BTN_EAST | BTN_THUMB => PadAction::Back,
        BTN_WEST | BTN_TOP | BTN_START | BTN_MODE => PadAction::Dock,
        BTN_NORTH | BTN_TOP2 => PadAction::Store,
        BTN_TL | BTN_TL2 => PadAction::PrevSection,
        BTN_TR | BTN_TR2 => PadAction::NextSection,
        BTN_SELECT => PadAction::Profiles,
        BTN_DPAD_UP => PadAction::Up,
        BTN_DPAD_DOWN => PadAction::Down,
        BTN_DPAD_LEFT => PadAction::Left,
        BTN_DPAD_RIGHT => PadAction::Right,
        _ => return None,
    })
}

/// Pure mapping for one `EV_KEY` event. Only a real press (`value == 1`)
/// maps; releases (`0`) and kernel autorepeat (`2`) return `None` — repeat
/// for held directions is generated by [`Controller::poll`], not the kernel.
pub fn map_button(code: u16, value: i32) -> Option<PadAction> {
    if value != 1 {
        return None;
    }
    button_action(code)
}

/// Pure mapping for one D-pad hat event (`ABS_HAT0X`/`ABS_HAT0Y`).
/// `value` is -1, 0 or 1; 0 (centred) returns `None`. The IO layer uses
/// [`AxisTracker`] instead, which also emits the matching releases.
pub fn map_hat(code: u16, value: i32) -> Option<PadAction> {
    match (code, value.signum()) {
        (ABS_HAT0X, -1) => Some(PadAction::Left),
        (ABS_HAT0X, 1) => Some(PadAction::Right),
        (ABS_HAT0Y, -1) => Some(PadAction::Up),
        (ABS_HAT0Y, 1) => Some(PadAction::Down),
        _ => None,
    }
}

/// Normalize a raw axis value to roughly -1.0..=1.0 given the range the
/// device reported via `EVIOCGABS` (e.g. -32768..32767 Xbox/Switch,
/// 0..255 DualShock/DualSense). Degenerate ranges yield 0.0.
pub fn normalize_axis(value: i32, min: i32, max: i32) -> f32 {
    if max <= min {
        return 0.0;
    }
    let center = (min as f32 + max as f32) / 2.0;
    let half = (max as f32 - min as f32) / 2.0;
    ((value as f32 - center) / half).clamp(-1.0, 1.0)
}

/// One stick axis with deadzone + hysteresis: `current` is -1, 0 or 1.
/// Enter a direction at [`STICK_ENTER`], leave it below [`STICK_EXIT`],
/// flip directly when pushed hard the other way.
pub fn stick_axis_direction(normalized: f32, current: i8) -> i8 {
    if normalized >= STICK_ENTER {
        1
    } else if normalized <= -STICK_ENTER {
        -1
    } else if normalized.abs() < STICK_EXIT {
        0
    } else {
        current
    }
}

/// Per-device axis state: turns raw `EV_ABS` events into direction
/// press/release transitions. Pure (no IO) so it is unit-testable; the
/// reader thread feeds it real events and forwards the transitions.
#[derive(Debug, Clone)]
pub struct AxisTracker {
    hat_x: i8,
    hat_y: i8,
    left_x: i8,
    left_y: i8,
    right_x: i8,
    right_y: i8,
    /// (min, max) for ABS_X, ABS_Y, ABS_RX, ABS_RY; Xbox-style by default,
    /// replaced from `EVIOCGABS` when a device is opened.
    ranges: [(i32, i32); 4],
}

impl Default for AxisTracker {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(dead_code)] // set_range is only called from the unix IO layer
impl AxisTracker {
    pub fn new() -> Self {
        AxisTracker {
            hat_x: 0,
            hat_y: 0,
            left_x: 0,
            left_y: 0,
            right_x: 0,
            right_y: 0,
            ranges: [(-32768, 32767); 4],
        }
    }

    /// Record a device-reported axis range (from `EVIOCGABS`).
    pub fn set_range(&mut self, code: u16, min: i32, max: i32) {
        let idx = match code {
            ABS_X => 0,
            ABS_Y => 1,
            ABS_RX => 2,
            ABS_RY => 3,
            _ => return,
        };
        if max > min {
            self.ranges[idx] = (min, max);
        }
    }

    /// Feed one `EV_ABS` event; returns `(action, pressed)` transitions
    /// (usually empty). Releasing the old direction is emitted before
    /// pressing the new one when an axis flips.
    pub fn handle(&mut self, code: u16, value: i32) -> Vec<(PadAction, bool)> {
        let mut out = Vec::new();
        match code {
            ABS_HAT0X => transition(&mut self.hat_x, value.signum() as i8,
                                     PadAction::Left, PadAction::Right, &mut out),
            ABS_HAT0Y => transition(&mut self.hat_y, value.signum() as i8,
                                     PadAction::Up, PadAction::Down, &mut out),
            ABS_X => self.stick(0, value, true, &mut out),
            ABS_Y => self.stick(1, value, false, &mut out),
            ABS_RX => self.stick(2, value, true, &mut out),
            ABS_RY => self.stick(3, value, false, &mut out),
            _ => {}
        }
        out
    }

    fn stick(&mut self, idx: usize, value: i32, horizontal: bool,
             out: &mut Vec<(PadAction, bool)>) {
        let (min, max) = self.ranges[idx];
        let state = match idx {
            0 => &mut self.left_x,
            1 => &mut self.left_y,
            2 => &mut self.right_x,
            _ => &mut self.right_y,
        };
        let next = stick_axis_direction(normalize_axis(value, min, max), *state);
        let (neg, pos) = if horizontal {
            (PadAction::Left, PadAction::Right)
        } else {
            (PadAction::Up, PadAction::Down) // stick up reports negative Y
        };
        transition(state, next, neg, pos, out);
    }
}

fn transition(state: &mut i8, next: i8, neg: PadAction, pos: PadAction,
              out: &mut Vec<(PadAction, bool)>) {
    if *state == next {
        return;
    }
    match *state {
        -1 => out.push((neg, false)),
        1 => out.push((pos, false)),
        _ => {}
    }
    match next {
        -1 => out.push((neg, true)),
        1 => out.push((pos, true)),
        _ => {}
    }
    *state = next;
}

/// Held-direction state + key repeat, with time injected as milliseconds
/// so the timing is unit-testable without sleeping. Directions are
/// reference-counted: D-pad, both sticks and multiple pads can hold the
/// same direction, and it repeats until the last source releases.
#[derive(Debug, Default)]
pub struct HeldState {
    counts: [usize; 4],
    next_repeat_ms: [Option<u64>; 4],
    pending: Vec<PadAction>,
}

impl HeldState {
    pub fn new() -> Self {
        HeldState::default()
    }

    /// A press. Directions queue one immediate action and arm repeat;
    /// other actions queue once and never repeat.
    pub fn press(&mut self, action: PadAction, now_ms: u64) {
        match action.direction_index() {
            Some(i) => {
                self.counts[i] += 1;
                if self.counts[i] == 1 {
                    self.pending.push(action);
                    self.next_repeat_ms[i] = Some(now_ms + REPEAT_DELAY_MS);
                }
            }
            None => self.pending.push(action),
        }
    }

    /// A release. Only the last holder releasing stops the repeat.
    pub fn release(&mut self, action: PadAction) {
        if let Some(i) = action.direction_index() {
            self.counts[i] = self.counts[i].saturating_sub(1);
            if self.counts[i] == 0 {
                self.next_repeat_ms[i] = None;
            }
        }
    }

    /// Drain queued presses plus any repeats due at `now_ms`.
    /// At most one repeat per direction per call, however long the gap,
    /// so a stalled UI tick cannot burst-fire navigation.
    pub fn drain(&mut self, now_ms: u64) -> Vec<PadAction> {
        let mut out = std::mem::take(&mut self.pending);
        const DIRS: [PadAction; 4] =
            [PadAction::Up, PadAction::Down, PadAction::Left, PadAction::Right];
        for (i, dir) in DIRS.iter().enumerate() {
            if let Some(due) = self.next_repeat_ms[i] {
                if self.counts[i] > 0 && now_ms >= due {
                    out.push(*dir);
                    self.next_repeat_ms[i] = Some(now_ms + REPEAT_INTERVAL_MS);
                }
            }
        }
        out
    }
}

/// Size of `struct input_event`: 24 bytes on 64-bit (timeval 16 + type u16
/// + code u16 + value i32), 16 bytes on 32-bit.
#[allow(dead_code)] // used by the unix reader and the tests
pub const EVENT_SIZE: usize = if cfg!(target_pointer_width = "64") { 24 } else { 16 };

/// Parse one raw `input_event` into `(type, code, value)`. Pure; the
/// timestamp is ignored. `None` if the buffer is too short.
#[allow(dead_code)] // used by the unix reader and the tests
pub fn parse_input_event(buf: &[u8]) -> Option<(u16, u16, i32)> {
    if buf.len() < EVENT_SIZE {
        return None;
    }
    let off = EVENT_SIZE - 8; // type/code/value are the last 8 bytes
    let ty = u16::from_ne_bytes([buf[off], buf[off + 1]]);
    let code = u16::from_ne_bytes([buf[off + 2], buf[off + 3]]);
    let value = i32::from_ne_bytes([buf[off + 4], buf[off + 5], buf[off + 6], buf[off + 7]]);
    Some((ty, code, value))
}

/// Does an `EVIOCGBIT(EV_KEY, ..)` capability bitmap look like a gamepad?
/// Requires `BTN_SOUTH`, or legacy `BTN_TRIGGER` for old generic joysticks.
/// Keyboards, mice (`BTN_LEFT`) and touchpads fail this check.
pub fn has_gamepad_buttons(bits: &[u8]) -> bool {
    let has = |code: u16| {
        let byte = (code / 8) as usize;
        byte < bits.len() && bits[byte] & (1u8 << (code % 8)) != 0
    };
    has(BTN_SOUTH) || has(BTN_TRIGGER)
}

/// Fallback gamepad detection by device name, used only when the
/// capability ioctl fails. Lowercase substring hints.
pub fn is_gamepad_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    const HINTS: &[&str] = &[
        "xbox", "microsoft", "dualshock", "dualsense", "playstation", "sony",
        "nintendo", "switch", "pro controller", "8bitdo", "gamepad",
        "controller", "joystick", "stadia", "steam", "logitech f",
        "wireless controller",
    ];
    HINTS.iter().any(|h| n.contains(h))
}

// ---------------------------------------------------------------------------
// Controller: reader threads (unix) / stub (elsewhere)
// ---------------------------------------------------------------------------

#[cfg(unix)]
enum Msg {
    Press(PadAction),
    Release(PadAction),
}

/// Live controller input. Create once with [`Controller::start`], then call
/// [`Controller::poll`] from the UI tick. Dropping it stops the rescan
/// thread; per-device reader threads exit on their next event/error.
pub struct Controller {
    held: HeldState,
    epoch: Instant,
    #[cfg(unix)]
    rx: mpsc::Receiver<Msg>,
    #[cfg(unix)]
    names: Arc<Mutex<HashMap<PathBuf, String>>>,
    #[cfg(unix)]
    shutdown: Arc<AtomicBool>,
}

impl Controller {
    /// Start watching for controllers (hotplug rescan every ~2 s).
    /// Never panics and never blocks, even with no `/dev/input` at all.
    pub fn start() -> Controller {
        #[cfg(unix)]
        {
            let (tx, rx) = mpsc::channel::<Msg>();
            let names: Arc<Mutex<HashMap<PathBuf, String>>> =
                Arc::new(Mutex::new(HashMap::new()));
            let shutdown = Arc::new(AtomicBool::new(false));
            let manager_names = Arc::clone(&names);
            let manager_shutdown = Arc::clone(&shutdown);
            std::thread::Builder::new()
                .name("flaircon-pad-scan".into())
                .spawn(move || scan_loop(tx, manager_names, manager_shutdown))
                .ok(); // spawn failure = no pads, not a crash
            Controller {
                held: HeldState::new(),
                epoch: Instant::now(),
                rx,
                names,
                shutdown,
            }
        }
        #[cfg(not(unix))]
        {
            Controller { held: HeldState::new(), epoch: Instant::now() }
        }
    }

    /// Non-blocking: actions since the last poll, including repeats for
    /// directions still held (~400 ms initial delay, then ~150 ms).
    pub fn poll(&mut self) -> Vec<PadAction> {
        let now_ms = self.epoch.elapsed().as_millis() as u64;
        #[cfg(unix)]
        {
            while let Ok(msg) = self.rx.try_recv() {
                match msg {
                    Msg::Press(a) => self.held.press(a, now_ms),
                    Msg::Release(a) => self.held.release(a),
                }
            }
        }
        self.held.drain(now_ms)
    }

    /// Connected pad name(s), comma-joined, or `"No controller"`.
    pub fn status(&self) -> String {
        #[cfg(unix)]
        {
            let names = lock(&self.names);
            if names.is_empty() {
                return "No controller".to_string();
            }
            let mut list: Vec<&String> = names.values().collect();
            list.sort();
            list.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
        }
        #[cfg(not(unix))]
        {
            "No controller".to_string()
        }
    }

    pub fn connected(&self) -> bool {
        #[cfg(unix)]
        {
            !lock(&self.names).is_empty()
        }
        #[cfg(not(unix))]
        {
            false
        }
    }
}

#[cfg(unix)]
impl Drop for Controller {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
    }
}

#[cfg(unix)]
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

// ---- unix evdev IO ----

#[cfg(unix)]
const RESCAN: Duration = Duration::from_millis(2000);

/// Manager thread: rescan `/dev/input` for hotplug, spawn a reader thread
/// per newly-seen gamepad, forget devices whose reader exited (unplugged)
/// so the same path can be reopened on replug.
#[cfg(unix)]
fn scan_loop(
    tx: mpsc::Sender<Msg>,
    names: Arc<Mutex<HashMap<PathBuf, String>>>,
    shutdown: Arc<AtomicBool>,
) {
    let (done_tx, done_rx) = mpsc::channel::<PathBuf>();
    let mut known: std::collections::HashSet<PathBuf> = Default::default();
    while !shutdown.load(Ordering::Relaxed) {
        while let Ok(path) = done_rx.try_recv() {
            known.remove(&path);
        }
        for path in event_devices() {
            if known.contains(&path) || shutdown.load(Ordering::Relaxed) {
                continue;
            }
            // Non-gamepads and unreadable devices are retried next scan
            // (cheap: open + 2 ioctls + close, never grabbed), so fixing
            // permissions or pairing late still picks the pad up.
            if let Some((file, name, tracker)) = open_gamepad(&path) {
                known.insert(path.clone());
                lock(&names).insert(path.clone(), name);
                let tx = tx.clone();
                let reader_names = Arc::clone(&names);
                let done_tx = done_tx.clone();
                let shutdown = Arc::clone(&shutdown);
                let reader_path = path.clone();
                let spawned = std::thread::Builder::new()
                    .name("flaircon-pad-read".into())
                    .spawn(move || {
                        read_device(file, tracker, &tx, &shutdown);
                        lock(&reader_names).remove(&reader_path);
                        let _ = done_tx.send(reader_path);
                    });
                if spawned.is_err() {
                    known.remove(&path);
                    lock(&names).remove(&path);
                }
            }
        }
        // Wait for the next rescan, waking early on a disconnect so a
        // replugged pad (same event path) is reopened promptly.
        if let Ok(path) = done_rx.recv_timeout(RESCAN) {
            known.remove(&path);
        }
    }
}

#[cfg(unix)]
fn event_devices() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/dev/input") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if let Some(rest) = name.strip_prefix("event") {
                if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) {
                    out.push(entry.path());
                }
            }
        }
    }
    out.sort();
    out
}

/// Open a device iff it looks like a gamepad. Returns the file, its
/// `EVIOCGNAME` name, and an [`AxisTracker`] primed with its axis ranges.
#[cfg(unix)]
fn open_gamepad(path: &PathBuf) -> Option<(std::fs::File, String, AxisTracker)> {
    use std::os::unix::io::AsRawFd;
    let file = std::fs::File::open(path).ok()?; // permission errors: skip
    let fd = file.as_raw_fd();
    let name = device_name(fd).unwrap_or_else(|| "Game controller".to_string());
    match key_capabilities(fd) {
        Some(bits) if !has_gamepad_buttons(&bits) => return None, // keyboard/mouse/...
        None if !is_gamepad_name(&name) => return None,           // ioctl failed: name fallback
        _ => {}
    }
    let mut tracker = AxisTracker::new();
    for code in [ABS_X, ABS_Y, ABS_RX, ABS_RY] {
        if let Some((min, max)) = abs_range(fd, code) {
            tracker.set_range(code, min, max);
        }
    }
    Some((file, name, tracker))
}

/// Blocking reader for one pad: parse events, forward press/release.
/// Exits on read error/EOF (unplug), send failure, or shutdown.
#[cfg(unix)]
fn read_device(
    mut file: std::fs::File,
    mut tracker: AxisTracker,
    tx: &mpsc::Sender<Msg>,
    shutdown: &AtomicBool,
) {
    use std::io::Read;
    let mut buf = [0u8; EVENT_SIZE];
    loop {
        if shutdown.load(Ordering::Relaxed) || file.read_exact(&mut buf).is_err() {
            return;
        }
        let Some((ty, code, value)) = parse_input_event(&buf) else { continue };
        let send = |msg: Msg| tx.send(msg).is_ok();
        match ty {
            EV_KEY => {
                if let Some(action) = button_action(code) {
                    let ok = if action.is_direction() {
                        // D-pad-as-buttons: real press/release, no autorepeat.
                        match value {
                            1 => send(Msg::Press(action)),
                            0 => send(Msg::Release(action)),
                            _ => true,
                        }
                    } else if map_button(code, value).is_some() {
                        send(Msg::Press(action))
                    } else {
                        true
                    };
                    if !ok {
                        return;
                    }
                }
            }
            EV_ABS => {
                for (action, pressed) in tracker.handle(code, value) {
                    let msg = if pressed { Msg::Press(action) } else { Msg::Release(action) };
                    if !send(msg) {
                        return;
                    }
                }
            }
            _ => {} // EV_SYN, EV_MSC, ... ignored
        }
    }
}

// ioctl request numbers: _IOC(_IOC_READ=2, 'E', nr, size)
#[cfg(unix)]
const fn ioc_read(nr: u32, size: u32) -> u32 {
    (2 << 30) | (size << 16) | ((b'E' as u32) << 8) | nr
}

#[cfg(unix)]
fn device_name(fd: i32) -> Option<String> {
    let mut buf = [0u8; 256];
    let req = ioc_read(0x06, buf.len() as u32); // EVIOCGNAME(len)
    let rc = unsafe { libc::ioctl(fd, req as _, buf.as_mut_ptr() as *mut libc::c_void) };
    if rc < 0 {
        return None;
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    let name = String::from_utf8_lossy(&buf[..end]).trim().to_string();
    if name.is_empty() { None } else { Some(name) }
}

#[cfg(unix)]
fn key_capabilities(fd: i32) -> Option<Vec<u8>> {
    let mut bits = vec![0u8; 128]; // covers KEY_MAX (0x2ff)
    let req = ioc_read(0x20 + EV_KEY as u32, bits.len() as u32); // EVIOCGBIT(EV_KEY, len)
    let rc = unsafe { libc::ioctl(fd, req as _, bits.as_mut_ptr() as *mut libc::c_void) };
    if rc < 0 { None } else { Some(bits) }
}

#[cfg(unix)]
#[repr(C)]
struct InputAbsinfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

#[cfg(unix)]
fn abs_range(fd: i32, code: u16) -> Option<(i32, i32)> {
    let mut info = InputAbsinfo { value: 0, minimum: 0, maximum: 0, fuzz: 0, flat: 0, resolution: 0 };
    let req = ioc_read(0x40 + code as u32, std::mem::size_of::<InputAbsinfo>() as u32); // EVIOCGABS
    let rc = unsafe {
        libc::ioctl(fd, req as _, &mut info as *mut InputAbsinfo as *mut libc::c_void)
    };
    if rc < 0 || info.maximum <= info.minimum {
        None
    } else {
        Some((info.minimum, info.maximum))
    }
}

// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn face_buttons_map_positionally() {
        assert_eq!(map_button(BTN_SOUTH, 1), Some(PadAction::Select)); // A/Cross
        assert_eq!(map_button(BTN_EAST, 1), Some(PadAction::Back)); // B/Circle
        assert_eq!(map_button(BTN_WEST, 1), Some(PadAction::Dock)); // X/Square
        assert_eq!(map_button(BTN_NORTH, 1), Some(PadAction::Store)); // Y/Triangle
    }

    #[test]
    fn system_and_shoulder_buttons() {
        assert_eq!(map_button(BTN_TL, 1), Some(PadAction::PrevSection));
        assert_eq!(map_button(BTN_TR, 1), Some(PadAction::NextSection));
        assert_eq!(map_button(BTN_TL2, 1), Some(PadAction::PrevSection));
        assert_eq!(map_button(BTN_TR2, 1), Some(PadAction::NextSection));
        assert_eq!(map_button(BTN_START, 1), Some(PadAction::Dock));
        assert_eq!(map_button(BTN_MODE, 1), Some(PadAction::Dock));
        assert_eq!(map_button(BTN_SELECT, 1), Some(PadAction::Profiles));
        assert_eq!(map_button(BTN_DPAD_UP, 1), Some(PadAction::Up));
        assert_eq!(map_button(BTN_TRIGGER, 1), Some(PadAction::Select)); // generic
    }

    #[test]
    fn releases_autorepeat_and_unknown_buttons_do_not_map() {
        assert_eq!(map_button(BTN_SOUTH, 0), None);
        assert_eq!(map_button(BTN_SOUTH, 2), None); // kernel autorepeat
        assert_eq!(map_button(0x13d, 1), None); // BTN_THUMBL: deliberately unmapped
        assert_eq!(map_button(0x110, 1), None); // BTN_LEFT (mouse)
        assert_eq!(map_button(28, 1), None); // KEY_ENTER
    }

    #[test]
    fn hat_mapping() {
        assert_eq!(map_hat(ABS_HAT0X, -1), Some(PadAction::Left));
        assert_eq!(map_hat(ABS_HAT0X, 1), Some(PadAction::Right));
        assert_eq!(map_hat(ABS_HAT0Y, -1), Some(PadAction::Up));
        assert_eq!(map_hat(ABS_HAT0Y, 1), Some(PadAction::Down));
        assert_eq!(map_hat(ABS_HAT0X, 0), None);
        assert_eq!(map_hat(ABS_X, 1), None);
    }

    #[test]
    fn axis_normalization_covers_pad_families() {
        // Xbox/Switch style
        assert!((normalize_axis(-32768, -32768, 32767) + 1.0).abs() < 0.01);
        assert!(normalize_axis(0, -32768, 32767).abs() < 0.01);
        // DualShock/DualSense style 0..255
        assert!((normalize_axis(0, 0, 255) + 1.0).abs() < 0.01);
        assert!(normalize_axis(128, 0, 255).abs() < 0.01);
        assert!((normalize_axis(255, 0, 255) - 1.0).abs() < 0.01);
        // degenerate range
        assert_eq!(normalize_axis(5, 5, 5), 0.0);
    }

    #[test]
    fn stick_deadzone_and_hysteresis() {
        assert_eq!(stick_axis_direction(0.3, 0), 0); // inside deadzone
        assert_eq!(stick_axis_direction(0.6, 0), 1); // enter
        assert_eq!(stick_axis_direction(-0.6, 0), -1);
        assert_eq!(stick_axis_direction(0.4, 1), 1); // hysteresis: still held
        assert_eq!(stick_axis_direction(0.2, 1), 0); // released
        assert_eq!(stick_axis_direction(-0.9, 1), -1); // hard flip
    }

    #[test]
    fn axis_tracker_hat_transitions() {
        let mut t = AxisTracker::new();
        assert_eq!(t.handle(ABS_HAT0Y, -1), vec![(PadAction::Up, true)]);
        assert_eq!(t.handle(ABS_HAT0Y, -1), vec![]); // no duplicate press
        assert_eq!(
            t.handle(ABS_HAT0Y, 1),
            vec![(PadAction::Up, false), (PadAction::Down, true)]
        );
        assert_eq!(t.handle(ABS_HAT0Y, 0), vec![(PadAction::Down, false)]);
    }

    #[test]
    fn axis_tracker_stick_with_dualsense_range() {
        let mut t = AxisTracker::new();
        t.set_range(ABS_X, 0, 255);
        t.set_range(ABS_Y, 0, 255);
        assert_eq!(t.handle(ABS_X, 128), vec![]); // centred
        assert_eq!(t.handle(ABS_X, 255), vec![(PadAction::Right, true)]);
        assert_eq!(t.handle(ABS_X, 200), vec![]); // hysteresis band, still held
        assert_eq!(t.handle(ABS_X, 128), vec![(PadAction::Right, false)]);
        assert_eq!(t.handle(ABS_Y, 0), vec![(PadAction::Up, true)]); // Y up = low
        assert_eq!(t.handle(0x02, 255), vec![]); // ABS_Z trigger: ignored
    }

    #[test]
    fn repeat_timing() {
        let mut h = HeldState::new();
        h.press(PadAction::Down, 0);
        assert_eq!(h.drain(0), vec![PadAction::Down]); // immediate
        assert_eq!(h.drain(399), vec![]);
        assert_eq!(h.drain(400), vec![PadAction::Down]); // first repeat
        assert_eq!(h.drain(549), vec![]);
        assert_eq!(h.drain(550), vec![PadAction::Down]); // then every 150ms
        h.release(PadAction::Down);
        assert_eq!(h.drain(10_000), vec![]); // released: no more repeats
    }

    #[test]
    fn tap_between_polls_registers_once_and_buttons_never_repeat() {
        let mut h = HeldState::new();
        h.press(PadAction::Left, 0);
        h.release(PadAction::Left);
        h.press(PadAction::Select, 0);
        assert_eq!(h.drain(50), vec![PadAction::Left, PadAction::Select]);
        assert_eq!(h.drain(10_000), vec![]);
    }

    #[test]
    fn held_direction_is_reference_counted_across_sources() {
        let mut h = HeldState::new();
        h.press(PadAction::Right, 0); // D-pad
        h.press(PadAction::Right, 10); // stick too: no second immediate action
        assert_eq!(h.drain(10), vec![PadAction::Right]);
        h.release(PadAction::Right); // D-pad released, stick still holds
        assert_eq!(h.drain(400), vec![PadAction::Right]); // repeat continues
        h.release(PadAction::Right);
        assert_eq!(h.drain(10_000), vec![]);
    }

    #[test]
    fn long_stall_does_not_burst() {
        let mut h = HeldState::new();
        h.press(PadAction::Up, 0);
        assert_eq!(h.drain(0), vec![PadAction::Up]);
        assert_eq!(h.drain(60_000), vec![PadAction::Up]); // one, not hundreds
    }

    #[test]
    fn parses_synthetic_input_event() {
        let mut buf = [0u8; EVENT_SIZE];
        let off = EVENT_SIZE - 8;
        buf[off..off + 2].copy_from_slice(&EV_KEY.to_ne_bytes());
        buf[off + 2..off + 4].copy_from_slice(&BTN_SOUTH.to_ne_bytes());
        buf[off + 4..off + 8].copy_from_slice(&1i32.to_ne_bytes());
        assert_eq!(parse_input_event(&buf), Some((EV_KEY, BTN_SOUTH, 1)));
        assert_eq!(parse_input_event(&buf[..4]), None);
    }

    #[test]
    fn gamepad_capability_check() {
        let mut bits = vec![0u8; 128];
        assert!(!has_gamepad_buttons(&bits));
        bits[(BTN_SOUTH / 8) as usize] |= 1 << (BTN_SOUTH % 8);
        assert!(has_gamepad_buttons(&bits));
        // mouse-only bitmap
        let mut mouse = vec![0u8; 128];
        mouse[(0x110 / 8) as usize] |= 1 << (0x110 % 8); // BTN_LEFT
        assert!(!has_gamepad_buttons(&mouse));
        assert!(!has_gamepad_buttons(&[]));
    }

    #[test]
    fn gamepad_name_fallback() {
        assert!(is_gamepad_name("Xbox Wireless Controller"));
        assert!(is_gamepad_name("Sony Interactive Entertainment DualSense Wireless Controller"));
        assert!(is_gamepad_name("Nintendo Switch Pro Controller"));
        assert!(is_gamepad_name("8BitDo Pro 2"));
        assert!(!is_gamepad_name("AT Translated Set 2 keyboard"));
        assert!(!is_gamepad_name("Synaptics TouchPad"));
    }

    #[test]
    fn controller_without_hardware_is_quiet() {
        // Sandbox has no /dev/input; on a dev box with a pad this still
        // holds because nothing is being pressed.
        let mut pad = Controller::start();
        assert_eq!(pad.poll(), Vec::<PadAction>::new());
        if !pad.connected() {
            assert_eq!(pad.status(), "No controller");
        }
    }
}
