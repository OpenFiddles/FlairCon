# Luanti for FlairCon

Real `.airp` package: `airp/luanti-5.15.2.airp` (14,169,301 bytes,
SHA-256 `875db862c39749a8cad80a76541a3442a5f5ba68c43601153a07fb5f0eebb7b1`,
`airp verify` passes, 1,651 payload files).

## What it is

Luanti 5.15.2 (open voxel sandbox, formerly Minetest) with Minetest
Game included. Official Luanti releases publish no Linux binary, so
this is Debian's build: `luanti 5.15.2+dfsg-2` (amd64),
`luanti-data`, `luanti-game-minetest`, plus the shared libraries the
Debian binary needs that a base system may lack (LuaJIT, jsoncpp,
libpq, LevelDB, prometheus-cpp, spatialindex, jpeg-turbo,
civetweb, snappy) and the Arimo/Cousine/Droid fonts its data
symlinks to. Every `.deb` was SHA-256-verified against Debian's
signed package index before packaging (approved by Alyshia,
2026-12-13).

License: LGPL-2.1-or-later (Luanti), Minetest Game and bundled
libraries under their own licenses — copyright files are inside the
package at `files/share/doc/<package>/copyright`.

## Layout inside the .airp

- `files/bin/luanti` — wrapper entrypoint (`wrapper.sh` here):
  sets `LD_LIBRARY_PATH` to the bundled libs, `MINETEST_USER_PATH`
  to `~/.local/share/flaircon/luanti` (worlds/settings live there,
  override with `FLAIRCON_LUANTI_USER`), `MINETEST_GAME_PATH` to
  the bundled games, then execs the real binary.
- `files/bin/luanti-bin` — the real Debian Luanti binary. It finds
  its data at `../share/luanti` relative to itself.
- `files/lib/luanti/` — bundled `.so` files (dereferenced; the
  shell's extractor rejects symlinks).
- `files/share/luanti/` — builtin/client/textures/fonts/games data
  (autopkgtest data excluded).

## Repackage

Stage the Debian packages extracted into a root tree
(`dpkg-deb -x` each `.deb` into one directory), then:

```sh
./package.sh /path/to/extracted-root
```

which assembles `packaging/` and runs
`airp make packaging --out ../../airp/luanti-5.15.2.airp`.
The assembled payload binaries are not committed to git; the
finished `.airp` (14 MB) is.

## Honest limits

- x86_64 only. Phone/aarch64 needs an aarch64 build.
- Tested headless under Xvfb with software OpenGL (llvmpipe):
  main menu renders and Minetest Game is selectable
  (`../../luanti-launched.png`, launched through the FlairCon
  `--airp launch luanti` path). Software-GL gameplay will be slow;
  on real GPU hardware it should run properly.
- No audio device in the test sandbox (ALSA error in log); sound
  is untested.
- Same launch honesty as every FlairCon .airp: safe extraction +
  scrubbed environment, not a kernel sandbox, no signature
  verification yet.
