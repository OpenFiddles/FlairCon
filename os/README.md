# FlairCon OS

Bootable GPT disk images (x86_64 + ARM64): EmberKen kernel + Rust
userland (flaircon-init PID1, uutils coreutils — **no Alpine
anywhere**) + FlairCon shell (Slint/Rust, direct KMS) + real `.airp`
games (Ember 2048, Ember Snake, Ember Mines, Ember Tri, Luanti) +
local `acct.json` accounts (Guest seed). See `RUST-USERLAND.md`.

- Images: `flaircon-os.img` (x86_64), `flaircon-os-arm64.img`
  (see `SHA256SUMS`), compressed `.img.xz` copies alongside.
- Write to USB/disk: `dd if=flaircon-os.img of=/dev/sdX bs=4M status=progress`
  (double-check the target device — dd erases it).
- Boots UEFI (shim -> Flybuc/GRUB) and BIOS (GRUB core.img).
- Normal boot goes straight to the FlairCon home screen. Root account
  is locked; the shell currently runs as uid 0 for direct-KMS access
  (same on ARM64 — dropping to uid 1000 is a known TODO).

## Bootloader lock (the Ctrl+D menu)

GRUB itself has no Ctrl+D menu. Closest real equivalent, implemented:
at the boot menu (3s window) press **D** to open the Admin menu.
Admin entries, editing entries (`e`) and the GRUB shell (`c`) require
the admin username `admin` + admin password. Only a PBKDF2 hash of
the password is on the image; plaintext is held by OpenFiddles
(`keys/ADMIN-PASSWORD.txt`, never in the image or repo).

## Verified boot chain

1. **Secure Boot**: `EFI/BOOT/BOOTX64.EFI` is Microsoft+Canonical
   dual-signed shim; `grubx64.efi` and the EmberKen kernel are signed
   with the FlairCon MOK. Public cert: `EFI/FLYBUC/flaircon-mok.cer`.
   First boot: MokManager prompts to enroll the MOK (or enroll the
   .cer in firmware setup). **Without enrollment, Secure Boot does
   not enforce our signatures** — firmware will refuse the MOK-signed
   GRUB or fall back depending on settings. Enrollment is a one-time
   physical-presence step; there is no way around it by design.
2. **GRUB GPG chain**: GRUB is built with the FlairCon signing public
   key embedded and `check_signatures=enforce`. `grub.cfg`, kernel
   and initramfs each carry a detached GPG signature; tampered or
   unsigned boot files are refused even without Secure Boot.
3. **Rootfs integrity**: not yet dm-verity (documented next step).
   The ext4 root is writable for accounts/saves; a determined attacker
   with disk access can modify userland files. Boot files cannot be
   modified without breaking signatures above.
4. **OS hardening**: root locked, acct.json PINs
   salted-hashed, .airp SHA-256 shown/verified before launch, safe
   extraction (traversal/symlink refused).

## Keys

Private keys live outside image/repo in `keys/` (600 perms):
`flaircon-mok.key`, `flaircon-grub-signing.key`, `ADMIN-PASSWORD.txt`.
DO NOT SHARE, do not commit. Losing them means re-keying + re-enrolling.

## Build

`build-image.sh` (x86_64) / `build-image-arm64.sh` (ARM64), staged
inputs under `~/workspace/your_files/flaircon-os/{x86,arm64}-build/`
(EmberKen release assets hash-verified, Rust init + uutils, shell,
games .airp, runtime libs), keys in `../keys`. EmberKen x86_64 from
release `ember-6.12.121-0353618`; modules trimmed to console subset,
debug-stripped and gzipped (full tarball is 1.6GB unstripped).

## Tested / untested

Tested in QEMU (BIOS GRUB, virtio disk/GPU, 1GB + 2GB): GRUB menu,
signed boot files accepted, EmberKen boot, root mount, Rust init
(memory split + zram + bootloader-state on serial), shell home
screenshot. Untested: bare-metal hardware, Secure Boot with enrolled
MOK on real firmware, GPU acceleration (software rendering in QEMU),
WiFi, physical controllers.

## Owner unlock / relock

Locked is the shipped default, but it is your hardware: the owner can
unlock, no OpenFiddles permission or server involved. Admin menu
(press D at boot) -> password -> "Unlock bootloader" -> read the
warning -> confirm. Unlocking sets `unlocked=1` in
`/boot/grub/grubenv`, disables GRUB signature enforcement, and every
boot menu then shows "WARNING: Bootloader unlocked - verified boot
OFF"; the OS records state in `/etc/flaircon/bootloader-state`.
Anyone with physical access can then modify the system — support is
on whoever unlocked it ("depends on whoever next wants to deal with
it"). Relock from the same admin menu: signature checks are enforced
again (restore signed boot files first if you modified them, or boot
will refuse them). Honest caveat: grubenv is an unsigned state file,
so someone with offline disk access could flip it without the
password; the password gate protects the on-device path, and the
unlocked warning makes the state visible at every boot.

## Memory split (Xbox-style, small-RAM first)

Dedicated budgets via cgroup v2, computed at boot from total RAM
(`/etc/flaircon/memory-budget`, tier in `/etc/flaircon/ram-tier`):

| Tier | System+shell reserve | Foreground game | Background apps |
|---|---|---|---|
| 1GB | 192MB floor (20%) | ~65% | ~15%, killed first |
| 2GB (Magic Board) | ~400MB (20%) | ~1.3GB (65%) | ~300MB (15%) |
| 4GB+ | 20%, capped 1GB | 65% | 15% |

System is never starved; background apps are suspended/killed before
the game or shell. Games launched via `flaircon-game-run` run in the
game cgroup; a game exceeding its budget is OOM-killed inside its
cgroup, not the whole system. Swap is last resort only: zram (50% of
RAM, cap 1GB), `vm.swappiness=10` — game memory stays resident, swap
engages only under real pressure, never routine paging.

## Performance on little hardware

Rust PID1 + uutils, no init system overhead; direct KMS shell (no
compositor),
Luanti seeded low (view range 60, shaders/waving/clouds off).
RAM tiers scale art cache/animation expectations: 1GB = low-memory
mode, 2GB = standard, 4GB+ = full. Shell is a single 14MB Rust
binary with software rendering — no GPU required.

## ARM64 (aarch64) image

Native ARM64 build: EmberKen arm64 kernel, Rust userland
(flaircon-init PID1 in `flaircon-init/`, uutils coreutils), shell +
Ember games + Luanti as aarch64 .airp, GRUB arm64-efi Flybuc with
press-D admin menu, owner unlock, GPG-signed boot files, MOK-signed
BOOTAA64.EFI (no shim; enroll cert for Secure Boot enforcement).
No Alpine anywhere in either image. Build: `build-image-arm64.sh`.
Vectras: aarch64, virt machine, UEFI, virtio-gpu/ramfb, raw HDD,
1GB min / 2GB recommended RAM. QEMU-proven shell home at 1GB and 2GB.
