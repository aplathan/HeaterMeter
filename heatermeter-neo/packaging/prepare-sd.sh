#!/bin/sh
# Copy your settings file to a freshly written HeaterMeter SD card.
#
#   packaging/prepare-sd.sh [settings-file] [boot-partition]
#
# Defaults: local/heatermeter.txt and the mounted "bootfs" partition.
set -eu
cd "$(dirname "$0")/.."
SRC=${1:-local/heatermeter.txt}
DST=${2:-}

[ -f "$SRC" ] || { echo "No settings file $SRC (start from packaging/heatermeter.txt)" >&2; exit 1; }

value() {
  sed -n "s/^[[:space:]]*$1[[:space:]]*=[[:space:]]*//p" "$SRC" | tail -1 | tr -d '\r' | sed 's/[[:space:]]*$//'
}
problem=0
note() { echo "  - $1" >&2; problem=1; }

# lengths only: values are never printed
len() { value "$1" | tr -d '\n' | wc -m | tr -d ' '; }
[ "$(len wifi_password)" -eq 0 ] || { [ "$(len wifi_password)" -ge 8 ] && [ "$(len wifi_password)" -le 63 ]; } \
  || note "wifi_password must have 8-63 characters"
[ -z "$(value wifi_ssid)" ] || [ "$(len wifi_password)" -gt 0 ] || note "wifi_password is empty (only right for an open network)"
[ "$(len admin_password)" -ge 6 ] || note "admin_password is missing or shorter than 6 characters: anyone nearby could take over the device"
[ -z "$(value fqdn)" ] || [ "$(len cloudflare_api_token)" -gt 0 ] || note "cloudflare_api_token is empty: no HTTPS certificate"
[ "$(len tailscale_auth_key)" -gt 0 ] || note "tailscale_auth_key is empty: the device will not join Tailscale"
if [ "$problem" -eq 1 ]; then
  printf 'Check the points above in %s. Continue anyway? [y/N] ' "$SRC" >&2
  read -r answer
  [ "$answer" = y ] || [ "$answer" = Y ] || exit 1
fi

if [ -z "$DST" ]; then
  for d in /Volumes/bootfs "/media/$(id -un)/bootfs" "/run/media/$(id -un)/bootfs"; do
    if [ -d "$d" ]; then DST=$d; break; fi
  done
fi
[ -n "$DST" ] || { echo "SD card not found: take it out, put it back in and try again" >&2; exit 1; }
# Only touch a card written with the HeaterMeter image
if [ ! -f "$DST/config.txt" ] || [ ! -f "$DST/heatermeter.txt" ]; then
  echo "$DST does not look like a HeaterMeter card" >&2
  exit 1
fi
cp "$SRC" "$DST/heatermeter.txt"
sync
cmp -s "$SRC" "$DST/heatermeter.txt" || { echo "Copying failed" >&2; exit 1; }
echo "Settings copied to $DST/heatermeter.txt. Eject the card and start the device with it."
