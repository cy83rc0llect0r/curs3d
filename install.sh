#!/bin/sh
# curs3d installer: downloads the release binary for this machine, checks its
# SHA-256 and installs it. Linux only (x86_64, aarch64).
#
#   curl -fsSL https://raw.githubusercontent.com/amirreza.nazarizadeh/curs3d/main/install.sh | sh
#
# Options (environment variables):
#   CURS3D_VERSION  version to install, e.g. 0.1.0 (default: latest release)
#   CURS3D_BIN_DIR  install directory (default: ~/.local/bin)
set -eu

REPO="amirreza.nazarizadeh/curs3d"
BIN_DIR="${CURS3D_BIN_DIR:-$HOME/.local/bin}"

say() { printf 'curs3d-install: %s\n' "$*"; }
die() { printf 'curs3d-install: error: %s\n' "$*" >&2; exit 1; }
need() { command -v "$1" >/dev/null 2>&1 || die "'$1' is required"; }

need uname; need tar; need mkdir; need chmod
if command -v curl >/dev/null 2>&1; then
  fetch() { curl -fsSL "$1" -o "$2"; }
elif command -v wget >/dev/null 2>&1; then
  fetch() { wget -q "$1" -O "$2"; }
else
  die "curl or wget is required"
fi
if command -v sha256sum >/dev/null 2>&1; then
  sha() { sha256sum "$1" | cut -d' ' -f1; }
elif command -v shasum >/dev/null 2>&1; then
  sha() { shasum -a 256 "$1" | cut -d' ' -f1; }
else
  die "sha256sum or shasum is required"
fi

[ "$(uname -s)" = "Linux" ] || die "curs3d is Linux-only (it uses inotify and /proc)"
case "$(uname -m)" in
  x86_64|amd64)  TARGET="x86_64-unknown-linux-gnu" ;;
  aarch64|arm64) TARGET="aarch64-unknown-linux-gnu" ;;
  *) die "unsupported CPU architecture: $(uname -m)" ;;
esac

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT INT TERM

if [ -n "${CURS3D_VERSION:-}" ]; then
  BASE="https://github.com/$REPO/releases/download/v${CURS3D_VERSION#v}"
else
  BASE="https://github.com/$REPO/releases/latest/download"
fi
ARCHIVE="curs3d-$TARGET.tar.gz"

say "downloading $ARCHIVE"
fetch "$BASE/$ARCHIVE" "$TMP/$ARCHIVE" || die "download failed: $BASE/$ARCHIVE"
fetch "$BASE/$ARCHIVE.sha256" "$TMP/$ARCHIVE.sha256" || die "checksum download failed"

EXPECTED="$(cut -d' ' -f1 "$TMP/$ARCHIVE.sha256")"
ACTUAL="$(sha "$TMP/$ARCHIVE")"
[ "$EXPECTED" = "$ACTUAL" ] || die "checksum mismatch (expected $EXPECTED, got $ACTUAL)"

tar -xzf "$TMP/$ARCHIVE" -C "$TMP"
mkdir -p "$BIN_DIR"
cp "$TMP/curs3d-$TARGET/curs3d" "$BIN_DIR/curs3d"
chmod 755 "$BIN_DIR/curs3d"

say "installed $("$BIN_DIR/curs3d" --version) to $BIN_DIR/curs3d"
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) say "note: $BIN_DIR is not in your PATH" ;;
esac
