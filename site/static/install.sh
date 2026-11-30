#!/bin/sh
# Install pagr: chat in the terminal.
#
#   curl -fsSL https://pagr.chat/install.sh | sh
#
# Downloads the latest release binary for your system from GitHub, checks its
# SHA-256, and puts it in ~/.local/bin (or $PAGR_INSTALL_DIR). When there is no
# prebuilt binary for your system, it builds from source with Cargo instead.
# Source: https://github.com/allocmemory/pagr

set -eu

REPO="https://github.com/allocmemory/pagr"

say() { printf '%s\n' "$*"; }
fail() { printf 'pagr install: %s\n' "$*" >&2; exit 1; }
has() { command -v "$1" >/dev/null 2>&1; }

target() {
  os=$(uname -s)
  arch=$(uname -m)
  case "$arch" in
    arm64 | aarch64) arch=aarch64 ;;
    x86_64 | amd64) arch=x86_64 ;;
    *) return 1 ;;
  esac
  case "$os" in
    Darwin) printf '%s-apple-darwin' "$arch" ;;
    Linux) printf '%s-unknown-linux-gnu' "$arch" ;;
    *) return 1 ;;
  esac
}

sha256() {
  if has sha256sum; then sha256sum "$1" | cut -d' ' -f1
  elif has shasum; then shasum -a 256 "$1" | cut -d' ' -f1
  else fail "need sha256sum or shasum to check the download"
  fi
}

from_cargo() {
  if ! has cargo; then
    say "There's no prebuilt pagr for this system yet, so it has to be built"
    say "from source, and that needs Rust. Install Rust from https://rustup.rs,"
    say "open a new terminal, and run this installer again."
    exit 1
  fi
  say "Building pagr from source with Cargo. This takes a few minutes."
  cargo install --locked --git "$REPO" pagr
  say ""
  say "Done. Run: pagr"
}

main() {
  has curl || fail "need curl"
  has tar || fail "need tar"

  if ! t=$(target); then
    from_cargo
    return
  fi

  dir="${PAGR_INSTALL_DIR:-$HOME/.local/bin}"
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT

  url="$REPO/releases/latest/download/pagr-$t.tar.gz"
  say "Downloading pagr for $t"
  if ! curl -fsL -o "$tmp/pagr.tar.gz" "$url" ||
     ! curl -fsL -o "$tmp/pagr.tar.gz.sha256" "$url.sha256"; then
    from_cargo
    return
  fi

  want=$(cut -d' ' -f1 < "$tmp/pagr.tar.gz.sha256")
  got=$(sha256 "$tmp/pagr.tar.gz")
  [ "$want" = "$got" ] || fail "checksum mismatch, refusing to install (expected $want, got $got)"

  tar -xzf "$tmp/pagr.tar.gz" -C "$tmp"
  [ -f "$tmp/pagr" ] || fail "the download didn't contain a pagr binary"
  mkdir -p "$dir"
  mv "$tmp/pagr" "$dir/pagr"
  chmod 755 "$dir/pagr"

  say "Installed pagr to $dir/pagr"
  case ":$PATH:" in
    *":$dir:"*) say "Run: pagr" ;;
    *)
      say ""
      say "$dir isn't on your PATH yet. Add this line to your shell profile:"
      say "  export PATH=\"$dir:\$PATH\""
      say "Then open a new terminal and run: pagr"
      ;;
  esac
}

# Everything runs from here, so a cut-off download never runs half a script.
main "$@"
