# HeaterMeter Neo

A modern replacement for **LinkMeter**, the Raspberry Pi side of
[HeaterMeter](https://github.com/CapnBry/HeaterMeter). The OpenWrt/LEDE image
(2017–18 kernel, Lua 5.1, LuCI, rrdtool 1.4, jQuery 1.9) is replaced by a
single Rust daemon with an embedded web UI. It runs on stock **Raspberry Pi OS
Lite** as a systemd service.

The HeaterMeter (AVR) firmware is **not changed**. The serial protocol and the
LinkMeter HTTP API are kept compatible, so existing HeaterMeter boards,
MeterMonitor, SMUSHI, the `HeaterMeterClient` library and third party apps
keep working.

```
HeaterMeter AVR ──UART 38400──▶ linkmeterd ──▶ web UI (Svelte + uPlot), /api/v2, legacy /luci/lm/*, SSE
                ◀──/set?...───      │      ──▶ SQLite history (1 Hz, per cook)
   SPI + GPIO25 ◀── avrdude ────────┘      ──▶ alarms: email, SMS, ntfy, Pushover, Pushbullet, webhook, scripts
```

## Layout

| Path | What |
|---|---|
| `crates/hm-protocol` | Serial line parsing, XOR checksum, command encoding |
| `crates/lm-core` | Device state machine, a port of `linkmeterd.lua`: config handshake, status JSON, throttling, alarms, and the peaks/LidTrack, ramp, degrees-per-hour, unknown-probe and LCD network-menu plugins |
| `crates/hm-sim` | HeaterMeter firmware simulator (thermal model). Used in-process (`--simulate`) or on a pty (`hm-sim` binary) |
| `crates/linkmeterd` | The daemon: serial I/O, HTTP, storage, notifications, AVR flashing, wifi, discovery |
| `web/` | Web UI (Svelte 5, TypeScript, uPlot), embedded into the binary at build time |
| `packaging/` | systemd unit, `.deb` metadata, Avahi service, pi-gen stage, cross build script |

## Quick start (no hardware needed)

```sh
cd web && npm install && npm run build && cd ..
cargo run -p linkmeterd -- --simulate --sim-speed 10 -l 127.0.0.1:8080 -d /tmp/lm -c /tmp/lm/config.toml
# open http://127.0.0.1:8080
```

For UI development, run the daemon as above on port 8099 and `npm run dev` in
`web/`. Vite proxies `/api` and `/luci` to it.

## Installing on a Raspberry Pi

1. Flash Raspberry Pi OS Lite (Bookworm or later), or the ready-made image
   built with `packaging/pi-gen/`.
2. Install the package (from CI artifacts, or build it with `packaging/build.sh`):
   ```sh
   sudo apt install ./linkmeterd_*_arm64.deb avrdude gpiod iw
   sudo reboot   # the postinst enables the UART and SPI
   ```

### First-time setup (headless)

HeaterMeter has only an LCD and a 4-way button, so setup happens over wifi.
There are two ways to do it.

**Option 1: settings file on the SD card.** The package places
`heatermeter.txt` on the FAT boot partition, which can be edited on any
computer. Settings in it are applied at the next boot:

| Key | What |
|---|---|
| `wifi_ssid`, `wifi_password` | Your wifi network |
| `wifi_country` | Country code; required before wifi works |
| `admin_password` | Web UI admin password |
| `hostname` | Device name; the UI is then at `http://<hostname>.local/` |
| `timezone` | Time zone |
| `units` | `C` or `F` |
| `ap_ssid`, `ap_password` | Fallback access point name and password |
| `fqdn` | Full name of the device; turns HTTPS on |
| `cloudflare_api_token` | For the Let's Encrypt certificate and the DNS record |
| `dns_address` | Where the name points to: `lan` (default), `tailscale` or `off` |
| `letsencrypt_email`, `letsencrypt_staging` | Contact address; `yes` = use the test CA |
| `tailscale_auth_key` | Join this Tailscale network |

Passwords are removed from the file once applied. Other values are only
applied again when they change. Lines starting with `#` are comments.

To keep your settings for the next card, store them in
`local/heatermeter.txt` (ignored by git; start from `packaging/heatermeter.txt`)
and run `packaging/prepare-sd.sh` after writing the image.

`local/set-secrets.py` fills in the secrets without leaving them readable in
that file: `admin_password` becomes a salted PBKDF2 hash and the wifi passwords
WPA keys, which are tied to the network name. The device needs the Cloudflare token and the Tailscale key as they are,
so those go to the macOS Keychain and are written only to the SD card, from
where the device removes them at the first boot.

**Option 2: the built-in access point.**
* **When it starts:** if no network is reachable about a minute after boot,
  the device starts its own access point (`heatermeter`, open by default)
  and shows `AP heatermeter / 192.168.201.1` on the LCD.
* **Configuring:** joining the access point with a phone opens the settings
  page automatically (captive portal). Pick your network under
  **Settings → Network**. If joining fails, the access point comes back.
* **While it runs:** it retries the saved networks every 5–30 minutes, but
  only when nobody is using it.
* **From the board itself:** the LCD menu can start or stop the access
  point. Press RIGHT until the *Network* page, press DOWN to the
  *Start Wifi AP* page, then press DOWN again.

Configuration lives in `/etc/linkmeter/config.toml`, which the daemon creates
on first start. Most of it is edited from the web UI. The hardware
options are shown in `/usr/share/linkmeter/config.example.toml`. Command line options such as
`--simulate` apply to that run only and are not saved. History is stored in `/var/lib/linkmeter/history.db`.

### HTTPS

With `fqdn` and `cloudflare_api_token` set, the device gets a Let's Encrypt
certificate through the DNS-01 challenge, so no ports have to be opened. It
renews the certificate when a third of its lifetime is left and starts using
the new one without a restart. The token needs *Zone / Zone / Read* and
*Zone / DNS / Edit* for that one zone.

The device also creates an `A` record for the name and keeps it up to date. A
record it did not create itself is never changed. Note that with `lan` your
private address (e.g. 192.168.1.20) is visible in public DNS, and that some
routers drop such answers ("DNS rebind protection"): allow the name there.

* `http://<fqdn>/` redirects to HTTPS. HTTP stays available under the other
  names and for `/luci/*`, because MeterMonitor and SMUSHI do not support TLS.
* Without a token, `fullchain.pem` and `key.pem` in
  `/var/lib/linkmeter/tls/` are served.
* Let's Encrypt issues at most five certificates a week for the same name, and
  a rewritten SD card needs a new one. Use `letsencrypt_staging = yes` while
  experimenting.

### Tailscale

The image contains Tailscale. The auth key is used once and then forgotten,
and automatic updates are turned on. Unless the key has a tag, disable key
expiry for the device in the admin console, or it drops off after 180 days.
Everybody your access rules allow can reach the web UI over Tailscale.

The state of both is shown under **Settings → Network**.

### Migrating from the OpenWrt LinkMeter

* HeaterMeter's own settings (probes, PID, alarms thresholds…) live in the AVR
  EEPROM and carry over automatically.
* LinkMeter settings (alarm actions, email/push, ramp, API key) can be
  imported from an OpenWrt backup:
  `sudo linkmeterd import-uci etc/config/linkmeter`.
* Old cooks: copy the `.rrd` files from the old device (its *Archive* page has
  a backup download; unpack the `.tar.gz`) and add them under **History →
  Import old (.rrd)**. The files of the 32-bit OpenWrt image work as they are.
  They keep the resolution they had: 10 s for the last hour, down to 3 min.
* Alarm scripts (`alarm-all`, `alarm-1H`, …) go to `/etc/linkmeter/scripts/`
  and receive the same environment variables as before.

## Compatibility

These endpoints behave like the LuCI originals:

| Endpoint | Notes |
|---|---|
| `GET /luci/lm/stream` | SSE `hmstatus`, `log`, `noisedump`, `pidint`, `alarm`, `peaks`. Accepts requests without a `Host` header. Each event is sent as its own chunk, and status JSON stays under 1 KiB (HeaterMeterClient requirements). |
| `GET /luci/lm/hmstatus`, `/luci/lm/conf`, `/luci/lm/rfstatus` | Same JSON layout and number formatting |
| `GET /luci/lm/hist?nancnt=&dl=&hdr=` | Same CSV and resolution rules. `rrd=` now takes a session id instead of a file path. |
| `/luci/lm/api/{version,status/…,config/…,fw}` | API key handling, `api.disabled`, `api.allowcors` |
| `/luci/admin/lm/set`, `/luci/admin/lm/reboot` | `rawset`, `sp` `%`/`OFF` conversion, `lm_apikey`, `lm_lidtrack_enabled`. Needs the API key, or a login and `POST`: a plain link with only a login cookie is refused, because any web page could trigger it. |
| `/luci/ssdp` + SSDP NOTIFY, mDNS `_http._tcp path=/luci/lm/` | Discovery |

The new UI uses `/api/v2/*` (JSON). It is documented by
`crates/linkmeterd/src/http/api.rs`.

## Changes compared to LinkMeter

* **History:** 1 Hz samples per cook in SQLite, with no 24 h limit.
  Sessions can be named, continued, deleted and exported to CSV.
* **Notifications:** ntfy and generic webhooks were added. Templates use
  `$var` substitution without shell `eval`. Notifications can be tested
  directly from the UI.
* **Login:** a dedicated admin password (argon2) with session cookies.
  Read-only guest access can be switched off; that covers the legacy
  endpoints too, so MeterMonitor and SMUSHI (which cannot send an API key)
  need guest access on. Other clients can add `?apikey=` to read requests.
* **AVR flashing:** stock `avrdude -c linuxspi` (GPIO character device)
  replaces `hmdude`/`avrupdate`. The fuse handling, blank-chip programming
  and auto-recovery are ported.
* **Wifi:** managed through NetworkManager. A fallback access point
  (`heatermeter`) starts if no network is available after boot.
* **Factory reset:** a reset from the HeaterMeter LCD (`$HMRC`) resets
  LinkMeter settings only, not the whole OS.
* **Not implemented:** heatermeter.com device registration and the
  heatermeter.com SMTP relay (configure your own SMTP server).

## Status

Verified so far:

* `cargo test --workspace` passes on macOS and on aarch64 Linux (Debian
  Bookworm). The tests cover the protocol, the core logic, storage, access
  control and the HTTP API, including a raw-socket HeaterMeterClient
  compatibility test, all run against the simulator.
* The arm64 `.deb` installs on a clean Debian Bookworm, and the daemon runs in
  simulator mode and serves the UI. Its dependencies are glibc only.
* The 64-bit pi-gen image builds, and its contents were booted under systemd in
  a container with `hm-sim` on the serial port: `heatermeter.txt` is applied,
  and the daemon connects and serves the UI. It has not booted on a Pi yet.
* The 32-bit pi-gen image (Pi Zero W, Pi 1, A+) boots in QEMU's `raspi1ap`
  machine limited to 240 MB: the daemon, NetworkManager and Tailscale run with
  about 130 MB to spare. QEMU has no wifi or HeaterMeter board, and needs
  `initcall_blacklist=bcm2835_power_driver_init`.
* The web UI was checked at desktop and phone (390 px) widths, in light and
  dark themes.

Not yet verified on a real Raspberry Pi with a HeaterMeter board:

* the serial port on `/dev/serial0`
* avrdude `linuxspi` flashing
* NetworkManager wifi control: access point, captive portal, joining a network
* the `heatermeter.txt` boot settings on a real SD card (parsing and
  redaction are unit tested)
* the armv7 build (CI builds it)
