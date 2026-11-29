#!/bin/sh
# Stop the dev server. Pass --wipe to also delete its database and generated keys.
set -eu
cd "$(dirname "$0")"
if [ "${1:-}" = "--wipe" ]; then
  docker compose --profile directory down -v
  rm -rf .data
else
  docker compose --profile directory down
fi
