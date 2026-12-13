# FlairCon SDK Roadmap

Honest status. "Done" = compiles, tested in sandbox, in this repo.

## Done (v0.1)

- [x] Graphics: Vulkan primary / OpenGL fallback / CPU software,
  one wgpu-based API, WGSL shaders, textured quad, PNG textures,
  headless render + screenshot, window + vsync, honest caps
- [x] Input: keyboard + any standard controller (Linux js API,
  standard mapping, deadzone, D-pad/triggers/sticks)
- [x] Accounts: current player from acct.json, theme/avatar color
- [x] .airp metadata: compat/images/achievements parsing + checks
- [x] Save data: slots, atomic writes, migration, quota
- [x] Achievements: metadata-defined, per-account persistence,
  shell-readable file
- [x] Presence/friends: local only (acct.json friends,
  now-playing file). No server, not pretending
- [x] Audio: WAV decode, tone synth, mixer + volume.
  Null output device in this build; OGG not bundled
- [x] Networking: LAN discovery (UDP broadcast) + framed TCP
- [x] Assets: package-dir/.airp loading with cache
- [x] Store/update: index parse, update + compat check
- [x] Toasts: file protocol for shell notifications
- [x] Example game (Ember Tri) packaged as .airp

## Next, ranked

1. **Real audio output** — cpal/rodio backend on hardware builds
   (ALSA/PipeWire), OGG/Vorbis + MP3 decode, music streaming.
   Blocked in sandbox by missing ALSA dev libs, not by design.
2. **Shell-side toast watcher + achievement popups** — shell
   reads `<data>/toasts/` and achievement files, shows Xbox-style
   popups. Protocol already defined here.
3. **3D helpers** — mesh loading (glTF), camera, basic lighting,
   instancing on top of the wgpu core. The hard part (backends)
   is done; this is convenience layer.
4. **UI toolkit for games** — menus/HUD elements in Ember style
   (Slint is what the shell uses; games need something lighter
   that renders through the SDK).
5. **Physics** — integrate a Rust engine (rapier2d/3d) behind a
   thin SDK facade so games don't each vendor it.
6. **Text rendering** — fontdue/ab_glyph atlas + draw-text API
   (assets module already loads font bytes).
7. **Online multiplayer** — needs a server story first:
   accounts beyond local acct.json, NAT traversal/relay,
   anti-cheat basics. LAN play works today via `net`.
8. **Cloud saves** — needs the same account/server story;
   save format is already versioned JSON, ready to sync.
9. **Voice chat** — after online multiplayer; Opus codec +
   mic capture permission flow in shell security prompt.
10. **aarch64 builds** — Magic Board/phone-class hardware;
    SDK is portable Rust, needs cross-compile + on-device test.
11. **Controller rumble + gyro** — evdev force-feedback;
    mapping layer already standardizes buttons/axes.

## Explicitly not faking

- No online friends/presence server exists yet.
- No hardware acceleration is claimed on software adapters.
- Audio makes no sound until a device backend lands.
- Physical GPU/controller/audio untested in the dev sandbox;
  tested on hardware as FlairCon devices come up.
