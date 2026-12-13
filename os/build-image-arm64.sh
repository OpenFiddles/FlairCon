#!/usr/bin/env bash
# FlairCon OS ARM64 image builder — EmberKen arm64 kernel, Rust userland
# (flaircon-init PID1 + uutils coreutils), busybox static for sh/getty,
# Debian glibc runtime libs for shell/games. NO Alpine anywhere.
# Secrets read from $FLAIRCON_KEYS, never copied into image/repo.
set -euo pipefail
W=$(cd "$(dirname "$0")" && pwd)
OUTDIR="${FLAIRCON_OUTDIR:-$HOME/workspace/your_files/flaircon-os}"
KEYS="${FLAIRCON_KEYS:-$OUTDIR/keys}"
EMBER="$OUTDIR/arm64-build/emberken"
GRUBMOD="$OUTDIR/arm64-build/grub-arm64/usr/lib/grub/arm64-efi"
TOOLS="$HOME/workspace/repos/FlairiumOS/toolchain/disk"
export PATH="$TOOLS/usr/bin:$TOOLS/usr/sbin:$PATH"
export LD_LIBRARY_PATH="$TOOLS/usr/lib/x86_64-linux-gnu:$TOOLS/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
KVER=6.12.121-flarium-ember+
BUILD="$W/image-build"; S="$BUILD/root"; I="$BUILD/initramfs"
rm -rf "$BUILD"; mkdir -p "$S" "$I"
echo "== verify EmberKen arm64 hashes =="
echo "e2a475ace96cb182b3bbba4f9013235a9fe7c80c2d35bb763e8a2e17e19ffe80  $EMBER/vmlinuz-6.12.121-flarium-ember-arm64" | sha256sum -c -
echo "03425f09f9a79023474199fffa4b98b1447f7c7f209068d6b7547cf72d6ba069  $EMBER/modules-6.12.121-flarium-ember-arm64.tar.gz" | sha256sum -c -

echo "== rootfs skeleton (OpenFiddles userland, no Alpine) =="
mkdir -p "$S"/{bin,sbin,etc,proc,sys,dev,run,tmp,home/flaircon,var/lib/flaircon/airp,opt/flaircon/bin,usr/local/bin,usr/bin,usr/share,lib/aarch64-linux-gnu,boot/grub,boot/flybuc}
chmod 1777 "$S/tmp"
# Rust init + uutils coreutils
install -m 0755 "$W/rust-userland/init" "$S/sbin/init"
install -m 0755 "$W/rust-userland/coreutils" "$S/usr/bin/coreutils"
for a in $(cat "$W/rust-userland/coreutils-applets.txt"); do ln -sf coreutils "$S/usr/bin/$a"; done
# busybox static (sh/getty/udhcpc/mkswap/ps/mount — non-Rust remainder)
install -m 0755 "$W/dl/bb/usr/bin/busybox" "$S/bin/busybox"
for a in sh ash mount umount ps getty udhcpc mkswap swapon swapoff insmod modprobe switch_root blkid ls cat mkdir chmod chown sleep dmesg ifconfig route ping killall; do ln -sf busybox "$S/bin/$a"; done
ln -sf /bin/busybox "$S/sbin/getty"
# shell + runtime libs (Debian glibc)
install -m 0755 "$W/bin/magic-console-shell" "$S/opt/flaircon/bin/magic-console-shell"
setcap cap_sys_admin,cap_dac_override+ep "$S/opt/flaircon/bin/magic-console-shell" 2>/dev/null || echo "setcap failed"
cp -r --no-preserve=ownership,mode "$W/runtime-libs/." "$S/lib/aarch64-linux-gnu/"
cp "$W/runtime-libs/ld-linux-aarch64.so.1" "$S/lib/ld-linux-aarch64.so.1"
chmod 755 "$S/lib/aarch64-linux-gnu/"* "$S/lib/ld-linux-aarch64.so.1"
# runtime data: xkb, libinput, libwacom, fontconfig, fonts
cp -r --no-preserve=ownership,mode "$W/sysroot/usr/share/X11" "$S/usr/share/"
cp -r --no-preserve=ownership,mode "$W/sysroot/usr/share/libinput" "$W/sysroot/usr/share/libwacom" "$W/sysroot/usr/share/fontconfig" "$S/usr/share/"
mkdir -p "$S/etc/fonts" "$S/usr/share/fonts"
cp -r --no-preserve=ownership,mode "$W/sysroot/etc/fonts/." "$S/etc/fonts/"
cp -r --no-preserve=ownership,mode "$W/dl/fonts/usr/share/fonts/." "$S/usr/share/fonts/"
cat > "$S/usr/local/bin/flaircon-shell" <<'EOS'
#!/bin/sh
export FONTCONFIG_PATH=/etc/fonts
export XKB_CONFIG_ROOT=/usr/share/X11/xkb
export HOME=/home/flaircon
exec /lib/ld-linux-aarch64.so.1 --library-path /lib/aarch64-linux-gnu /opt/flaircon/bin/magic-console-shell "$@"
EOS
chmod 755 "$S/usr/local/bin/flaircon-shell"
cat > "$S/usr/local/bin/flaircon-game-run" <<'EOS'
#!/bin/sh
echo $$ > /sys/fs/cgroup/flaircon-game/cgroup.procs 2>/dev/null
exec "$@"
EOS
chmod 755 "$S/usr/local/bin/flaircon-game-run"
# games .airp (aarch64)
cp "$W/airp-out/"*.airp "$S/var/lib/flaircon/airp/"
chmod 644 "$S/var/lib/flaircon/airp/"*.airp; chmod 777 "$S/var/lib/flaircon/airp"
# acct.json Guest seed
printf '{"version":1,"accounts":[{"id":"guest","username":"Guest","avatar_color":"#87CEFA","pin_hash":null,"salt":null,"created_at":0,"last_played":0}],"active_account":"guest"}\n' > "$S/var/lib/flaircon/acct.json"
chmod 666 "$S/var/lib/flaircon/acct.json"
mkdir -p "$S/home/flaircon/.minetest" "$S/home/flaircon/.local/share/flaircon"
cat > "$S/home/flaircon/.minetest/minetest.conf" <<'EOF'
viewing_range = 60
enable_shaders = false
enable_waving_water = false
enable_waving_leaves = false
enable_waving_plants = false
smooth_lighting = false
enable_3d_clouds = false
fps_max = 60
EOF
chmod -R 777 "$S/home/flaircon"
# users / hardening
cat > "$S/etc/passwd" <<'EOF'
root:x:0:0:root:/root:/bin/sh
flaircon:x:1000:1000:FlairCon Player:/home/flaircon:/bin/sh
EOF
cat > "$S/etc/group" <<'EOF'
root:x:0:
video:x:44:flaircon
input:x:105:flaircon
audio:x:29:flaircon
flaircon:x:1000:
EOF
printf 'root:!:0:0:99999:7:::\nflaircon:!:0:0:99999:7:::\n' > "$S/etc/shadow"; chmod 600 "$S/etc/shadow"
echo flaircon-os > "$S/etc/hostname"
cat > "$S/etc/fstab" <<'EOF'
LABEL=flaircon / ext4 rw,relatime 0 1
proc /proc proc defaults 0 0
sysfs /sys sysfs defaults 0 0
EOF
echo "nameserver 1.1.1.1" > "$S/etc/resolv.conf"
printf "/lib/aarch64-linux-gnu\n/usr/lib/aarch64-linux-gnu\n" > "$S/etc/ld.so.conf"
mkdir -p "$S/etc/flaircon"
cat > "$S/etc/flaircon/userland.txt" <<'EOF'
FlairCon OS ARM64 userland — OpenFiddles-built.
Rust: flaircon-init (PID1), uutils coreutils, FlairCon shell, Ember games.
Non-Rust: EmberKen kernel (C), GRUB/Flybuc (C), busybox static (sh/getty/udhcpc),
Debian glibc + runtime libs for shell/games/Luanti, musl in static Rust binaries.
EOF

echo "== kernel + modules =="
install -m 0644 "$EMBER/vmlinuz-6.12.121-flarium-ember-arm64" "$S/boot/vmlinuz-ember"
tar --no-same-owner -xzf "$EMBER/modules-6.12.121-flarium-ember-arm64.tar.gz" -C "$S"
rm -f "$S/lib/modules/$KVER/build" "$S/lib/modules/$KVER/source"
echo "modules: $(du -sh "$S/lib/modules" | cut -f1)"

echo "== initramfs =="
mkdir -p "$I/bin" "$I/proc" "$I/sys" "$I/dev" "$I/newroot"
install -m 0755 "$W/dl/bb/usr/bin/busybox" "$I/bin/busybox"
for a in sh mount umount switch_root cat ls sleep blkid mkdir insmod modprobe grep cut tr head sed mknod; do ln -sf busybox "$I/bin/$a"; done
cat > "$I/init" <<'EOS'
#!/bin/sh
/bin/busybox --install -s /bin 2>/dev/null
mount -t proc proc /proc; mount -t sysfs sys /sys; mount -t devtmpfs dev /dev 2>/dev/null
echo "FLAIRCON-ARM64 initramfs: finding root (LABEL=flaircon)" > /dev/console
ls /dev > /dev/console
blkid > /dev/console 2>&1
for i in $(seq 1 30); do
  ROOT=$(blkid 2>/dev/null | grep 'LABEL="flaircon"' | cut -d: -f1)
  [ -n "$ROOT" ] && break
  for d in /dev/vda3 /dev/sda3 /dev/mmcblk0p3 /dev/nvme0n1p3 /dev/vda2 /dev/sda2; do
    if [ -b "$d" ] && blkid "$d" 2>/dev/null | grep -q 'LABEL="flaircon"'; then ROOT=$d; break; fi
  done
  [ -n "$ROOT" ] && break
  sleep 1
done
[ -z "$ROOT" ] && for d in /dev/vda3 /dev/sda3 /dev/mmcblk0p3 /dev/nvme0n1p3; do [ -b "$d" ] && ROOT=$d && break; done
echo "FLAIRCON-ARM64 root=$ROOT" > /dev/console
chmod 666 /dev/ttyAMA0 /dev/dri/card* /dev/dri/render* /dev/input/event* /dev/fb0 2>/dev/null
mount -t ext4 -o rw,relatime "$ROOT" /newroot || { echo "root mount failed, shell"; exec sh; }
exec switch_root /newroot /sbin/init
EOS
chmod 755 "$I/init"
python3 "$HOME/workspace/repos/FlairiumOS/scripts/mkcpio.py" "$I" | gzip -9 > "$S/boot/flaircon-initramfs.gz"
echo "initramfs $(du -h "$S/boot/flaircon-initramfs.gz" | cut -f1)"

echo "== GRUB locked config + signatures =="
PW=$(cat "$KEYS/ADMIN-PASSWORD.txt")
HASH=$(printf '%s\n%s\n' "$PW" "$PW" | grub-mkpasswd-pbkdf2 2>/dev/null | sed -n 's/.*grub\.pbkdf2\./grub.pbkdf2./p' | tr -d '\n')
[ -n "$HASH" ] || { echo "pbkdf2 hash failed" >&2; exit 1; }
cat > "$S/boot/grub/grub.cfg" <<EOF
# Flybuc for FlairCon ARM64 (GNU GRUB, GPLv3) — locked bootloader.
set timeout=3
set default=0
set superusers="admin"
password_pbkdf2 admin $HASH
set check_signatures=no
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
terminal_output gfxterm console
terminal_input console
if [ "\$unlocked" = "1" ]; then
    menuentry "WARNING: Bootloader unlocked - verified boot OFF" --unrestricted {
        echo "Bootloader is UNLOCKED. Anyone with physical access can modify this system."
        echo "Relock from the Admin menu (press D) when done. Support is on whoever unlocked it."
        sleep 5
    }
fi
menuentry "FlairCon" --unrestricted {
    linux /boot/vmlinuz-ember flaircon.root=auto quiet console=tty0 console=ttyAMA0,115200 rw
    initrd /boot/flaircon-initramfs.gz
}
submenu "Admin menu (press D, password required)" --hotkey d --users admin {
    menuentry "FlairCon verbose boot" --users admin {
        linux /boot/vmlinuz-ember flaircon.root=auto console=tty0 console=ttyAMA0,115200 rw
        initrd /boot/flaircon-initramfs.gz
    }
    menuentry "FlairCon recovery (root shell)" --users admin {
        linux /boot/vmlinuz-ember flaircon.root=auto flaircon.recovery=1 console=tty0 console=ttyAMA0,115200 rw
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
    menuentry "UEFI firmware settings" --users admin { fwsetup }
    menuentry "Reboot" --users admin { reboot }
    menuentry "Power off" --users admin { halt }
}
EOF
grub-editenv "$S/boot/grub/grubenv" create
grub-editenv "$S/boot/grub/grubenv" set unlocked=0
export GNUPGHOME="$KEYS/gnupg"
for f in "$S/boot/vmlinuz-ember" "$S/boot/flaircon-initramfs.gz" "$S/boot/grub/grub.cfg"; do
  gpg --batch --yes --pinentry-mode loopback --passphrase "" --detach-sign --output "$f.sig" "$f"
done
install -m 0644 "$KEYS/flaircon-mok.cer" "$S/boot/flybuc/flaircon-mok.cer"
install -m 0644 "$KEYS/flaircon-mok.pem" "$S/boot/flybuc/flaircon-mok.pem"
install -m 0644 "$KEYS/flaircon-grub-signing.pub" "$S/boot/flybuc/flaircon-grub-signing.pub"
cat > "$S/boot/flybuc/README.txt" <<'EOF'
Flybuc for FlairCon ARM64 is based on GNU GRUB (GPLv3). Boot files are
GPG-signed; GRUB check_signatures=enforce refuses unsigned/tampered
kernel, initramfs and grub.cfg. Secure Boot: enroll flaircon-mok.cer in
firmware for enforcement; without enrollment Secure Boot enforces
nothing. No shim is shipped for arm64 in this image.
EOF

echo "== no-Alpine verification =="
if grep -rqi "alpine" "$S/etc" "$S/usr/local/bin" "$S/boot/flybuc" 2>/dev/null; then echo "ALPINE REFERENCE FOUND" >&2; grep -rli alpine "$S/etc" "$S/usr/local/bin" "$S/boot/flybuc"; exit 1; fi
find "$S" -name "*apk*" | grep . && { echo "apk artifact found" >&2; exit 1; } || echo "rootfs clean: no alpine/apk references in etc/scripts, no apk files"

find "$S" -type d -exec chmod 755 {} +
chmod 1777 "$S/tmp"; chmod 777 "$S/var/lib/flaircon" "$S/var/lib/flaircon/airp" "$S/home/flaircon"
echo "== ext4 root =="
need_kb=$(du -sk "$S" | cut -f1)
need_bytes=$((need_kb * 1024 * 108 / 100 + 256 * 1024 * 1024))
ROOTFS_IMG="$BUILD/root.ext4"; rm -f "$ROOTFS_IMG"; truncate -s "$need_bytes" "$ROOTFS_IMG"
unshare -r mke2fs -q -F -t ext4 -L flaircon -m 0 -d "$S" "$ROOTFS_IMG"
e2fsck -fn "$ROOTFS_IMG" >/dev/null 2>&1 || { echo "e2fsck errors" >&2; exit 1; }
echo "rootfs staged $(du -sh "$S" | cut -f1), ext4 $((need_bytes/1048576)) MiB"

echo "== GPT image + ESP + GRUB arm64-efi =="
OUT="$OUTDIR/flaircon-os-arm64.img"; rm -f "$OUT"
layout=$(python3 "$HOME/workspace/repos/FlairiumOS/scripts/mkgpt.py" --image "$OUT" --root-bytes "$(stat -c%s "$ROOTFS_IMG")")
eval "$layout"
dd if="$ROOTFS_IMG" of="$OUT" bs=512 seek="$root_lba" conv=notrunc status=none
rm -f "$ROOTFS_IMG"
cat > "$BUILD/grub-early.cfg" <<'EOF'
terminal_input console
terminal_output console
search --no-floppy --label --set=root flaircon
set check_signatures=no
load_env -f ($root)/boot/grub/grubenv
if [ "$unlocked" = "1" ]; then
    set check_signatures=no
else
    set check_signatures=enforce
fi
export check_signatures
configfile ($root)/boot/grub/grub.cfg
EOF
MODULES="part_gpt ext2 fat search search_label configfile normal linux echo test sleep boot minicmd serial terminal all_video video gfxterm font png pgp gcry_rsa gcry_sha256 gcry_sha512 password password_pbkdf2 keystatus hashsum loadenv reboot halt efi_gop"
grub-mkimage -O arm64-efi -o "$BUILD/BOOTAA64.EFI" -c "$BUILD/grub-early.cfg" \
  -d "$GRUBMOD" -p /boot/grub --pubkey "$KEYS/flaircon-grub-signing.pub" $MODULES
SBSIGN="$OUTDIR/tools/bin/sbsign"
if [ -x "$SBSIGN" ]; then
  "$SBSIGN" --key "$KEYS/flaircon-mok.key" --cert "$KEYS/flaircon-mok.pem" \
    --output "$BUILD/BOOTAA64.EFI.signed" "$BUILD/BOOTAA64.EFI" && mv "$BUILD/BOOTAA64.EFI.signed" "$BUILD/BOOTAA64.EFI" && echo "BOOTAA64.EFI MOK-signed"
fi
export MTOOLS_SKIP_CHECK=1
mkfs.vfat --offset "$esp_lba" -F 32 -n FLAIRCON "$OUT" >/dev/null
ESP="$OUT@@$((esp_lba * 512))"
mmd -i "$ESP" ::/EFI ::/EFI/BOOT ::/EFI/FLYBUC
mcopy -i "$ESP" "$BUILD/BOOTAA64.EFI" ::/EFI/BOOT/BOOTAA64.EFI
mcopy -i "$ESP" "$BUILD/BOOTAA64.EFI" ::/EFI/FLYBUC/FLYBUC.EFI
mcopy -i "$ESP" "$KEYS/flaircon-mok.cer" ::/EFI/FLYBUC/flaircon-mok.cer
echo "IMAGE $OUT $(stat -c%s "$OUT") bytes"
[ -n "${SKIP_XZ:-}" ] || xz -T2 -9 -k -f "$OUT"
ls -lh "$OUT" "$OUT.xz" 2>/dev/null || ls -lh "$OUT"
sha256sum "$OUT"
