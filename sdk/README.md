# FlairCon SDK

One developer API for **FlairCon** (codename *Magic Console*) games
and apps. Rust crate: `flaircon-sdk`. Example game:
`examples/ember-tri`.

## Graphics: Vulkan, OpenGL, and more

One API, three backends, tried in order:

| Backend | When | Notes |
|---|---|---|
| **Vulkan** | Primary. Real GPU on FlairCon/FlairiumOS/desktop | WGSL shaders |
| **OpenGL / GLES** | Fallback when Vulkan is missing | Same WGSL, translated by wgpu/naga |
| **Software (CPU)** | Last resort, no GPU at all | Built-in rasterizer, always works |

Powered by [wgpu](https://wgpu.rs): write WGSL once, run on
Vulkan or OpenGL. Capability reporting is honest — a software
adapter (llvmpipe/lavapipe in a VM or sandbox) reports
`hardware_accelerated: false`. Never claim GPU you don't have.

```rust
use flaircon_sdk::{Renderer, Scene, BackendPreference};

let mut r = Renderer::new_headless(BackendPreference::Auto, 1280, 720)?;
println!("{}", r.capabilities().summary());
// e.g. "OpenGL | llvmpipe | Cpu | hw-accel: false" in a sandbox,
//      "Vulkan | Mali-G31 | IntegratedGpu | hw-accel: true" on hardware.
r.draw(&Scene { angle: 0.6, ..Default::default() });
r.save_png("frame.png".as_ref())?;
```

Window mode: `Renderer::new_window(pref, window, vsync)` with a
winit window; `draw()` presents each frame. `Scene` supports
clear color, rotation/offset, and a PNG texture
(`Scene::with_texture_png`). Frame loop, resize and FPS counting
are shown in the example.

Force a backend for testing: `BackendPreference::Vulkan`,
`::OpenGl`, `::Software`, or `--backend vulkan|gl|software` in
the example.

## Quickstart

```bash
cd sdk
cargo test -p flaircon-sdk
cargo run --release -p ember-tri -- --screenshot frame.png  # headless
cargo run --release -p ember-tri                            # window
```

Controls: WASD/arrows or D-pad/left stick move, Space/A burst,
Esc/B quit.

## Modules

| Module | What |
|---|---|
| `gfx` | Renderer, Scene, Vulkan/OpenGL/software |
| `backend` | Backend preference + honest capabilities |
| `input` | Keyboard + **any standard controller** (see mapping) |
| `acct` | Current player from `acct.json` (username, avatar/theme color, friends). PINs never exposed |
| `airp_meta` | Read your own `package.json`: compat, images, achievements; compat check |
| `save` | Per-player per-game save slots, atomic writes, versioning/migration, quota |
| `achievements` | Defined in package metadata, unlock/progress persisted per account, shell-readable file |
| `presence` | Local friends + "now playing" file for the shell. **No online server yet** |
| `audio` | WAV decode, tone synth, software mixer, volume. Null output device in this build (honest), OGG not bundled yet |
| `net` | LAN lobby discovery (UDP broadcast) + framed TCP messages. LAN only |
| `assets` | Load textures/fonts/audio/text from package dir or `.airp`, cached, traversal-safe |
| `store` | Store index parsing, update check, compat check |
| `toast` | Request a shell toast via JSON file protocol in `<data>/toasts/` |

Data dir: `$FLAIRCON_DATA_DIR` → `$XDG_DATA_HOME/flaircon` →
`~/.local/share/flaircon`.

## Controller mapping (any pad)

Xbox, DualShock 4 / DualSense, Switch Pro, 8BitDo and generic
USB/Bluetooth HID pads all speak the Linux joystick API; the SDK
maps them to one standard layout:

| SDK button | Typical pad |
|---|---|
| A / B / X / Y | Bottom / right / left / top face buttons |
| LB / RB | Bumpers |
| LT / RT | Triggers (analog + button at >50%) |
| DPadUp/Down/Left/Right | D-pad |
| LeftStick / RightStick | Stick clicks; axes with 0.15 deadzone |
| Back / Start / Guide | View/Share, Menu/Options, Xbox/PS/Home |

`InputState::confirm()` = Enter/Space/A, `back()` = Esc/B,
`move_axis()` merges WASD + arrows + D-pad + left stick.

## Package your game as .airp

`package.json` (format 2) with compat + images + achievements:

```json
{
  "name": "my-game", "version": "1.0.0", "format": 2,
  "compat": { "systems": ["flaircon", "flairiumos"],
              "arch": ["x86_64"], "min_shell": "0.3",
              "codename": "Magic Console" },
  "images": { "icon": "files/share/images/icon.png",
              "hero": "files/share/images/hero.png",
              "screenshots": ["files/share/images/shot1.png"] },
  "achievements": [
    { "id": "first-win", "title": "First Win", "description": "..." }
  ]
}
```

Payload: `files/bin/my-game` (entrypoint), `files/share/...`
(assets). Build with the AirP tool:
`airp make <packaging-dir>` then `airp verify <file>.airp`.
See `examples/ember-tri/packaging/` for a working layout.
The shell only shows your tile if the `.airp` is on disk, and
shows compat badges + title art from this metadata.

## Backend matrix

| System | Vulkan | OpenGL | Software |
|---|---|---|---|
| FlairCon hardware (target) | ✅ primary | ✅ fallback | ✅ |
| FlairiumOS desktop | ✅ | ✅ | ✅ |
| Dev sandbox / VM (llvmpipe) | ⚠️ only with lavapipe ICD | ✅ software GL | ✅ |
| Headless CI | ⚠️ | ⚠️ | ✅ guaranteed |

## Performance notes

- Sandbox/VM rendering is CPU software (llvmpipe) — fine for
  screenshots and logic, slow for real gameplay. Judge
  performance on a real GPU.
- wgpu adds binary size (~10 MB class); the software fallback
  keeps tiny/retro games possible without any GPU stack.
- Vsync on = Fifo present mode; `--no-vsync` = Immediate when
  the surface supports it.

Roadmap: see [ROADMAP.md](ROADMAP.md).
