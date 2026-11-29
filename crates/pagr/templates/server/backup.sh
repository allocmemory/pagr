#!/bin/sh
# Back up the pagr server into ./backups, keeping 30 days.
# Nightly at 03:15:  crontab -e   then add:
#   15 3 * * * /path/to/this/folder/backup.sh >> /path/to/this/folder/backups/backup.log 2>&1
# Copy ./backups somewhere off this machine too (rclone, rsync, a bucket).
set -eu
cd "$(dirname "$0")"
stamp=$(date +%Y%m%d-%H%M%S)
mkdir -p backups

# Databases (accounts, rooms, messages).
docker compose exec -T postgres pg_dumpall -U postgres | gzip > "backups/postgres-$stamp.sql.gz"

# Config, signing keys and uploaded media.
tar czf "backups/files-$stamp.tar.gz" synapse mas Caddyfile compose.yml postgres-init.sql

# Friend codes: stopped for a moment so the SQLite copy is consistent.
if docker compose ps --status running --services | grep -qx directory; then
  docker compose stop directory >/dev/null
  docker compose cp directory:/data/directory.db "backups/directory-$stamp.db" >/dev/null || true
  docker compose start directory >/dev/null
fi

find backups -type f -mtime +30 -delete
echo "backup $stamp done"
