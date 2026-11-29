#!/bin/sh
# Bring up the local pagr dev server and seed test users.
# Generates secrets and keys on first run into ./.data (gitignored).
set -eu
cd "$(dirname "$0")"

MAS_IMAGE=ghcr.io/element-hq/matrix-authentication-service:1.30.0
SYNAPSE_IMAGE=ghcr.io/element-hq/synapse:v1.166.0
TEST_PASSWORD=pagr-test-pass

# Run Synapse as the invoking user so .data stays writable on Linux
# (Docker Desktop on macOS hides ownership; CI runners don't).
PAGR_UID=$(id -u)
PAGR_GID=$(id -g)
export PAGR_UID PAGR_GID

if [ ! -f .data/mas/config.yaml ]; then
  mkdir -p .data/mas .data/synapse
  secret=$(openssl rand -hex 32)

  # MAS: keep only the generated secrets block, everything else from our template.
  docker run --rm "$MAS_IMAGE" config generate 2>/dev/null \
    | awk '/^secrets:/{on=1} /^passwords:/{on=0} on' > .data/mas/secrets.yaml
  sed "s/__MAS_SECRET__/$secret/" mas.yaml.tmpl > .data/mas/config.yaml
  cat .data/mas/secrets.yaml >> .data/mas/config.yaml
  rm .data/mas/secrets.yaml

  # Synapse: write our config first; `generate` then only adds the signing key
  # and log config it finds missing.
  sed "s/__MAS_SECRET__/$secret/" homeserver.yaml.tmpl > .data/synapse/homeserver.yaml
  docker run --rm -v "$PWD/.data/synapse:/data" \
    -e SYNAPSE_SERVER_NAME=pagr.test -e SYNAPSE_REPORT_STATS=no \
    -e UID="$PAGR_UID" -e GID="$PAGR_GID" \
    "$SYNAPSE_IMAGE" generate >/dev/null
fi

# --directory also runs the friend-code directory (built from this repo).
if [ "${1:-}" = "--directory" ]; then
  docker compose --profile directory up -d --build --wait
else
  docker compose up -d --wait
fi

for user in alice bob carol; do
  docker compose run --rm --no-deps mas \
    manage register-user --config /config/config.yaml --yes \
    --ignore-password-complexity --password "$TEST_PASSWORD" "$user" \
    >/dev/null 2>&1 || true
done

echo "pagr dev server: http://localhost:18008 (accounts: http://localhost:18080)"
echo "test users: alice, bob, carol (password: $TEST_PASSWORD, server pagr.test)"
