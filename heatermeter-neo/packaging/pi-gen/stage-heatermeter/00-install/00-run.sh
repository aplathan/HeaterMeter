#!/bin/bash -e
# not in /tmp: on_chroot mounts an empty tmpfs over it
install -m 644 files/linkmeterd.deb "${ROOTFS_DIR}/root/linkmeterd.deb"

# Tailscale comes from its own repository, which also provides its updates
KEYRING=usr/share/keyrings/tailscale-archive-keyring.gpg
curl -fsSL https://pkgs.tailscale.com/stable/debian/bookworm.noarmor.gpg -o "${ROOTFS_DIR}/${KEYRING}"
echo "deb [signed-by=/${KEYRING}] https://pkgs.tailscale.com/stable/debian bookworm main" \
  > "${ROOTFS_DIR}/etc/apt/sources.list.d/tailscale.list"

on_chroot << CHROOT
apt-get update
apt-get install -y avrdude gpiod iw avahi-daemon network-manager fake-hwclock zram-tools tailscale /root/linkmeterd.deb
rm /root/linkmeterd.deb
raspi-config nonint do_serial_hw 0
raspi-config nonint do_serial_cons 1
raspi-config nonint do_spi 0
systemctl enable linkmeterd tailscaled
systemctl mask ModemManager

# Spare the SD card: swap and /tmp in memory, no manual page index
systemctl mask dphys-swapfile man-db.timer
rm -f /var/swap
cp /usr/share/systemd/tmp.mount /etc/systemd/system/
systemctl enable zramswap tmp.mount
CHROOT

printf 'ALGO=lzo-rle\nPERCENT=50\nPRIORITY=100\n' > "${ROOTFS_DIR}/etc/default/zramswap"
install -d "${ROOTFS_DIR}/etc/systemd/system/tmp.mount.d" "${ROOTFS_DIR}/etc/systemd/journald.conf.d"
printf '[Mount]\nOptions=mode=1777,strictatime,nosuid,nodev,size=16M\n' \
  > "${ROOTFS_DIR}/etc/systemd/system/tmp.mount.d/size.conf"
# The log is only kept in memory, until the next restart
printf '[Journal]\nStorage=volatile\nRuntimeMaxUse=8M\n' \
  > "${ROOTFS_DIR}/etc/systemd/journald.conf.d/90-heatermeter.conf"

# No display: leave the memory to Linux. The Pi A+ has only 256 MB.
CONFIG="${ROOTFS_DIR}/boot/firmware/config.txt"
sed -i 's/^dtoverlay=vc4-kms-v3d/#&/; s/^max_framebuffers=/#&/' "$CONFIG"
printf '\n[all]\ngpu_mem=16\n' >> "$CONFIG"

# The first boot gives the card a new disk identifier. Early on a slow Pi
# /dev/hwrng may return nothing, which left "root=PARTUUID=-02" behind and a
# card that did not start again.
FIRSTBOOT="${ROOTFS_DIR}/usr/lib/raspberrypi-sys-mods/firstboot"
sed -i 's|if=/dev/hwrng|if=/dev/urandom|' "$FIRSTBOOT"
grep -q 'if=/dev/urandom bs=4' "$FIRSTBOOT"
