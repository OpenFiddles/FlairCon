# FlairCon ARM64 Rust userland

No Alpine anywhere in this directory. Two deliverables, both static
aarch64 (ELF e_machine=183, no PT_INTERP/PT_DYNAMIC), verified with `file`.

## 1. `coreutils` — uutils coreutils 0.13.0 (Rust)

- Official release binary, not built here:
  `coreutils-0.13.0-aarch64-unknown-linux-musl.tar.gz` from
  github.com/uutils/coreutils releases (tag `0.13.0`, published 2026-11-20).
- Tarball sha256 `cc92024aa19c6e2b874d9017ca27ca370428aabef5e856200d1164cecee3dbc3`
  — matches the `digest` field GitHub's API publishes for that asset
  (saved in `downloads/uutils-latest.json`). No separate checksum file is
  published upstream; the API digest is the verification.
- Extracted multicall binary: `coreutils`, 11,145,704 bytes,
  sha256 `1d2087631f14f7c63d906b2845fbcdb85c2dd4cf2d9c9ed56a43fd633cc2c56f`,
  statically linked, stripped.
- Applets (105): see `coreutils-applets.txt`. Derived from the
  `feat_os_unix_musl` feature set in upstream `Cargo.toml` at tag 0.13.0
  (musl set excludes `stdbuf`). **Not runtime-verified** — no
  qemu-aarch64 on the build host; verify on target with `coreutils --help`.
- Install: put at `/usr/bin/coreutils`, symlink each applet name to it
  (or `/bin/<applet>`). It dispatches on argv[0], busybox-style.
- Not provided by coreutils (by design, GNU coreutils doesn't either):
  `sh`, `mount`, `ps`, `mkswap`, `swapon`, `reboot`/`poweroff`, `getty`,
  `ip`, `ping`, `modprobe`, `switch_root`, `udhcpc`. flaircon-init covers
  mount/zram/DHCP/reboot internally; `sh` is still needed for recovery
  mode, and `ps`/`mount`/`getty` are admin conveniences. Options: a
  static busybox (C) for those, or a Rust shell (e.g. brush) later.

## 2. `init` + `flaircon-init/` — own Rust PID 1

- Crate `flaircon-init/` (edition 2021, only dependency: `libc =0.2.191`).
- Built `cargo build --release --target aarch64-unknown-linux-musl`
  with `linker = "rust-lld"` (`.cargo/config.toml`), no C compiler.
- Binary copied to `init`: 470,912 bytes, stripped, static,
  sha256 `657cae6e854411770c01cc0eb543d2c5242c1b7f606d5ffddde670fdc6529ada`.
  Install as `/sbin/init` (or kernel `init=`).
- Host tests: `cargo test` — 13 passed (memory split incl. floor/cap/
  shrink cases, meminfo parse, swap header layout, grubenv/cmdline,
  DHCP discover/offer/request parse, Ethernet/IP/UDP frame roundtrip +
  checksums). `--check` prints the budget for the host, touches nothing;
  refuses to run as non-PID1 otherwise.
- **Not yet boot-tested** — needs QEMU aarch64 / real hardware run.

### What init does, in order

1. Blocks SIGTERM/SIGINT/SIGPWR (sigwait thread), ignores SIGPIPE.
2. Mounts: remount `/` rw (best effort), proc, sysfs, devtmpfs
   (tmpfs+mknod fallback), devpts, tmpfs `/dev/shm` `/run` `/tmp`,
   cgroup2 at `/sys/fs/cgroup`, `/dev/ptmx` + `/dev/fd` symlinks.
3. Hostname `flaircon-os` (+ `/etc/hostname`), sysctls
   `vm.swappiness=10`, `vm.vfs_cache_pressure=100`; ensures
   `flaircon` uid/gid 1000 in `/etc/passwd`+`/etc/group` if absent;
   creates `/home/flaircon`, `/var/lib/flaircon/airp`, `/run/user/1000`
   (0700, owned by 1000).
4. Memory split from `/proc/meminfo`: system 20% clamped
   [192 MiB, 1 GiB], game 65%, background 15% (game/background shrink
   proportionally if the floor pushes the sum over 100% on small RAM;
   headroom left unallocated on large RAM). Creates cgroups
   `flaircon-system` / `flaircon-game` / `flaircon-background` with
   `memory.max` (+ `memory.swap.max=max`), puts init in system,
   shell in game. Writes `/etc/flaircon/memory-budget` (key=value bytes)
   and `/etc/flaircon/ram-tier` (`1gb` <1.5 GiB, `2gb` <3 GiB,
   else `4gb-plus`).
5. zram: if `/sys/block/zram0` exists (EmberKen built-in; else tries
   `finit_module` on an uncompressed `zram.ko` under `/lib/modules`),
   sets lz4/zstd if offered, disksize 50% RAM capped 1 GiB, writes the
   swap v1 header itself (Rust mkswap: version/last_page/uuid/label
   `flaircon-zram`/`SWAPSPACE2`), `swapon(2)` priority 100. Busybox
   mkswap/swapon only as fallback if the syscall fails.
6. Bootloader state: reads `unlocked=` from `/boot/grub/grubenv`
   (probes non-root partitions ro if `/boot` isn't mounted), writes
   `/etc/flaircon/bootloader-state` as `unlocked=true|false|unknown`.
7. Recovery: kernel cmdline `flaircon.recovery=1` → exec `/bin/sh`
   (else `/bin/busybox sh`, `/usr/bin/sh`) on `/dev/console` as PID 1.
8. Networking thread: `lo` up; first non-lo interface (eth0 preferred),
   link up via ioctl, wait for carrier, DHCPv4 client over AF_PACKET
   with hand-built Ethernet/IPv4/UDP frames (DISCOVER/OFFER/REQUEST/ACK,
   4 tries per cycle, broadcast flag) — works with no address assigned,
   like udhcpc. Configures IPv4/netmask/default route via
   SIOCSIFADDR/SIOCSIFNETMASK/SIOCADDRT ioctls, writes
   `/etc/resolv.conf`, renews at lease/2 (clamped 60s–4h). After 3
   failed cycles, falls back to `busybox udhcpc` if present (needs its
   `default.script` in the image to configure anything) and keeps
   retrying the Rust client every 15s. Also tries `finit_module`
   `virtio_net.ko` if no interface appears.
9. Shell supervision: fork+exec `/usr/local/bin/flaircon-shell` in its
   own session, stdin `/dev/console`, stdout/stderr teed to
   `/dev/ttyS0` + `/tmp/flaircon-shell.log`, dropped to uid/gid 1000
   (setgroups/setgid/setuid), game cgroup, env `HOME=/home/flaircon`,
   `USER`/`LOGNAME=flaircon`, `PATH=/usr/local/bin:/usr/bin:/bin`,
   `XDG_RUNTIME_DIR=/run/user/1000`,
   `FLAIRCON_AIRP_DIR=/var/lib/flaircon/airp`,
   `FLAIRCON_ACCT=/var/lib/flaircon/acct.json`, `TERM=linux`.
   Respawn after 5s; reaps all zombies (orphans included) throughout.
10. Signals: SIGTERM/SIGPWR → kill shell, sync, `reboot(POWER_OFF)`;
    SIGINT → same with `RESTART`.

### Assumptions for the image builder

- Rootfs already mounted as `/` when this runs (initramfs/switch_root
  stage is separate); `/usr/local/bin/flaircon-shell` exists, aarch64.
- `FLAIRCON_AIRP_DIR` / `FLAIRCON_ACCT` paths above are this init's
  choice — align shell/games to them or patch `spawn_shell()`.
- `/bin/sh` present for recovery (busybox or other); without it,
  recovery falls through to shell supervision and logs loudly.
- Kernel: devtmpfs, cgroup v2 memory controller, zram, AF_PACKET,
  virtio-net (built-in or uncompressed .ko; compressed modules and
  module dependency resolution are not handled).

## Rust vs non-Rust, honestly

Rust: uutils coreutils (all 105 applets), flaircon-init (mounts,
cgroups, zram mkswap, DHCP, supervision). The shell/games are the other
agent's Rust work.
Non-Rust that remains in a bootable image: EmberKen kernel (C),
GRUB (C), musl libc statically linked into the Rust binaries (C),
firmware/UEFI, and — unless replaced — a `/bin/sh` (busybox C is the
pragmatic pick; it would also cover `ps`/`mount`/`getty`/`udhcpc`
fallback). No Alpine, no OpenRC, no shell-script init.

## x86_64 image (same userland, rebuilt 2026-12-13)

`build-image.sh` now mirrors the ARM64 build — the old Alpine/cage
x86_64 image is replaced. No Alpine anywhere in the x86_64 image
either (verified in build: no alpine/apk references in etc/scripts,
no apk files in rootfs).

- EmberKen x86_64 from release `ember-6.12.121-0353618`, hashes
  verified against `SHA256SUMS-all` (kernel `8cc18204…`, modules
  `7af7fdd0…`). Modules trimmed to console subset
  (gpu/net/usb/hid/input/mmc/nvme/ata/scsi/block/virtio/char/
  bluetooth/net/fs/crypto/lib/sound/block/arch), debug-stripped,
  gzipped: 77MiB / 2075 modules (full tarball 1.6GB unstripped).
- `flaircon-init` built `x86_64-unknown-linux-musl`, static-pie;
  host tests 13 passed. uutils coreutils 0.13.0
  `x86_64-unknown-linux-musl` official tarball sha256
  `2f457e5cc3d29bf7b75de5bb2ef60dd6276d1df8b90694bd52b5ec818c738fa6`,
  106 applets.
- Shell: existing linuxkms glibc build + runtime-lib closure
  (libinput/libxkbcommon/libudev/fontconfig/glibc…) in
  `/lib/x86_64-linux-gnu`, interpreter symlink `/lib64/ld-linux…`
  so .airp game binaries launch directly. Games: Ember
  2048/Snake/Mines/Tri + Luanti x86_64 .airp in
  `/var/lib/flaircon/airp`, acct.json Guest seed.
- Boot: GPT, dual-signed shim -> MOK-signed grubx64.efi (+MokManager)
  and BIOS core.img; press-D admin menu, owner unlock/relock,
  GPG-signed kernel/initramfs/grub.cfg, MOK-signed kernel.
- QEMU-proven (BIOS, virtio disk/GPU): shell home at 2GB and 1GB;
  serial shows memory split + zram + bootloader-state from Rust init.
- Non-Rust remainder, honestly: EmberKen kernel (C), GRUB/Flybuc (C),
  busybox static (sh/getty/udhcpc fallback), glibc + runtime libs,
  musl in static Rust binaries. Shell runs as uid 0 for KMS access
  (same as ARM64; uid-1000 drop is TODO). Bare metal, enrolled-MOK
  Secure Boot, WiFi, physical controllers untested.
