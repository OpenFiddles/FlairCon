# FlairCon Shell 🎮 v0.5 (Magic Console)

Game-first console shell for OpenFiddles, built with **Rust + Slint** —
real declarative UI elements (cards, pills, buttons, focus states),
not a TUI and not hand-drawn pixels.

Runs on **EmberKen** (dynamically pulls the newest release — TODO, see
limitations), ships as **one big `.airp`**, controller/keyboard navigable.

![Magic Console home](magic-console-gui.png)
![Launch screen](magic-console-gui-launch.png)
![Animation](magic-console-anim.gif)


![FlairCon home — Luanti hero art](xbox-home-luanti.png)
![AirP Store](xbox-store.png)
![Proof video poster](flaircon-luanti-register-poster.png)

**Proof video:** [`flaircon-luanti-register.mp4`](flaircon-luanti-register.mp4)
(44 s, 1280×720) — Games with no Luanti tile → Store install → tile
registers → security prompt → Luanti main menu → Guide dock → Home
hero art → cursor. Shell segments are rendered headlessly driving the
real UI callbacks (`--demo-frames`); the Luanti segment is a real
Xvfb/x11grab capture. (The sandbox lacks `libxkbcommon-x11`, so a live
winit window can't be grabbed there; `--demo-register` runs the same
flow in a real window where that library exists.)

## v0.5 — Xbox-style UI, compat, store, settings, developer mode

Design: cinematic art-first Home (focused game's hero art fills the
background, compact card row low on screen, white focus ring, LB/RB
tabs Home / My games & apps / Store / Settings, Guide dock). Layout
inspiration only — OpenFiddles baby sky blue + softened fiery orange
on dark neutral, no Xbox green/logos. UI slop removed: no gradient
blobs, no fake chips; compat is one small text line where it matters.

### AirP compat + images metadata

`package.json` gains two backward-compatible blocks (old packages
without them still parse; compat shows as "unknown"):

```json
"compat": {"systems": ["flaircon", "flairiumos"], "arch": ["x86_64"],
           "min_shell": "0.3", "codename": "Magic Console"},
"images": {"icon": "files/share/images/icon.png",
           "hero": "files/share/images/hero.png",
           "screenshots": ["files/share/images/shot1.png"]}
```

Known systems: `flaircon` (FlairCon / Magic Console), `flairiumos`,
`flairos`. The AirP tool (v0.3.0) creates/verifies both blocks
(`--systems`, `--arch`, `--codename`, `--min-shell`, image flags);
`airp info` prints "runs on: FlairCon (Magic Console) ✓ · …".
All four games (Ember 2048/Snake/Mines, Luanti) were repackaged with
compat + real title art and pass `airp verify`. The shell blocks
launch of an incompatible package with the reason (tested with a
deliberately incompatible package, then removed). Image paths are
validated (inside `files/`, png/jpg, size-capped, no symlinks);
packages without art get a clean solid-color fallback.

### Dynamic registration — not on disk, not shown

Home/My games tiles come ONLY from `.airp` files actually in the
airp dir (plus the Store card). Mock/Porting tiles are gone from
installed views; coming-soon titles live in the Store. The shell
rescans on entering Home/Games/Store, on **R**, and automatically
when the airp directory changes (name+size signature checked ~1 s) —
add/remove a file and tiles follow without a restart.

### AirP Store (local-first)

`airp-store/index.json` + payloads in `airp-store/packages/`
(symlinks to `airp/` in-repo, so nothing is duplicated). Entries show
name, version, size, compat badges and real Installed/Install/
Update/Coming soon state from disk. Install verifies the index
SHA-256, copies into the airp dir, and the tile registers instantly;
uninstall removes it. Luanti is listed as **"Luanti for FlairCon
(Magic Console)"**. No remote server yet — `store_index_url` in
settings.json is ready for one. CLI: `--store list|install|uninstall`.

### Per-user theme color

Each account has `theme_color` in acct.json (default ember
`#ff8c42`). Settings → Personalization: 8 curated swatches + custom
hex. Applies immediately shell-wide (accent, Play, focus, cursor
dot, dock, profile) and follows the profile when switching players.
CLI: `--acct theme <username> <#hex|name>`.

### Cursor + any controller

Custom FlairCon cursor (`assets/flaircon-cursor*.svg/png`): sky arrow,
ember hotspot dot in your theme color, hover/pressed states; system
cursor hidden over the shell in cursor mode (**C**).

Any standard controller — Xbox One/Series, DualShock 4, DualSense,
Switch Pro, 8BitDo, generic USB/Bluetooth HID — via Linux evdev
positional codes (`src/controller.rs`, no new crates), hotplug,
connected name shown on Home/dock. Mapping: D-pad/sticks move,
**A** select, **B** back, **X** guide, **Y** store, **LB/RB**
sections, Start guide, Select players. Deadzone + repeat built in.
Physical pads are untested in the sandbox (no `/dev/input`); the
mapping pipeline is unit-tested with synthetic evdev events, and
Developer options has a live controller test screen. Launched games
read the pad themselves (never grabbed by the shell).

### Settings — everything, honestly

Profile & accounts, Personalization, Display, Audio, Network,
Controllers & input, Storage (real package sizes + cache clear),
Apps & packages, Security, System info, About. Working settings
persist (acct.json per user, `settings.json` system); not-yet-real
ones (mixer volume, display scaling) say so — no fake toggles.

**Developer mode:** Settings → System info → tap **Build** 10 times
(countdown toasts from 4 steps away) → unlocked permanently in
settings.json until disabled in Developer options (debug overlay,
FPS toggle, verbose log, rescan, acct/settings viewer, controller
test). It never bypasses the .airp launch prompt or the bootloader.

**Bootloader policy:** locked by default, but it's the owner's
hardware — unlock from the Ctrl+D admin menu with the admin password
after clear warnings; it depends on whoever owns it next. State
shows in Settings → Security and at boot; relock in the same menu.
Developer mode does not unlock the bootloader by itself.

## Screens (v0.4, historical)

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
