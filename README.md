# Magic Console Shell 🎮 v0.3

Game-first console shell for OpenFiddles, built with **Rust + Slint** —
real declarative UI elements (cards, pills, buttons, focus states),
not a TUI and not hand-drawn pixels.

Runs on **EmberKen** (dynamically pulls the newest release — TODO, see
limitations), ships as **one big `.airp`**, controller/keyboard navigable.

![Magic Console home](magic-console-gui.png)
![Launch screen](magic-console-gui-launch.png)
![Animation](magic-console-anim.gif)

## Mockup screens (v0.3)

Full console mockups, all real Slint elements, all reachable in-app and
renderable headless with `--screen <name>`:

| Screen | Shot | What it shows |
|---|---|---|
| Profiles | `mockup-profiles.png` | "Who's playing?" — Alyshia / Guest / Player 2 / Add player, sign-up + guest entry |
| Sign up | `mockup-signup.png` | Create player: username, avatar colors, PIN, live preview card |
| Setup | `mockup-setup.png` | First-boot wizard: Welcome / WiFi / Player / Display / Done, WiFi step |
| Dock | `mockup-dock.png` | Guide-style dock pulled up over home: running apps, quick settings, profile |
| Keyboard | `mockup-keyboard.png` | On-screen QWERTY with highlighted key + search field |
| Cursor | `mockup-cursor.png` | Mouse-cursor mode over a FruitVM app window |
| Security | `mockup-security.png` | `.airp` permission prompt: signed, hash verified, permissions, thermal/power guard |
| Games | `mockup-games.png` | SuperTuxKart, 0 A.D., Luanti, OpenArena, Xonotic, RetroArch with honest Porting/Planned chips |
| Switcher | `mockup-switcher.png` | Open apps still running, resume where you left off |
| Launch | `mockup-launch.png` | "Launching Ember Racer.airp — one file, verified, sandboxed" |

Home header now shows a switchable profile chip (whoever is playing),
not a fixed name.

## Why Slint

- Declarative `.slint` UI elements with layout, states and `animate` blocks —
  the shell is described as elements, like a real console UI.
- **Software renderer**: no GPU/OpenGL needed, works on embedded/console
  hardware and under Termux:X11.
- Same UI code can target desktop, embedded Linux (EmberKen/FlairiumOS)
  and Android later.

## Animation

- Staggered tile entrance (fade + scale, per-tile delay)
- Spring focus: selected tile scales up with a back-easing overshoot,
  ember border and a pulsing glow shadow
- Home ⇄ launch page crossfade + scale transition
- Animated launch progress bar, breathing launch icon
- Ambient sky/ember background glows slowly pulse

## Controls

- Arrows / WASD / hjkl — move focus (home, profiles, games, switcher, keyboard)
- Enter (A) — select / sign in / Allow; home tiles go through the
  security prompt first, then the launch screen
- Esc (B) — back / Deny / close dock; q / Esc on home — quit
- Tab or D — pull up / close the dock
- P — profiles · G — games · V — app switcher · Y — on-screen keyboard
- C — cursor mode (arrows move the cursor, Esc exits)
- U — setup wizard · N — sign up · X — security prompt
- Mouse/touch — click tiles, cards and buttons

## Build & run (desktop Linux)

```sh
cargo build --release
./target/release/magic-console-shell
```

Needs X11 or Wayland for the window (winit backend). Headless screenshots
use Slint's software renderer directly — no display needed:

```sh
./target/release/magic-console-shell --screenshot out.png [--screen NAME] [--select N]
# screens: home launch profiles signup setup keyboard cursor security games switcher dock
./target/release/magic-console-shell --frames frames/   # animation frame sequence
```

## Build on the phone (Termux)

Reality check, with numbers: Slint is a real framework, so this is **not**
the 300 KB zero-dependency TUI anymore.

- First build downloads the Slint dependency tree from crates.io
  (~240 MB in `~/.cargo/registry` on the phone) and `target/` grows to
  several hundred MB during the build. `cargo clean` afterwards reclaims
  `target/`; the registry cache can also be deleted.
- Release binary: ~15 MB (stripped).
- Build time is minutes, not seconds — plug the phone in.

```sh
pkg install rust x11-repo termux-x11-nightly
# plus the Termux:X11 companion app on the phone to display anything
cargo build --release
termux-x11 :0 &          # then open the Termux:X11 app
DISPLAY=:0 ./target/release/magic-console-shell
```

Plain Termux has no display: the binary builds there, but showing the UI
needs Termux:X11 (above) — it does not render inside the Termux terminal.

## EmberKen status

The footer reads `$EMBERKEN_VERSION` or an `emberken.version` file if
present. Dynamically pulling the newest EmberKen release and comparing
versions is the next step (AirP signing/delta/rollback work).

## Honest limitations (v0.3)

- Mockup/prototype: screens, navigation, profile selection state, dock
  toggle and cursor movement are real UI behavior, but there is no account
  server (sign-up creates nothing), no real game ports yet (chips say
  Porting/Planned), no real sandbox/permission enforcement, and tiles
  don't launch real apps — the security prompt and launch screen are the
  designed flow, not enforced security yet.
- UI prototype: tiles open the launch screen, they don't launch real apps yet.
- EmberKen auto-pull not implemented; battery/WiFi indicators are decorative.
- Clock is UTC. Window is fixed 1280×720 design size (scales via Slint).
- Slint is triple-licensed (GPL-3.0 / royalty-free / commercial) — fine for
  OpenFiddles' open model; keep the license in mind for any closed product.
