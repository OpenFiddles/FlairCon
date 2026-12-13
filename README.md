# Magic Console Shell 🎮 v0.4

Game-first console shell for OpenFiddles, built with **Rust + Slint** —
real declarative UI elements (cards, pills, buttons, focus states),
not a TUI and not hand-drawn pixels.

Runs on **EmberKen** (dynamically pulls the newest release — TODO, see
limitations), ships as **one big `.airp`**, controller/keyboard navigable.

![Magic Console home](magic-console-gui.png)
![Launch screen](magic-console-gui-launch.png)
![Animation](magic-console-anim.gif)

## Screens (v0.4)

All real Slint elements, all reachable in-app and renderable headless
with `--screen <name>`. Profiles/sign-up/PIN, Games tiles, the security
prompt, dock and switcher now run on **real local accounts and real
`.airp` packages** (below); setup/keyboard/cursor are still mockups:

| Screen | Shot | What it shows |
|---|---|---|
| Profiles | `mockup-profiles.png` | "Who's playing?" — real accounts from `acct.json` + Add player, sign-up + guest entry |
| Sign up | `mockup-signup.png` | Create player for real: username (validated, unique), avatar color, optional PIN, live preview |
| Setup | `mockup-setup.png` | First-boot wizard: Welcome / WiFi / Player / Display / Done, WiFi step |
| Dock | `mockup-dock.png` | Guide-style dock over home: the real running `.airp` process (K closes it), quick settings, profile |
| Keyboard | `mockup-keyboard.png` | On-screen QWERTY with highlighted key + search field |
| Cursor | `mockup-cursor.png` | Mouse-cursor mode over a FruitVM app window |
| Security | `mockup-security.png` | `.airp` prompt with the real filename, size, SHA-256 and manifest; Allow extracts + launches, Deny returns |
| Games | `mockup-games.png` | Real `.airp` packages first (Ready — Ember 2048/Snake/Mines + Luanti), then SuperTuxKart, 0 A.D., OpenArena, Xonotic, RetroArch with honest Porting/Planned chips |
| Switcher | `mockup-switcher.png` | The real running app (name, version, pid); K closes it for real |
| Launch | `mockup-launch.png` | "Launching Ember Racer.airp — one file, verified, sandboxed" |

Home header shows the active account from `acct.json` (switchable, not
a fixed name), and the second home tile becomes the first real `.airp`
package when one is present.

## Real local accounts (`acct.json`)

No server, no hardcoded players. First run seeds exactly one account —
**Guest** (see `acct.sample.json`) — and sign-up creates real accounts.

- Path: `$FLAIRCON_ACCT`, else `~/.config/flaircon/acct.json`, else
  `./acct.json` when `HOME` is unset.
- Schema v1: `{version, accounts: [{id, username, avatar_color,
  pin_hash, salt, created_at, last_played}], active_account}`.
- PIN is optional (4–8 digits), stored only as
  `hex(SHA-256(salt_hex + ":" + pin))` with a per-account random salt —
  never plaintext. It is a local profile lock, not a vault: short PINs
  are brute-forceable offline, so don't reuse a real password.
- Sign-in sets `active_account` + `last_played` and persists atomically
  (temp file + rename). PIN accounts get a PIN-pad screen.
- CLI proof: `--acct list`, `--acct add <username> [pin] [color]`
  (color = palette name like `ember`/`sky` or `#rrggbb`),
  `--acct whoami`, `--acct signin <username> [pin]`.

## Real `.airp` packages

Contract (AirP format 2): a `.airp` is a zip with `package.json` at the
root (`name, version, description, maintainer, license, arch, sha256, …`)
and payload entrypoint `files/bin/<name>`.

- Scan dir: `$FLAIRCON_AIRP_DIR`, else `./airp`. Real packages appear in
  Games (Ready) and on home; broken packages are reported by
  `--airp list` and never offered as tiles.
- The security prompt shows the actual filename, size, SHA-256 of the
  file (computed by the shell) and manifest fields. **Allow** extracts
  to `$FLAIRCON_CACHE` (else `~/.cache/flaircon/<name>-<version>`,
  freshly per launch; path-traversal and symlink entries are refused),
  `chmod +x` the entrypoint, and launches it with a scrubbed
  environment (only `PATH`, `DISPLAY`, `HOME`, `FLAIRCON_*`, plus
  `FLAIRCON_ACCOUNT`/`FLAIRCON_AIRP_NAME`/`FLAIRCON_AIRP_VERSION`),
  cwd = extraction dir. Dock/switcher track the real child; **K**
  closes it (whole process group).
- Extra launch args: `$FLAIRCON_LAUNCH_ARGS` (whitespace-split), e.g.
  `FLAIRCON_LAUNCH_ARGS="--screenshot /tmp/game.png"`.
- CLI proof: `--airp list`;
  `--airp launch <name> [--headless-test] [-- args...]` — headless-test
  launches, waits briefly (`$FLAIRCON_TEST_WAIT_MS`, default 1500),
  reports pid/exit, and kills it if still running. `--self-test-ui`
  drives sign-up → PIN → security → Allow → close headless (point
  `FLAIRCON_ACCT` at a temp file; it creates a `selftest` account).

### Luanti

`airp/luanti-5.15.2.airp` (14 MB) is a real port, not a mock: Debian's
Luanti 5.15.2 build (official Luanti publishes no Linux binary) with
Minetest Game and its needed libraries bundled, packaged with the AirP
tool. Worlds save to `~/.local/share/flaircon/luanti`. Launch proof:
`luanti-launched.png` (main menu rendered under Xvfb/software GL via
`--airp launch luanti`). Details, license and repackage steps:
[`games/luanti/README.md`](games/luanti/README.md). x86_64 only.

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
- Enter (A) — select / sign in / Allow; real packages go through the
  security prompt first, then actually launch
- K (in dock/switcher) — close the running app for real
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
# screens: home launch profiles signup setup keyboard cursor security games switcher dock pin
# screenshots show real data: acct.json accounts, real .airp tiles, real hash
./target/release/magic-console-shell --frames frames/   # animation frame sequence
./target/release/magic-console-shell --acct list         # real accounts
./target/release/magic-console-shell --airp list         # real packages
./target/release/magic-console-shell --help              # everything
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

## Honest limitations (v0.4)

- Accounts and `.airp` launching are real (above), but there is **no
  sandbox**: a launched package runs as your user with full filesystem
  access. Extraction blocks path traversal/symlinks and the environment
  is scrubbed, and the prompt shows the real SHA-256 for a human to
  check — but **no signature is verified**. Only Allow packages you trust.
- No account server/sync (local `acct.json` only), no real big-game
  ports yet (chips say Porting/Planned), one real app runs at a time,
  and setup/keyboard/cursor screens are still mockups. Mock home tiles
  open a clearly-labeled preview, not a real app.
- EmberKen auto-pull not implemented; battery/WiFi indicators are decorative.
- Clock is UTC. Window is fixed 1280×720 design size (scales via Slint).
- Slint is triple-licensed (GPL-3.0 / royalty-free / commercial) — fine for
  OpenFiddles' open model; keep the license in mind for any closed product.
