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
apt-get install -y avrdude gpiod iw avahi-daemon network-manager fake-hwclock tailscale /root/linkmeterd.deb
rm /root/linkmeterd.deb
raspi-config nonint do_serial_hw 0
raspi-config nonint do_serial_cons 1
raspi-config nonint do_spi 0
systemctl enable linkmeterd tailscaled
CHROOT
