#!/usr/bin/env bash
# Double-click me. Builds ArchiveWiki.app + ArchiveWiki.dmg on this Mac (Apple silicon).
cd "$(dirname "$0")" || exit 1
pause() { echo; read -n1 -r -p "Press any key to close…"; echo; }
fail()  { echo; echo "✗ $1"; pause; exit 1; }

echo "== ArchiveWiki builder =="
[ "$(uname -m)" = "arm64" ] || fail "This build targets Apple silicon (arm64)."

# 1. Xcode command line tools
if ! xcode-select -p >/dev/null 2>&1; then
  echo "Apple's command line tools are needed. A system installer will open."
  xcode-select --install
  fail "Finish that installer, then double-click this file again."
fi

# 2. Python and Rust
command -v python3 >/dev/null 2>&1 || fail "Python 3 is required to verify and extract the dependencies. Install Python 3, then try again."
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
if ! command -v cargo >/dev/null 2>&1; then
  echo "Rust is not installed. It is needed only to build the app (installs to ~/.cargo, no admin rights)."
  read -r -p "Install Rust now from rustup.rs? [y/N] " a
  [ "$a" = "y" ] || [ "$a" = "Y" ] || fail "Cancelled."
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal || fail "Rust install failed."
  . "$HOME/.cargo/env"
fi

# 3. Build
bash scripts/bundle.sh || fail "Build failed. Review the messages above for the failed step."
DMG_NAME="$(bash scripts/version.sh artifact)" || fail "Could not determine the installer filename."

echo
echo "✓ Built:  dist/ArchiveWiki.app   and   dist/$DMG_NAME"
echo "  Checksum: dist/$DMG_NAME.sha256"
read -r -p "Copy ArchiveWiki.app to /Applications now? [y/N] " a
if [ "$a" = "y" ] || [ "$a" = "Y" ]; then
  rm -rf "/Applications/ArchiveWiki.app"
  ditto "dist/ArchiveWiki.app" "/Applications/ArchiveWiki.app" && open "/Applications/ArchiveWiki.app"
else
  open dist
fi
pause
