#!/usr/bin/env python3
"""Fill in the secrets of heatermeter.txt without storing them as plain text.

    local/set-secrets.py

Asks for each secret (nothing is shown while typing; Enter skips) and also
converts plain text values that are already in the file.

  admin_password         salted PBKDF2 hash
  ap_password            WPA key, derived with the network name as the salt
  wifi_password          kept as it is
  Cloudflare, Tailscale  the device needs the original, so a hash cannot work:
                         kept in the macOS Keychain, and packaging/prepare-sd.sh
                         writes them to the SD card
"""
import base64
import getpass
import hashlib
import os
import re
import subprocess
import sys

FILE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "heatermeter.txt")
ITERATIONS = 600_000
KEYCHAIN = "@keychain"


def find(lines, key):
    """Index and value of `key = value`, or (None, "")."""
    for i, line in enumerate(lines):
        m = re.match(rf"\s*{key}\s*=\s*(.*?)\s*$", line)
        if m:
            return i, m.group(1)
    return None, ""


def is_wpa_key(v):
    return re.fullmatch(r"[0-9a-fA-F]{64}", v) is not None


def hash_admin(pw):
    if len(pw) < 6:
        raise ValueError("vähintään 6 merkkiä / at least 6 characters")
    salt = os.urandom(16)
    key = hashlib.pbkdf2_hmac("sha256", pw.encode(), salt, ITERATIONS)
    b64 = lambda b: base64.b64encode(b).decode().rstrip("=")
    return f"$pbkdf2-sha256$i={ITERATIONS},l=32${b64(salt)}${b64(key)}"


def plain_wifi(pw):
    if not is_wpa_key(pw) and not 8 <= len(pw.encode()) <= 63:
        raise ValueError("8-63 merkkiä / 8-63 characters")
    return pw


def wpa_key(ssid, pw):
    if not ssid:
        raise ValueError("verkon nimi puuttuu tiedostosta / network name is missing")
    if not 8 <= len(pw.encode()) <= 63:
        raise ValueError("8-63 merkkiä / 8-63 characters")
    return hashlib.pbkdf2_hmac("sha1", pw.encode(), ssid.encode(), 4096, 32).hex()


def to_keychain(service, secret):
    if not re.fullmatch(r"[A-Za-z0-9_.:=-]{16,}", secret):
        raise ValueError("ei näytä avaimelta / does not look like a key")
    if sys.platform != "darwin":
        raise ValueError("vaatii macOS:n / needs macOS")
    # over stdin: command lines are visible to other processes
    cmd = f'add-generic-password -U -a heatermeter -s "{service}" -w "{secret}"\n'
    r = subprocess.run(["/usr/bin/security", "-i"], input=cmd, text=True, capture_output=True)
    back = subprocess.run(
        ["/usr/bin/security", "find-generic-password", "-a", "heatermeter", "-s", service, "-w"],
        text=True, capture_output=True,
    )
    if back.stdout.strip() != secret:
        raise ValueError(f"avainnippu / Keychain: {r.stderr.strip() or 'tallennus epäonnistui'}")
    return KEYCHAIN


def main():
    if not os.path.exists(FILE):
        sys.exit(f"{FILE} puuttuu. Kopioi pohja: cp packaging/heatermeter.txt local/")
    with open(FILE, encoding="utf-8") as f:
        lines = f.read().splitlines()
    ssid = lambda key: find(lines, key)[1].strip("\"'")
    items = [
        ("wifi_password", f"Wifin {ssid('wifi_ssid')} salasana", plain_wifi, bool),
        ("admin_password", "Käyttöliittymän salasana", hash_admin, lambda v: v.startswith("$pbkdf2-sha256$")),
        ("ap_password", "Varatukiaseman salasana", lambda v: wpa_key(ssid("ap_ssid"), v), is_wpa_key),
        ("cloudflare_api_token", "Cloudflaren API-token", lambda v: to_keychain("heatermeter-cloudflare", v), lambda v: v == KEYCHAIN),
        ("tailscale_auth_key", "Tailscalen auth key", lambda v: to_keychain("heatermeter-tailscale", v), lambda v: v == KEYCHAIN),
    ]
    print("Kirjoitus ei näy. Enter = jätä ennalleen.\n")
    for key, title, convert, protected in items:
        at, value = find(lines, key)
        if at is None:
            lines.append(f"{key} =")
            at = len(lines) - 1
        while True:
            state = "asetettu" if protected(value) else "selväkielinen, muunnetaan" if value else "puuttuu"
            new = getpass.getpass(f"{title} [{state}]: ")
            if new and key.endswith("_password") and getpass.getpass("  uudelleen: ") != new:
                print("  eivät täsmää, yritä uudelleen")
                continue
            if not new:
                if not value or protected(value):
                    break
                new = value.strip("\"'")
            try:
                lines[at] = f"{key} = {convert(new)}"
                print("  ok")
                break
            except ValueError as e:
                print(f"  {e}")
                value = ""
    tmp = FILE + ".tmp"
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    os.replace(tmp, FILE)
    left = [k for k, _, _, protected in items if find(lines, k)[1] and not protected(find(lines, k)[1])]
    print(f"\nTallennettu: {FILE}")
    if left:
        print("HUOM: yhä selväkielisenä:", ", ".join(left))
    print("Seuraavaksi: polta levykuva ja aja packaging/prepare-sd.sh")


if __name__ == "__main__":
    try:
        main()
    except (KeyboardInterrupt, EOFError):
        sys.exit("\nKeskeytetty, mitään ei tallennettu.")
