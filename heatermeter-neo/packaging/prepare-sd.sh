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
[ "$(len wifi_password)" -eq 0 ] || { [ "$(len wifi_password)" -ge 8 ] && [ "$(len wifi_password)" -le 64 ]; } \
  || note "wifi_password must have 8-63 characters (or 64 as a WPA key)"
[ -z "$(value wifi_ssid)" ] || [ "$(len wifi_password)" -gt 0 ] || note "wifi_password is empty (only right for an open network)"
[ "$(len admin_password)" -ge 6 ] || note "admin_password is missing or shorter than 6 characters: anyone nearby could take over the device"
[ -z "$(value fqdn)" ] || [ "$(len cloudflare_api_token)" -gt 0 ] || note "cloudflare_api_token is empty: no HTTPS certificate"
[ "$(len tailscale_auth_key)" -gt 0 ] || note "tailscale_auth_key is empty: the device will not join Tailscale"
if [ "$problem" -eq 1 ]; then
  printf 'Check the points above in %s. Continue anyway? [y/N] ' "$SRC" >&2
  read -r answer
  [ "$answer" = y ] || [ "$answer" = Y ] || exit 1
fi

# Keys kept in the macOS Keychain by local/set-secrets.py
secret() {
  /usr/bin/security find-generic-password -a heatermeter -s "$1" -w 2>/dev/null \
    || { echo "$1 is not in the Keychain: run local/set-secrets.py" >&2; exit 1; }
}
CLOUDFLARE=
TAILSCALE=
[ "$(value cloudflare_api_token)" != @keychain ] || CLOUDFLARE=$(secret heatermeter-cloudflare)
[ "$(value tailscale_auth_key)" != @keychain ] || TAILSCALE=$(secret heatermeter-tailscale)

# the settings with the keys filled in; only ever written to the card
settings() {
  while IFS= read -r line || [ -n "$line" ]; do
    key=$(printf '%s' "${line%%=*}" | tr -d '[:space:]')
    if [ "$key" = cloudflare_api_token ] && [ -n "$CLOUDFLARE" ]; then line="$key = $CLOUDFLARE"
    elif [ "$key" = tailscale_auth_key ] && [ -n "$TAILSCALE" ]; then line="$key = $TAILSCALE"; fi
    printf '%s\n' "$line"
  done < "$SRC"
}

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
settings > "$DST/heatermeter.txt"
sync
settings | cmp -s - "$DST/heatermeter.txt" || { echo "Copying failed" >&2; exit 1; }
echo "Settings copied to $DST/heatermeter.txt. Eject the card and start the device with it."
