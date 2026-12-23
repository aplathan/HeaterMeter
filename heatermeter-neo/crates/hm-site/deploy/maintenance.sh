#!/usr/bin/env bash
# Back up the site's database: a checked copy in ~/backups/heatermeter, kept
# for 14 days. Run from cron and before every update.
set -euo pipefail
umask 077
cd "$(dirname "$(readlink -f "$0")")"
dir="${BACKUP_DIR:-$HOME/backups/heatermeter}"
name="site-$(date +%F-%H%M%S).db"
mkdir -p "$dir"
trap 'rm -f "$dir/$name.part"; docker compose exec -T site /hm-site forget "/data/$name" >/dev/null 2>&1 || true' EXIT
docker compose exec -T site /hm-site backup "/data/$name"
docker compose cp "site:/data/$name" "$dir/$name.part"
mv "$dir/$name.part" "$dir/$name"
chmod 600 "$dir/$name"
find "$dir" -name 'site-*.db' -mtime +14 -delete
echo "$dir/$name"
