#!/usr/bin/env bash
# Build FlairCon OS bootable GPT disk image.
# Secrets (MOK private key, GPG signing key, admin password) are read from
# $FLAIRCON_KEYS (default ../keys) and NEVER copied into the image or repo.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
OUTDIR=$(cd "$HERE/.." && pwd)
KEYS="${FLAIRCON_KEYS:-$OUTDIR/keys}"
FLAIRIUM="${FLAIRIUMOS_REPO:-$HOME/workspace/repos/FlairiumOS}"
SHELLDIR="${FLAIRCON_SHELL_DIR:-$HOME/workspace/your_files/magic-console-shell}"
WORK="$OUTDIR/build"
OUT="$OUTDIR/flaircon-os.img"
TOOLS="$FLAIRIUM/toolchain/disk"
export PATH="$TOOLS/usr/bin:$TOOLS/usr/sbin:$PATH"
export LD_LIBRARY_PATH="$TOOLS/usr/lib/x86_64-linux-gnu:$TOOLS/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
KVER=6.12.121-flarium-ember
KDIR="$FLAIRIUM/cache/emberken/ember-6.12.121-852019c"
[ -s "$KEYS/ADMIN-PASSWORD.txt" ] || { echo "missing admin password file in $KEYS" >&2; exit 1; }
[ -s "$KEYS/flaircon-grub-signing.pub" ] || { echo "missing grub signing pubkey" >&2; exit 1; }
rm -rf "$WORK"; mkdir -p "$WORK/root" "$WORK/initramfs" "$WORK/esp"
S="$WORK/root"

echo "== stage rootfs (Alpine small + cage) =="
cp -a --no-preserve=ownership "$FLAIRIUM/base/small-rootfs/." "$S/"
# Trim what a console shell does not need.
rm -rf "$S/usr/lib/qt6" "$S/usr/lib/python3.12" "$S/usr/bin/python3"* \
       "$S/usr/lib/libQt6"* "$S/usr/lib/libgtk-3"* "$S/usr/share/plymouth" \
       "$S/usr/sbin/plymouthd" "$S/var/cache/apk"/* "$S/tmp"/* 2>/dev/null || true
mkdir -p "$S/boot/grub" "$S/opt/flaircon/bin" "$S/opt/flaircon/lib" "$S/opt/flaircon/airp" \
         "$S/home/flaircon/.config/flaircon" "$S/etc/flaircon"

echo "== kernel + modules (EmberKen $KVER) =="
install -m 0644 "$KDIR/vmlinuz-$KVER" "$S/boot/vmlinuz-ember"
tar xzf "$KDIR/modules-$KVER.tar.gz" -C "$S"
# Host depmod lacks zlib (modules are .ko.gz); use Alpine kmod via musl loader.
ALP="$FLAIRIUM/base/small-rootfs"
depmod_alpine() { LD_LIBRARY_PATH="$ALP/usr/lib:$ALP/lib" "$ALP/lib/ld-musl-x86_64.so.1" "$ALP/sbin/depmod" "$@"; }
modprobe_alpine() { LD_LIBRARY_PATH="$ALP/usr/lib:$ALP/lib" "$ALP/lib/ld-musl-x86_64.so.1" "$ALP/sbin/modprobe" "$@"; }
depmod_alpine -b "$S" "$KVER"

echo "== shell + games + glibc bundle =="
KMSBIN="$HOME/workspace/your_files/flaircon-os/shell-kms-src/target/release/magic-console-shell"
if [ -x "$KMSBIN" ]; then install -m 0755 "$KMSBIN" "$S/opt/flaircon/bin/magic-console-shell"; echo "shell: linuxkms build"; else install -m 0755 "$SHELLDIR/target/release/magic-console-shell" "$S/opt/flaircon/bin/magic-console-shell"; echo "shell: winit build"; fi
# KMS input libs (glibc) from local Ubuntu prefix
for lib in libinput.so.10 libevdev.so.2 libmtdev.so.1 libwacom.so.9 libudev.so.1 libxkbcommon.so.0 libgudev-1.0.so.0 libglib-2.0.so.0 libgobject-2.0.so.0 libgio-2.0.so.0 libgmodule-2.0.so.0 libffi.so.8 libpcre2-8.so.0 libmount.so.1 libblkid.so.1 libselinux.so.1 libcap.so.2; do
  cand="$HOME/workspace/your_files/flaircon-os/tools/kmslibs/usr/lib/x86_64-linux-gnu/$lib"
  [ -e "$cand" ] && cp -L "$cand" "$S/opt/flaircon/lib/$lib" || true
done
cp -a "$SHELLDIR/airp/." "$S/opt/flaircon/airp/"
# glibc runtime bundle for Slint binaries built on Ubuntu
for lib in ld-linux-x86-64.so.2 libc.so.6 libm.so.6 libgcc_s.so.1 libfontconfig.so.1 \
           libfreetype.so.6 libexpat.so.1 libz.so.1 libbz2.so.1.0 libpng16.so.16 \
           libbrotlidec.so.1 libbrotlicommon.so.1; do
  for cand in /lib/x86_64-linux-gnu/$lib /lib64/$lib; do
    if [ -e "$cand" ]; then cp -L "$cand" "$S/opt/flaircon/lib/$lib"; break; fi
  done
done
chmod 755 "$S/opt/flaircon" "$S/opt/flaircon/bin" "$S/opt/flaircon/lib" "$S/opt/flaircon/airp"
chmod 755 "$S/opt/flaircon/lib/"* "$S/opt/flaircon/bin/"*
cat > "$S/usr/local/bin/flaircon-shell" <<'EOS'
#!/bin/sh
export FLAIRCON_AIRP_DIR=/opt/flaircon/airp
export FLAIRCON_ACCT="$HOME/.config/flaircon/acct.json"
export FONTCONFIG_PATH=/etc/fonts
exec /opt/flaircon/lib/ld-linux-x86-64.so.2 --library-path /opt/flaircon/lib \
  /opt/flaircon/bin/magic-console-shell "$@"
EOS
chmod 755 "$S/usr/local/bin/flaircon-shell"
# acct.json seed: Guest only
install -m 0644 "$SHELLDIR/acct.sample.json" "$S/home/flaircon/.config/flaircon/acct.json" 2>/dev/null || \
  printf '{"version":1,"accounts":[{"id":"guest","username":"Guest","avatar_color":"#87CEFA","pin_hash":null,"salt":null,"created_at":0,"last_played":0}],"active_account":"guest"}\n' \
  > "$S/home/flaircon/.config/flaircon/acct.json"

if [ -x "$FLAIRIUM/base/kde-rootfs/usr/bin/Xwayland" ]; then
  install -m 0755 "$FLAIRIUM/base/kde-rootfs/usr/bin/Xwayland" "$S/usr/bin/Xwayland"
  for lib in libXfont2.so.2 libxcvt.so.0 libxshmfence.so.1 libepoxy.so.0 libgbm.so.1 libmd.so.0 libtirpc-nokrb.so.3 libXau.so.6 libfontenc.so.1; do
    [ -e "$S/usr/lib/$lib" ] || cp -L "$FLAIRIUM/base/kde-rootfs/usr/lib/$lib" "$S/usr/lib/$lib" 2>/dev/null || true
  done
fi
echo "== users + hardening =="
grep -q '^flaircon:' "$S/etc/passwd" || echo 'flaircon:x:1000:1000:FlairCon Player:/home/flaircon:/bin/sh' >> "$S/etc/passwd"
grep -q '^flaircon:' "$S/etc/group" || echo 'flaircon:x:1000:' >> "$S/etc/group"
for g in video input seat audio; do
  grep -q "^$g:" "$S/etc/group" && sed -i "s/^$g:\([^:]*\):\([0-9]*\):.*/$g:\1:\2:flaircon/" "$S/etc/group" || echo "$g:x:10${#g}:flaircon" >> "$S/etc/group"
done
# root locked, flaircon no password login (console session only)
printf 'root:!:0:0:99999:7:::\nflaircon:!:0:0:99999:7:::\n' > "$S/etc/shadow"; chmod 600 "$S/etc/shadow"
printf 'flaircon-os\n' > "$S/etc/hostname"
cat > "$S/etc/fstab" <<'EOF'
LABEL=flaircon / ext4 rw,relatime 0 1
proc /proc proc defaults 0 0
sysfs /sys sysfs defaults 0 0
devpts /dev/pts devpts defaults 0 0
tmpfs /dev/shm tmpfs mode=1777 0 0
tmpfs /tmp tmpfs mode=1777 0 0
tmpfs /run tmpfs mode=755 0 0
EOF
# OpenRC services
for svc in devfs dmesg udev udev-trigger modules sysctl hostname bootmisc syslog; do
  [ -e "$S/etc/init.d/$svc" ] && ln -sf /etc/init.d/$svc "$S/etc/runlevels/sysinit/$svc" 2>/dev/null || true
done
mkdir -p "$S/etc/runlevels/sysinit" "$S/etc/runlevels/boot" "$S/etc/runlevels/default" "$S/etc/runlevels/shutdown"
for svc in devfs dmesg udev udev-trigger modules sysctl hostname bootmisc syslog; do
  [ -e "$S/etc/init.d/$svc" ] && ln -sf /etc/init.d/$svc "$S/etc/runlevels/sysinit/$svc" || true
done
for svc in dbus seatd elogind dhcpcd networkmanager; do
  [ -e "$S/etc/init.d/$svc" ] && ln -sf /etc/init.d/$svc "$S/etc/runlevels/default/$svc" || true
done
for svc in killprocs savecache; do
  [ -e "$S/etc/init.d/$svc" ] && ln -sf /etc/init.d/$svc "$S/etc/runlevels/shutdown/$svc" || true
done
# tty1 = console session, other ttys locked down (no getty)
cat > "$S/usr/local/bin/flaircon-memsetup" <<'EOS'
#!/bin/sh
# Xbox-style memory split, scaled for small RAM (1-2GB) up.
# System+shell reserve: 20% (floor 192MB, cap 1GB) - never starved.
# Foreground game: 65% dedicated. Background apps: 15% (killed first).
TOTAL_KB=$(awk '/MemTotal/{print $2}' /proc/meminfo)
SYS=$((TOTAL_KB/5)); [ "$SYS" -lt 196608 ] && SYS=196608; [ "$SYS" -gt 1048576 ] && SYS=1048576
GAME=$((TOTAL_KB*65/100)); BG=$((TOTAL_KB*15/100))
mkdir -p /etc/flaircon
printf 'total_kb=%s\nsystem_kb=%s\ngame_kb=%s\nbackground_kb=%s\n' "$TOTAL_KB" "$SYS" "$GAME" "$BG" > /etc/flaircon/memory-budget
# cgroup v2 budgets (best effort)
if [ -d /sys/fs/cgroup ]; then
  echo +memory > /sys/fs/cgroup/cgroup.subtree_control 2>/dev/null
  for g in system game background; do mkdir -p /sys/fs/cgroup/flaircon-$g 2>/dev/null; done
  echo $((SYS*1024)) > /sys/fs/cgroup/flaircon-system/memory.max 2>/dev/null
  echo $((GAME*1024)) > /sys/fs/cgroup/flaircon-game/memory.max 2>/dev/null
  echo $((BG*1024)) > /sys/fs/cgroup/flaircon-background/memory.max 2>/dev/null
  echo 200 > /sys/fs/cgroup/flaircon-background/memory.oom.group 2>/dev/null
fi
# Swap only when RAM is not enough: zram, low swappiness, pressure-only.
echo 10 > /proc/sys/vm/swappiness 2>/dev/null
echo 100 > /proc/sys/vm/vfs_cache_pressure 2>/dev/null
if modprobe zram 2>/dev/null || [ -b /dev/zram0 ]; then
  Z=$((TOTAL_KB/2)); [ "$Z" -gt 1048576 ] && Z=1048576
  echo $((Z*1024)) > /sys/block/zram0/disksize 2>/dev/null
  mkswap /dev/zram0 >/dev/null 2>&1 && swapon -p 100 /dev/zram0 2>/dev/null
fi
# Performance: governor + flash IO scheduler + RAM tier
for c in /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor; do echo performance > "$c" 2>/dev/null || echo schedutil > "$c" 2>/dev/null; done
for q in /sys/block/*/queue/scheduler; do echo mq-deadline > "$q" 2>/dev/null || echo none > "$q" 2>/dev/null; done
if [ "$TOTAL_KB" -le 1258291 ]; then TIER=1gb; elif [ "$TOTAL_KB" -le 2621440 ]; then TIER=2gb; else TIER=4gb-plus; fi
echo "$TIER" > /etc/flaircon/ram-tier
echo "FLAIRCON: memory total=${TOTAL_KB}KB system=${SYS}KB game=${GAME}KB bg=${BG}KB zram=swap-last-resort" > /dev/ttyS0
EOS
chmod 755 "$S/usr/local/bin/flaircon-memsetup"
cat > "$S/usr/local/bin/flaircon-game-run" <<'EOS'
#!/bin/sh
# Run a game in the dedicated game cgroup budget.
echo $$ > /sys/fs/cgroup/flaircon-game/cgroup.procs 2>/dev/null
exec "$@"
EOS
chmod 755 "$S/usr/local/bin/flaircon-game-run"
cat > "$S/usr/local/bin/flaircon-session" <<'EOS'
#!/bin/sh
mkdir -p /run/user/1000 /home/flaircon/.config/flaircon /home/flaircon/.cache
chown -R flaircon:flaircon /run/user/1000 /home/flaircon 2>/dev/null
chmod 700 /run/user/1000
mkdir -p /etc/flaircon
if grep -q "^unlocked=1" /boot/grub/grubenv 2>/dev/null; then echo unlocked > /etc/flaircon/bootloader-state; else echo locked > /etc/flaircon/bootloader-state; fi
/usr/local/bin/flaircon-memsetup
echo "FLAIRCON: session starting, bootloader $(cat /etc/flaircon/bootloader-state)" > /dev/ttyS0
while true; do
  su flaircon -c '
    export XDG_RUNTIME_DIR=/run/user/1000 HOME=/home/flaircon
    export LIBSEAT_BACKEND=seatd WLR_RENDERER=pixman WLR_BACKENDS=drm,libinput WINIT_UNIX_BACKEND=wayland XDG_SESSION_TYPE=wayland
    exec /usr/local/bin/flaircon-shell' >/tmp/flaircon-shell.log 2>&1
  echo "FLAIRCON: shell exited rc=$?, log:" > /dev/ttyS0
  cat /tmp/flaircon-shell.log > /dev/ttyS0 2>/dev/null
  sleep 5
done
EOS
chmod 755 "$S/usr/local/bin/flaircon-session"
cat > "$S/etc/inittab" <<'EOF'
::sysinit:/sbin/openrc sysinit
::sysinit:/sbin/openrc boot
::wait:/sbin/openrc default
tty1::respawn:/usr/local/bin/flaircon-session
ttyS0::respawn:/sbin/getty -L 115200 ttyS0 vt100
::ctrlaltdel:/sbin/reboot
::shutdown:/sbin/openrc shutdown
EOF

mkdir -p "$S/home/flaircon/.minetest"
cat > "$S/home/flaircon/.minetest/minetest.conf" <<'EOF'
# FlairCon small-hardware defaults: smooth over pretty
viewing_range = 60
enable_shaders = false
enable_waving_water = false
enable_waving_leaves = false
enable_waving_plants = false
smooth_lighting = false
enable_3d_clouds = false
fps_max = 60
video_driver = opengl
EOF
echo "== initramfs =="
I="$WORK/initramfs"
mkdir -p "$I/bin" "$I/sbin" "$I/lib/modules/$KVER" "$I/proc" "$I/sys" "$I/dev" "$I/newroot"
install -m 0755 "$FLAIRIUM/cache/busybox" "$I/bin/busybox"
for a in sh mount umount switch_root cat ls sleep cut tr head grep insmod modprobe mkdir chmod sed mknod uname chroot pgrep losetup blkid; do
  ln -sf /bin/busybox "$I/bin/$a"
done
ln -sf /bin/busybox "$I/sbin/modprobe"; ln -sf /bin/busybox "$I/sbin/switch_root"
modules="ext4 virtio_blk virtio_pci virtio_pci_legacy_dev virtio_pci_modern_dev ahci ata_piix sd_mod nvme usb-storage uas xhci-hcd ehci-pci ohci-pci uhci-hcd drm drm_kms_helper simpledrm bochs virtio-gpu evdev hid usbhid"
for m in $modules; do
  for f in $(modprobe_alpine -S "$KVER" -d "$S" --show-depends "$m" 2>/dev/null | awk '/^insmod / {print $2}'); do
    rel=${f#"$S"}; dest="$I$rel"; dest=${dest%.gz}
    [ -e "$dest" ] && continue
    mkdir -p "$(dirname "$dest")"
    case "$f" in *.gz) gunzip -c "$f" > "$dest";; *) cp "$f" "$dest";; esac
  done
done
depmod_alpine -b "$I" "$KVER"
install -m 0755 "$HERE/init" "$I/init"
python3 "$FLAIRIUM/scripts/mkcpio.py" "$I" | gzip -9 > "$S/boot/flaircon-initramfs.gz"
echo "initramfs $(du -h "$S/boot/flaircon-initramfs.gz" | cut -f1)"

echo "== GRUB locked config + signatures =="
PW=$(cat "$KEYS/ADMIN-PASSWORD.txt")
HASH=$(printf '%s\n%s\n' "$PW" "$PW" | grub-mkpasswd-pbkdf2 2>/dev/null | sed -n 's/.*grub\.pbkdf2\./grub.pbkdf2./p' | tr -d '\n')
[ -n "$HASH" ] || { echo "pbkdf2 hash failed" >&2; exit 1; }
cat > "$S/boot/grub/grub.cfg" <<EOF
# Flybuc for FlairCon (GNU GRUB, GPLv3) — locked bootloader.
# Normal boot is unrestricted; editing entries / GRUB shell / admin menu
# require the admin password (PBKDF2 hash only, no plaintext on disk).
set timeout=3
set default=0
set superusers="admin"
password_pbkdf2 admin $HASH
# Unlock state lives in grubenv (set only from password admin menu).
load_env -f (\$root)/boot/grub/grubenv
if [ "\$unlocked" = "1" ]; then
    set check_signatures=no
else
    set check_signatures=enforce
fi
export check_signatures
insmod all_video
insmod gfxterm
set gfxmode=auto
set gfxpayload=keep
terminal_output gfxterm console serial
terminal_input console serial

if [ "\$unlocked" = "1" ]; then
    menuentry "WARNING: Bootloader unlocked - verified boot OFF" --unrestricted {
        echo "Bootloader is UNLOCKED. Anyone with physical access can modify this system."
        echo "Relock from the Admin menu (press D) when done. Support is on whoever unlocked it."
        sleep 5
    }
fi

menuentry "FlairCon" --unrestricted {
    linux /boot/vmlinuz-ember flaircon.root=auto quiet console=tty0 console=ttyS0,115200 rw
    initrd /boot/flaircon-initramfs.gz
}

submenu "Admin menu (press D, password required)" --hotkey d --users admin {
    menuentry "FlairCon verbose boot" --users admin {
        linux /boot/vmlinuz-ember flaircon.root=auto console=tty0 console=ttyS0,115200 rw
        initrd /boot/flaircon-initramfs.gz
    }
    menuentry "FlairCon recovery (root shell)" --users admin {
        linux /boot/vmlinuz-ember flaircon.root=auto flaircon.recovery=1 console=tty0 console=ttyS0,115200 rw
        initrd /boot/flaircon-initramfs.gz
    }
    submenu "Unlock bootloader (owner option)" --users admin {
        menuentry "WARNING: unlocking disables verified boot" --users admin {
            echo "Unlocking lets anyone with physical access modify the system."
            echo "No OpenFiddles permission needed - it is your hardware."
            echo "Warranty/support is on whoever unlocks it. Relock anytime here."
            sleep 8
        }
        menuentry "I understand - UNLOCK bootloader" --users admin {
            set unlocked=1
            save_env -f (\$root)/boot/grub/grubenv unlocked
            echo "Bootloader unlocked. Rebooting..."
            sleep 2
            reboot
        }
    }
    menuentry "Relock bootloader" --users admin {
        set unlocked=0
        save_env -f (\$root)/boot/grub/grubenv unlocked
        echo "Bootloader relocked (signature checks enforced). Rebooting..."
        sleep 2
        reboot
    }
    menuentry "UEFI firmware settings" --users admin {
        fwsetup
    }
    menuentry "Reboot" --users admin { reboot }
    menuentry "Power off" --users admin { halt }
}
EOF
# MOK-sign kernel EFI stub for Secure Boot chain (shim -> grub -> kernel)
if [ -n "${SBSIGN:-}" ] && [ -x "${SBSIGN:-}" ]; then
  "$SBSIGN" --key "$KEYS/flaircon-mok.key" --cert "$KEYS/flaircon-mok.pem"     --output "$S/boot/vmlinuz-ember.signed" "$S/boot/vmlinuz-ember"     && mv "$S/boot/vmlinuz-ember.signed" "$S/boot/vmlinuz-ember" && echo "kernel MOK-signed"
fi
grub-editenv "$S/boot/grub/grubenv" create
grub-editenv "$S/boot/grub/grubenv" set unlocked=0
# GPG-sign boot files (GRUB check_signatures=enforce verifies .sig)
export GNUPGHOME="$KEYS/gnupg"
for f in "$S/boot/vmlinuz-ember" "$S/boot/flaircon-initramfs.gz" "$S/boot/grub/grub.cfg"; do
  gpg --batch --yes --pinentry-mode loopback --passphrase "" \
      --detach-sign --output "$f.sig" "$f"
done
# Public certs on root + ESP (never private keys)
mkdir -p "$S/boot/flybuc"
install -m 0644 "$KEYS/flaircon-mok.cer" "$S/boot/flybuc/flaircon-mok.cer"
install -m 0644 "$KEYS/flaircon-mok.pem" "$S/boot/flybuc/flaircon-mok.pem"
install -m 0644 "$KEYS/flaircon-grub-signing.pub" "$S/boot/flybuc/flaircon-grub-signing.pub"
cat > "$S/boot/flybuc/README.txt" <<'EOF'
Flybuc for FlairCon is based on GNU GRUB (GPLv3). Boot files are
GPG-signed; GRUB check_signatures=enforce refuses unsigned/tampered
kernel, initramfs and grub.cfg. EFI binaries are signed with the
FlairCon MOK; enroll flaircon-mok.cer via MokManager/firmware for
Secure Boot enforcement. Without enrollment Secure Boot does not
enforce anything — see README in the FlairCon repo os/ directory.
EOF

echo "== ext4 root =="
need_kb=$(du -sk "$S" | cut -f1)
need_bytes=$((need_kb * 1024 * 106 / 100 + 256 * 1024 * 1024))
ROOTFS_IMG="$WORK/root.ext4"; rm -f "$ROOTFS_IMG"; truncate -s "$need_bytes" "$ROOTFS_IMG"
find "$S" -xdev -type f -exec chmod u+r {} + 2>/dev/null || true
unshare -r mke2fs -q -F -t ext4 -L flaircon -m 0 -d "$S" "$ROOTFS_IMG"
e2fsck -fn "$ROOTFS_IMG" >/dev/null 2>&1 || { echo "e2fsck errors" >&2; exit 1; }
echo "rootfs staged $(du -sh "$S" | cut -f1), ext4 $((need_bytes/1048576)) MiB"

echo "== GPT image + ESP + GRUB EFI/BIOS =="
rm -f "$OUT"
layout=$(python3 "$FLAIRIUM/scripts/mkgpt.py" --image "$OUT" --root-bytes "$(stat -c%s "$ROOTFS_IMG")")
eval "$layout"
dd if="$ROOTFS_IMG" of="$OUT" bs=512 seek="$root_lba" conv=notrunc status=none
rm -f "$ROOTFS_IMG"
cat > "$WORK/grub-early.cfg" <<'EOF'
serial --unit=0 --speed=115200
terminal_input console serial
terminal_output console serial
search --no-floppy --label --set=root flaircon
load_env -f ($root)/boot/grub/grubenv
if [ "$unlocked" = "1" ]; then
    set check_signatures=no
else
    set check_signatures=enforce
fi
export check_signatures
configfile ($root)/boot/grub/grub.cfg
EOF
MODULES="part_gpt ext2 fat search search_label configfile normal linux echo test sleep boot minicmd serial terminal all_video video gfxterm font png pgp gcry_rsa gcry_sha256 gcry_sha512 password password_pbkdf2 keystatus hashsum loadenv reboot halt"
grub-mkimage -O x86_64-efi -o "$WORK/grubx64.efi" -c "$WORK/grub-early.cfg" \
  -d "$TOOLS/usr/lib/grub/x86_64-efi" -p /boot/grub --pubkey "$KEYS/flaircon-grub-signing.pub" $MODULES efi_gop efi_uga
grub-mkimage -O i386-pc -o "$WORK/core.img" -c "$WORK/grub-early.cfg" \
  -d "$TOOLS/usr/lib/grub/i386-pc" -p /boot/grub --pubkey "$KEYS/flaircon-grub-signing.pub" $MODULES biosdisk vga
# Sign EFI + kernel with MOK if sbsign available
SBSIGN="${SBSIGN:-$(command -v sbsign || true)}"
if [ -n "$SBSIGN" ] && [ -x "$SBSIGN" ]; then
  "$SBSIGN" --key "$KEYS/flaircon-mok.key" --cert "$KEYS/flaircon-mok.pem" \
    --output "$WORK/grubx64.efi.signed" "$WORK/grubx64.efi" && mv "$WORK/grubx64.efi.signed" "$WORK/grubx64.efi"
  echo "grubx64.efi MOK-signed"
else
  echo "WARNING: sbsign unavailable, EFI binary unsigned (GPG chain still enforced by GRUB)"
fi
# ESP
MTOOLS_SKIP_CHECK=1; export MTOOLS_SKIP_CHECK
mkfs.vfat --offset "$esp_lba" -F 32 -n FLAIRCON "$OUT" >/dev/null
ESP="$OUT@@$((esp_lba * 512))"
mmd -i "$ESP" ::/EFI ::/EFI/BOOT ::/EFI/FLYBUC
if [ -n "${FLAIRCON_SHIM:-}" ] && [ -s "$FLAIRCON_SHIM" ]; then
  mcopy -i "$ESP" "$FLAIRCON_SHIM" ::/EFI/BOOT/BOOTX64.EFI
  mcopy -i "$ESP" "$WORK/grubx64.efi" ::/EFI/BOOT/grubx64.efi
  [ -n "${FLAIRCON_MM:-}" ] && [ -s "$FLAIRCON_MM" ] && mcopy -i "$ESP" "$FLAIRCON_MM" ::/EFI/BOOT/mmx64.efi
  echo "ESP: shim -> signed grubx64.efi (+MokManager)"
else
  mcopy -i "$ESP" "$WORK/grubx64.efi" ::/EFI/BOOT/BOOTX64.EFI
  echo "ESP: grubx64.efi as BOOTX64.EFI (no shim)"
fi
mcopy -i "$ESP" "$WORK/grubx64.efi" ::/EFI/FLYBUC/FLYBUC.EFI
mcopy -i "$ESP" "$KEYS/flaircon-mok.cer" ::/EFI/FLYBUC/flaircon-mok.cer
mcopy -i "$ESP" "$S/boot/vmlinuz-ember" ::/EFI/FLYBUC/vmlinuz-ember
mcopy -i "$ESP" "$S/boot/flaircon-initramfs.gz" ::/EFI/FLYBUC/flaircon-initramfs.gz
# BIOS boot
python3 - "$WORK/core.img" "$bios_lba" <<'PY'
import struct,sys
p,lba=sys.argv[1],int(sys.argv[2])
with open(p,"r+b") as f: f.seek(0x1f4); f.write(struct.pack("<Q",lba+1))
PY
dd if="$TOOLS/usr/lib/grub/i386-pc/boot.img" of="$OUT" bs=440 count=1 conv=notrunc status=none
dd if="$WORK/core.img" of="$OUT" bs=512 seek="$bios_lba" conv=notrunc status=none
python3 - "$OUT" "$bios_lba" <<'PY'
import struct,sys
p,lba=sys.argv[1],int(sys.argv[2])
with open(p,"r+b") as f: f.seek(0x5c); f.write(struct.pack("<I",lba))
PY
echo "IMAGE $OUT $(stat -c%s "$OUT") bytes"
sha256sum "$OUT" | tee "$OUTDIR/SHA256SUMS"
