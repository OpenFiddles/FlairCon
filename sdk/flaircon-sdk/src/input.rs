//! Input: keyboard + ANY standard game controller.
//!
//! Controllers are read through the Linux joystick API
//! (`/dev/input/js0`..`js3`), which every standard pad speaks —
//! Xbox, DualShock/DualSense, Switch Pro, 8BitDo, generic
//! USB/Bluetooth HID pads (via the kernel `xpad`/`hid-playstation`/
//! `hid-nintendo`/generic HID drivers). Buttons/axes are mapped to
//! one standard layout (A/B/X/Y, bumpers, triggers, D-pad, sticks)
//! using the common Xbox-style ordering those drivers expose.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Button {
    A,
    B,
    X,
    Y,
    LB,
    RB,
    LT,
    RT,
    Back,
    Start,
    Guide,
    LeftStick,
    RightStick,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Escape,
    Space,
    W,
    A,
    S,
    D,
    Q,
    E,
    Other(char),
}

/// Standard-mapping table: Linux js button index -> SDK button.
/// Xbox-style ordering exposed by xpad and most HID pads.
pub fn map_js_button(index: u8) -> Option<Button> {
    Some(match index {
        0 => Button::A,
        1 => Button::B,
        2 => Button::X,
        3 => Button::Y,
        4 => Button::LB,
        5 => Button::RB,
        6 => Button::Back,
        7 => Button::Start,
        8 => Button::Guide,
        9 => Button::LeftStick,
        10 => Button::RightStick,
        _ => return None,
    })
}

/// Axis indices: 0/1 left stick, 2 LT, 3/4 right stick, 5 RT,
/// 6/7 D-pad (hat). Returns (name) for docs/tests.
pub fn map_js_axis(index: u8) -> Option<&'static str> {
    Some(match index {
        0 => "left_x",
        1 => "left_y",
        2 => "lt",
        3 => "right_x",
        4 => "right_y",
        5 => "rt",
        6 => "dpad_x",
        7 => "dpad_y",
        _ => return None,
    })
}

#[derive(Debug, Clone, Default)]
pub struct ControllerState {
    pub connected: bool,
    pub name: String,
    pub buttons: HashSet<Button>,
    pub left_stick: [f32; 2],
    pub right_stick: [f32; 2],
    pub triggers: [f32; 2],
}

impl ControllerState {
    pub fn pressed(&self, b: Button) -> bool {
        self.buttons.contains(&b)
    }
    /// Apply one raw js event (pure, unit-tested).
    pub fn apply_js_event(&mut self, kind: u8, number: u8, value: i16) {
        match kind & 0x7f {
            1 => {
                // button
                if let Some(b) = map_js_button(number) {
                    if value != 0 {
                        self.buttons.insert(b);
                    } else {
                        self.buttons.remove(&b);
                    }
                }
            }
            2 => {
                // axis
                let v = value as f32 / 32767.0;
                match number {
                    0 => self.left_stick[0] = deadzone(v),
                    1 => self.left_stick[1] = deadzone(v),
                    2 => self.triggers[0] = (v + 1.0) / 2.0,
                    3 => self.right_stick[0] = deadzone(v),
                    4 => self.right_stick[1] = deadzone(v),
                    5 => self.triggers[1] = (v + 1.0) / 2.0,
                    6 => {
                        self.buttons.remove(&Button::DPadLeft);
                        self.buttons.remove(&Button::DPadRight);
                        if v < -0.5 {
                            self.buttons.insert(Button::DPadLeft);
                        } else if v > 0.5 {
                            self.buttons.insert(Button::DPadRight);
                        }
                    }
                    7 => {
                        self.buttons.remove(&Button::DPadUp);
                        self.buttons.remove(&Button::DPadDown);
                        if v < -0.5 {
                            self.buttons.insert(Button::DPadUp);
                        } else if v > 0.5 {
                            self.buttons.insert(Button::DPadDown);
                        }
                    }
                    _ => {}
                }
                if self.triggers[0] > 0.5 {
                    self.buttons.insert(Button::LT);
                } else {
                    self.buttons.remove(&Button::LT);
                }
                if self.triggers[1] > 0.5 {
                    self.buttons.insert(Button::RT);
                } else {
                    self.buttons.remove(&Button::RT);
                }
            }
            _ => {}
        }
    }
}

pub fn deadzone(v: f32) -> f32 {
    if v.abs() < 0.15 {
        0.0
    } else {
        v
    }
}

/// Polls /dev/input/js* (non-blocking). No device = `connected:false`,
/// never an error — keyboard-only play always works.
pub struct Controller {
    file: Option<std::fs::File>,
    pub state: ControllerState,
}

impl Controller {
    pub fn open_first() -> Self {
        for i in 0..4 {
            let path = format!("/dev/input/js{i}");
            if let Ok(f) = std::fs::File::open(&path) {
                set_nonblocking(&f);
                return Self {
                    file: Some(f),
                    state: ControllerState {
                        connected: true,
                        name: format!("Controller ({path})"),
                        ..Default::default()
                    },
                };
            }
        }
        Self {
            file: None,
            state: ControllerState::default(),
        }
    }

    pub fn poll(&mut self) -> &ControllerState {
        use std::io::Read;
        if let Some(f) = &mut self.file {
            let mut buf = [0u8; 8 * 32];
            loop {
                match f.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        for ev in buf[..n].chunks_exact(8) {
                            let value = i16::from_le_bytes([ev[4], ev[5]]);
                            self.state.apply_js_event(ev[6], ev[7], value);
                        }
                        if n < buf.len() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        }
        &self.state
    }
}

fn set_nonblocking(f: &std::fs::File) {
    use std::os::unix::io::AsRawFd;
    unsafe {
        let flags = libc_fcntl_get(f.as_raw_fd(), 3 /* F_GETFL */);
        libc_fcntl(f.as_raw_fd(), 4 /* F_SETFL */, flags | 0x800 /* O_NONBLOCK */);
    }
}

// Tiny fcntl shim so the SDK needs no libc dependency for this.
extern "C" {
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
}
unsafe fn libc_fcntl(fd: i32, cmd: i32, arg: i32) -> i32 {
    fcntl(fd, cmd, arg)
}
unsafe fn libc_fcntl_get(fd: i32, cmd: i32) -> i32 {
    fcntl(fd, cmd)
}
// (two-arg form above is only used via the wrapper below)
#[allow(dead_code)]
fn _unused(f: &std::fs::File) {
    use std::os::unix::io::AsRawFd;
    unsafe { libc_fcntl_get(f.as_raw_fd(), 3) };
}

#[derive(Debug, Clone, Default)]
pub struct InputState {
    pub keys: HashSet<Key>,
    pub controller: ControllerState,
    pub quit: bool,
}

impl InputState {
    /// Unified "confirm" = Enter / Space / controller A.
    pub fn confirm(&self) -> bool {
        self.keys.contains(&Key::Enter)
            || self.keys.contains(&Key::Space)
            || self.controller.pressed(Button::A)
    }
    pub fn back(&self) -> bool {
        self.keys.contains(&Key::Escape) || self.controller.pressed(Button::B)
    }
    /// Movement vector from WASD/arrows/D-pad/left stick, -1..1.
    pub fn move_axis(&self) -> [f32; 2] {
        let mut x = self.controller.left_stick[0];
        let mut y = -self.controller.left_stick[1];
        if self.keys.contains(&Key::Left) || self.keys.contains(&Key::A) || self.controller.pressed(Button::DPadLeft) {
            x -= 1.0;
        }
        if self.keys.contains(&Key::Right) || self.keys.contains(&Key::D) || self.controller.pressed(Button::DPadRight) {
            x += 1.0;
        }
        if self.keys.contains(&Key::Up) || self.keys.contains(&Key::W) || self.controller.pressed(Button::DPadUp) {
            y += 1.0;
        }
        if self.keys.contains(&Key::Down) || self.keys.contains(&Key::S) || self.controller.pressed(Button::DPadDown) {
            y -= 1.0;
        }
        [x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn standard_mapping() {
        assert_eq!(map_js_button(0), Some(Button::A));
        assert_eq!(map_js_button(1), Some(Button::B));
        assert_eq!(map_js_button(7), Some(Button::Start));
        assert_eq!(map_js_axis(6), Some("dpad_x"));
    }
    #[test]
    fn events_update_state() {
        let mut s = ControllerState::default();
        s.apply_js_event(1, 0, 1);
        assert!(s.pressed(Button::A));
        s.apply_js_event(1, 0, 0);
        assert!(!s.pressed(Button::A));
        s.apply_js_event(2, 6, 32767);
        assert!(s.pressed(Button::DPadRight));
        s.apply_js_event(2, 0, 1000); // inside deadzone
        assert_eq!(s.left_stick[0], 0.0);
    }
    #[test]
    fn unified_input() {
        let mut i = InputState::default();
        i.keys.insert(Key::D);
        assert_eq!(i.move_axis(), [1.0, 0.0]);
        i.controller.buttons.insert(Button::A);
        assert!(i.confirm());
    }
}
