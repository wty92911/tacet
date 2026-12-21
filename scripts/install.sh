#!/usr/bin/env bash
set -euo pipefail

# Tacet macOS installer — installs /Applications/Tacet.app and ~/.local/bin/tacet,
# then prints the interactive 3-option pre-request onboarding guide (`tacet setup`).

REPO="wty92911/tacet"
CLI_DIR="${HOME}/.local/bin"
APP_DEST="/Applications/Tacet.app"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "Error: Tacet currently supports macOS 14+ only." >&2
  exit 1
fi

echo "==> Installing Tacet (Claude Network Guard for macOS)..."

# If run from a local git checkout, build & install directly; otherwise clone to a temp dir.
if [[ -f "./Cargo.toml" && -f "./Makefile" && -d "./macos" ]]; then
  SRC_DIR="$(pwd)"
  CLEANUP_DIR=""
else
  if ! command -v cargo >/dev/null 2>&1 || ! command -v swift >/dev/null 2>&1; then
    echo "Error: Building from source requires Rust (https://rustup.rs) and Xcode Command Line Tools (xcode-select --install)." >&2
    echo "Tip: You can also download a pre-built Tacet.app from https://github.com/${REPO}/releases" >&2
    exit 1
  fi
  CLEANUP_DIR="$(mktemp -d)"
  trap 'rm -rf "${CLEANUP_DIR}"' EXIT
  echo "==> Cloning https://github.com/${REPO}.git ..."
  git clone --depth 1 "https://github.com/${REPO}.git" "${CLEANUP_DIR}/tacet"
  SRC_DIR="${CLEANUP_DIR}/tacet"
fi

(
  cd "${SRC_DIR}"
  make install-macos
)

echo ""
echo "✓ Installed ${APP_DEST} and ${CLI_DIR}/tacet"
if [[ ":${PATH}:" != *":${CLI_DIR}:"* ]]; then
  echo "  Note: Add ${CLI_DIR} to your PATH:"
  echo "    export PATH=\"${CLI_DIR}:\$PATH\""
fi

echo ""
open "${APP_DEST}" || true
"${CLI_DIR}/tacet" setup || true
