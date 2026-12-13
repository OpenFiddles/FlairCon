#!/usr/bin/env bash
# FlairCon OS x86_64 image builder — EmberKen x86_64 kernel, Rust userland
# (flaircon-init PID1 + uutils coreutils), busybox static for sh/getty,
# glibc runtime libs for shell/games. NO Alpine anywhere.
# Mirrors build-image-arm64.sh. Secrets read from $FLAIRCON_KEYS,
# never copied into image/repo.
set -euo pipefail
W=$(cd "$(dirname "$0")" && pwd)
OUTDIR="${FLAIRCON_OUTDIR:-$HOME/workspace/your_files/flaircon-os}"
KEYS="${FLAIRCON_KEYS:-$OUTDIR/keys}"
STAGE="$OUTDIR/x86-build"
EMBER="$STAGE/emberken"
TOOLS="$HOME/workspace/repos/FlairiumOS/toolchain/disk"
export PATH="$TOOLS/usr/bin:$TOOLS/usr/sbin:$PATH"
export LD_LIBRARY_PATH="$TOOLS/usr/lib/x86_64-linux-gnu:$TOOLS/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
KVER=6.12.121-flarium-ember+
BUILD="$W/image-build-x86"; S="$BUILD/root"; I="$BUILD/initramfs"
rm -rf "$BUILD"; mkdir -p "$S" "$I"
echo "== verify EmberKen x86_64 hashes (release ember-6.12.121-0353618) =="
echo "8cc182047d94593bd7508211bc54e59e6b75bc83573df2bf76c1175e450045b1  $EMBER/vmlinuz-6.12.121-flarium-ember-x86_64" | sha256sum -c -
echo "7af7fdd07e75353855675abfd91b7181371c40c88ae86aea66da8ec449886d5f  $EMBER/modules-6.12.121-flarium-ember-x86_64.tar.gz" | sha256sum -c -

echo "== rootfs skeleton (OpenFiddles userland, no Alpine) =="
mkdir -p "$S"/{bin,sbin,etc,proc,sys,dev,run,tmp,home/flaircon,var/lib/flaircon/airp,opt/flaircon/bin,usr/local/bin,usr/bin,usr/share,lib/x86_64-linux-gnu,lib64,boot/grub,boot/flybuc}
chmod 1777 "$S/tmp"
# Rust init + uutils coreutils
install -m 0755 "$STAGE/rust-userland/init" "$S/sbin/init"
install -m 0755 "$STAGE/rust-userland/coreutils" "$S/usr/bin/coreutils"
for a in $(cat "$STAGE/rust-userland/coreutils-applets.txt"); do ln -sf coreutils "$S/usr/bin/$a"; done
# busybox static (sh/getty/udhcpc/mkswap/ps/mount — non-Rust remainder)
install -m 0755 "$STAGE/dl/bb/usr/bin/busybox" "$S/bin/busybox"
for a in sh ash mount umount ps getty udhcpc mkswap swapon swapoff insmod modprobe switch_root blkid ls cat mkdir chmod chown sleep dmesg ifconfig route ping killall; do ln -sf busybox "$S/bin/$a"; done
ln -sf /bin/busybox "$S/sbin/getty"
# shell + runtime libs (glibc)
install -m 0755 "$STAGE/bin/magic-console-shell" "$S/opt/flaircon/bin/magic-console-shell"
setcap cap_sys_admin,cap_dac_override+ep "$S/opt/flaircon/bin/magic-console-shell" 2>/dev/null || echo "setcap failed"
cp -r --no-preserve=ownership,mode "$STAGE/runtime-libs/." "$S/lib/x86_64-linux-gnu/"
chmod 755 "$S/lib/x86_64-linux-gnu/"*
ln -sf ../lib/x86_64-linux-gnu/ld-linux-x86-64.so.2 "$S/lib64/ld-linux-x86-64.so.2"
ln -sf x86_64-linux-gnu/ld-linux-x86-64.so.2 "$S/lib/ld-linux-x86-64.so.2"
# runtime data: xkb, libinput, libwacom, fonts
cp -r --no-preserve=ownership,mode "$STAGE/share/X11" "$STAGE/share/libinput" "$STAGE/share/libwacom" "$S/usr/share/"
mkdir -p "$S/etc/fonts" "$S/usr/share/fonts"
cp -r --no-preserve=ownership,mode "$STAGE/etc-fonts/." "$S/etc/fonts/"
cp -r --no-preserve=ownership,mode "$STAGE/fonts/." "$S/usr/share/fonts/"
cat > "$S/usr/local/bin/flaircon-shell" <<'EOS'
#!/bin/sh
export FONTCONFIG_PATH=/etc/fonts
export XKB_CONFIG_ROOT=/usr/share/X11/xkb
export HOME=/home/flaircon
exec /lib64/ld-linux-x86-64.so.2 --library-path /lib/x86_64-linux-gnu /opt/flaircon/bin/magic-console-shell "$@"
EOS
chmod 755 "$S/usr/local/bin/flaircon-shell"
cat > "$S/usr/local/bin/flaircon-game-run" <<'EOS'
#!/bin/sh
echo $$ > /sys/fs/cgroup/flaircon-game/cgroup.procs 2>/dev/null
exec "$@"
EOS
chmod 755 "$S/usr/local/bin/flaircon-game-run"
# games .airp (x86_64, incl Luanti)
cp "$STAGE/airp-out/"*.airp "$S/var/lib/flaircon/airp/"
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
printf "/lib/x86_64-linux-gnu\n/usr/lib/x86_64-linux-gnu\n" > "$S/etc/ld.so.conf"
mkdir -p "$S/etc/flaircon"
cat > "$S/etc/flaircon/userland.txt" <<'EOF'
FlairCon OS x86_64 userland — OpenFiddles-built.
Rust: flaircon-init (PID1), uutils coreutils, FlairCon shell, Ember games.
Non-Rust: EmberKen kernel (C), GRUB/Flybuc (C), busybox static (sh/getty/udhcpc),
glibc + runtime libs for shell/games/Luanti, musl in static Rust binaries.
EOF

echo "== kernel + modules (trimmed, stripped, gzipped) =="
install -m 0644 "$EMBER/vmlinuz-6.12.121-flarium-ember-x86_64" "$S/boot/vmlinuz-ember"
# Full modules tarball is 1.6GB unstripped; ship the console-relevant
# subset (storage/display/input/net/usb/audio/fs/crypto), stripped+.ko.gz.
mkdir -p "$BUILD/modstage"
tar --no-same-owner -xzf "$EMBER/modules-6.12.121-flarium-ember-x86_64.tar.gz" -C "$BUILD/modstage" \
  "lib/modules/$KVER/kernel/drivers/gpu" "lib/modules/$KVER/kernel/drivers/net" \
  "lib/modules/$KVER/kernel/drivers/usb" "lib/modules/$KVER/kernel/drivers/hid" \
  "lib/modules/$KVER/kernel/drivers/input" "lib/modules/$KVER/kernel/drivers/mmc" \
  "lib/modules/$KVER/kernel/drivers/nvme" "lib/modules/$KVER/kernel/drivers/ata" \
  "lib/modules/$KVER/kernel/drivers/scsi" "lib/modules/$KVER/kernel/drivers/block" \
  "lib/modules/$KVER/kernel/drivers/virtio" "lib/modules/$KVER/kernel/drivers/char" \
  "lib/modules/$KVER/kernel/drivers/bluetooth" "lib/modules/$KVER/kernel/net" \
  "lib/modules/$KVER/kernel/fs" "lib/modules/$KVER/kernel/crypto" \
  "lib/modules/$KVER/kernel/lib" "lib/modules/$KVER/kernel/sound" \
  "lib/modules/$KVER/kernel/block" "lib/modules/$KVER/kernel/arch" \
  "lib/modules/$KVER/modules.builtin" "lib/modules/$KVER/modules.order" 2>/dev/null || true
# tarball ships .ko.gz with full debug info (amdgpu alone 178MiB gz);
# decompress, strip debug, recompress.
find "$BUILD/modstage" -name "*.ko.gz" -print0 | while IFS= read -r -d '' f; do
  gunzip -f "$f"
  strip --strip-debug "${f%.gz}"
  gzip -9 "${f%.gz}"
done
find "$BUILD/modstage" -name "*.ko" -print0 | while IFS= read -r -d '' f; do
  strip --strip-debug "$f"; gzip -9 "$f"
done
mkdir -p "$S/lib/modules"
cp -r "$BUILD/modstage/lib/modules/$KVER" "$S/lib/modules/"
rm -rf "$BUILD/modstage"
"$STAGE/dl/bb/usr/bin/busybox" depmod -b "$S" "$KVER"  # host kmod lacks zlib for .ko.gz
echo "modules: $(du -sh "$S/lib/modules" | cut -f1), $(find "$S/lib/modules" -name '*.ko.gz' | wc -l) modules"

echo "== initramfs =="
mkdir -p "$I/bin" "$I/proc" "$I/sys" "$I/dev" "$I/newroot" "$I/lib/modules/$KVER"
install -m 0755 "$STAGE/dl/bb/usr/bin/busybox" "$I/bin/busybox"
for a in sh mount umount switch_root cat ls sleep blkid mkdir insmod modprobe grep cut tr head sed mknod; do ln -sf busybox "$I/bin/$a"; done
# storage/display modules + deps for early boot
for m in ext4 virtio_blk virtio_pci ahci ata_piix sd_mod nvme usb-storage uas xhci-hcd ehci-pci drm simpledrm bochs virtio-gpu evdev hid usbhid af_packet virtio_net; do
  for f in $(modprobe -S "$KVER" -d "$S" --show-depends "$m" 2>/dev/null | awk '/^insmod / {print $2}'); do
    rel=${f#"$S"}; dest="$I$rel"; dest=${dest%.gz}
    [ -e "$dest" ] && continue
    mkdir -p "$(dirname "$dest")"
    case "$f" in *.gz) gunzip -c "$f" > "$dest";; *) cp "$f" "$dest";; esac
  done
done
"$STAGE/dl/bb/usr/bin/busybox" depmod -b "$I" "$KVER"
# af_packet: host kmod can't resolve .ko.gz for --show-depends; ship
# uncompressed and insmod in init so Rust DHCP AF_PACKET works.
gunzip -c "$S/lib/modules/$KVER/kernel/net/packet/af_packet.ko.gz" > "$I/af_packet.ko"
cat > "$I/init" <<'EOS'
#!/bin/sh
/bin/busybox --install -s /bin 2>/dev/null
mount -t proc proc /proc; mount -t sysfs sys /sys; mount -t devtmpfs dev /dev 2>/dev/null
echo "FLAIRCON-X86 initramfs: finding root (LABEL=flaircon)" > /dev/console
for m in virtio_pci virtio_blk ahci ata_piix sd_mod nvme usb-storage uas xhci-hcd ehci-pci ext4 drm simpledrm bochs virtio-gpu evdev hid usbhid virtio_net; do modprobe $m 2>/dev/null; done
insmod /af_packet.ko 2>/dev/null
blkid > /dev/console 2>&1
for i in $(seq 1 30); do
  ROOT=$(blkid 2>/dev/null | grep 'LABEL="flaircon"' | cut -d: -f1)
  [ -n "$ROOT" ] && break
  sleep 1
done
[ -z "$ROOT" ] && for d in /dev/vda3 /dev/sda3 /dev/mmcblk0p3 /dev/nvme0n1p3; do [ -b "$d" ] && ROOT=$d && break; done
echo "FLAIRCON-X86 root=$ROOT" > /dev/console
chmod 666 /dev/ttyS0 /dev/dri/card* /dev/dri/render* /dev/input/event* /dev/fb0 2>/dev/null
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
# Flybuc for FlairCon x86_64 (GNU GRUB, GPLv3) — locked bootloader.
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
    menuentry "UEFI firmware settings" --users admin { fwsetup }
    menuentry "Reboot" --users admin { reboot }
    menuentry "Power off" --users admin { halt }
}
EOF
SBSIGN="$OUTDIR/tools/bin/sbsign"
if [ -x "$SBSIGN" ]; then
  "$SBSIGN" --key "$KEYS/flaircon-mok.key" --cert "$KEYS/flaircon-mok.pem" \
    --output "$S/boot/vmlinuz-ember.signed" "$S/boot/vmlinuz-ember" \
    && mv "$S/boot/vmlinuz-ember.signed" "$S/boot/vmlinuz-ember" && echo "kernel MOK-signed"
fi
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
Flybuc for FlairCon x86_64 is based on GNU GRUB (GPLv3). Boot files are
GPG-signed; GRUB check_signatures=enforce refuses unsigned/tampered
kernel, initramfs and grub.cfg. EFI: dual-signed shim -> MOK-signed
grubx64.efi; enroll flaircon-mok.cer via MokManager/firmware for
Secure Boot enforcement. Without enrollment Secure Boot enforces
nothing.
EOF

echo "== no-Alpine verification =="
if grep -rqi "alpine" "$S/etc" "$S/usr/local/bin" "$S/boot/flybuc" "$S/boot/grub/grub.cfg" 2>/dev/null; then echo "ALPINE REFERENCE FOUND" >&2; grep -rli alpine "$S/etc" "$S/usr/local/bin" "$S/boot/flybuc"; exit 1; fi
if find "$S" -name "*apk*" | grep .; then echo "apk artifact found" >&2; exit 1; fi
echo "rootfs clean: no alpine/apk references in etc/scripts, no apk files"

find "$S" -type d -exec chmod 755 {} +
chmod 1777 "$S/tmp"; chmod 777 "$S/var/lib/flaircon" "$S/var/lib/flaircon/airp" "$S/home/flaircon"
echo "== ext4 root =="
need_kb=$(du -sk "$S" | cut -f1)
need_bytes=$((need_kb * 1024 * 108 / 100 + 256 * 1024 * 1024))
ROOTFS_IMG="$BUILD/root.ext4"; rm -f "$ROOTFS_IMG"; truncate -s "$need_bytes" "$ROOTFS_IMG"
unshare -r mke2fs -q -F -t ext4 -L flaircon -m 0 -d "$S" "$ROOTFS_IMG"
e2fsck -fn "$ROOTFS_IMG" >/dev/null 2>&1 || { echo "e2fsck errors" >&2; exit 1; }
echo "rootfs staged $(du -sh "$S" | cut -f1), ext4 $((need_bytes/1048576)) MiB"

echo "== GPT image + ESP + GRUB EFI/BIOS =="
OUT="$OUTDIR/flaircon-os.img"; rm -f "$OUT"
layout=$(python3 "$HOME/workspace/repos/FlairiumOS/scripts/mkgpt.py" --image "$OUT" --root-bytes "$(stat -c%s "$ROOTFS_IMG")")
eval "$layout"
dd if="$ROOTFS_IMG" of="$OUT" bs=512 seek="$root_lba" conv=notrunc status=none
rm -f "$ROOTFS_IMG"
cat > "$BUILD/grub-early.cfg" <<'EOF'
serial --unit=0 --speed=115200
terminal_input console serial
terminal_output console serial
search --no-floppy --label --set=root flaircon
set check_signatures=enforce
export check_signatures
configfile ($root)/boot/grub/grub.cfg
EOF
MODULES="part_gpt ext2 fat search search_label configfile normal linux echo test sleep boot minicmd serial terminal all_video video gfxterm font png pgp gcry_rsa gcry_sha256 gcry_sha512 password password_pbkdf2 keystatus hashsum loadenv reboot halt"
grub-mkimage -O x86_64-efi -o "$BUILD/grubx64.efi" -c "$BUILD/grub-early.cfg" \
  -d "$TOOLS/usr/lib/grub/x86_64-efi" -p /boot/grub --pubkey "$KEYS/flaircon-grub-signing.pub" $MODULES efi_gop efi_uga
grub-mkimage -O i386-pc -o "$BUILD/core.img" -c "$BUILD/grub-early.cfg" \
  -d "$TOOLS/usr/lib/grub/i386-pc" -p /boot/grub --pubkey "$KEYS/flaircon-grub-signing.pub" $MODULES biosdisk vga
if [ -x "$SBSIGN" ]; then
  "$SBSIGN" --key "$KEYS/flaircon-mok.key" --cert "$KEYS/flaircon-mok.pem" \
    --output "$BUILD/grubx64.efi.signed" "$BUILD/grubx64.efi" && mv "$BUILD/grubx64.efi.signed" "$BUILD/grubx64.efi" && echo "grubx64.efi MOK-signed"
fi
export MTOOLS_SKIP_CHECK=1
mkfs.vfat --offset "$esp_lba" -F 32 -n FLAIRCON "$OUT" >/dev/null
ESP="$OUT@@$((esp_lba * 512))"
mmd -i "$ESP" ::/EFI ::/EFI/BOOT ::/EFI/FLYBUC
SHIMDIR="$OUTDIR/tools/signing/usr/lib/shim"
if [ -s "$SHIMDIR/shimx64.efi.dualsigned" ]; then
  mcopy -i "$ESP" "$SHIMDIR/shimx64.efi.dualsigned" ::/EFI/BOOT/BOOTX64.EFI
  mcopy -i "$ESP" "$BUILD/grubx64.efi" ::/EFI/BOOT/grubx64.efi
  [ -s "$SHIMDIR/mmx64.efi" ] && mcopy -i "$ESP" "$SHIMDIR/mmx64.efi" ::/EFI/BOOT/mmx64.efi
  echo "ESP: dual-signed shim -> MOK-signed grubx64.efi (+MokManager)"
else
  mcopy -i "$ESP" "$BUILD/grubx64.efi" ::/EFI/BOOT/BOOTX64.EFI
  echo "ESP: grubx64.efi as BOOTX64.EFI (no shim)"
fi
mcopy -i "$ESP" "$BUILD/grubx64.efi" ::/EFI/FLYBUC/FLYBUC.EFI
mcopy -i "$ESP" "$KEYS/flaircon-mok.cer" ::/EFI/FLYBUC/flaircon-mok.cer
# BIOS boot
python3 - "$BUILD/core.img" "$bios_lba" <<'PY'
import struct,sys
p,lba=sys.argv[1],int(sys.argv[2])
with open(p,"r+b") as f: f.seek(0x1f4); f.write(struct.pack("<Q",lba+1))
PY
dd if="$TOOLS/usr/lib/grub/i386-pc/boot.img" of="$OUT" bs=440 count=1 conv=notrunc status=none
dd if="$BUILD/core.img" of="$OUT" bs=512 seek="$bios_lba" conv=notrunc status=none
python3 - "$OUT" "$bios_lba" <<'PY'
import struct,sys
p,lba=sys.argv[1],int(sys.argv[2])
with open(p,"r+b") as f: f.seek(0x5c); f.write(struct.pack("<I",lba))
PY
echo "IMAGE $OUT $(stat -c%s "$OUT") bytes"
[ -n "${SKIP_XZ:-}" ] || xz -T2 -9 -k -f "$OUT"
ls -lh "$OUT" "$OUT.xz" 2>/dev/null || ls -lh "$OUT"
sha256sum "$OUT"
