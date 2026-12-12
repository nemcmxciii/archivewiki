#!/usr/bin/env bash
# Release gate: inspect the actual mounted disk image, not only the staging app.
set -euo pipefail

if [[ $# -ne 4 ]]; then
  echo "Usage: bash scripts/verify-dmg.sh PATH VERSION BUILD SOURCE_COMMIT" >&2
  exit 1
fi
dmg="$1"
version="$2"
build="$3"
commit="$4"

fail() { echo "Installer verification failed: $1" >&2; exit 1; }
[[ "$version" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] || fail 'invalid app version'
[[ "$commit" =~ ^[0-9a-f]{40}$ ]] || fail 'invalid source commit'
test -s "$dmg"
hdiutil verify "$dmg"

mountpoint="$(mktemp -d)"
mounted=0
cleanup() {
  local status=$?
  if (( mounted )); then
    hdiutil detach "$mountpoint" >/dev/null || {
      hdiutil detach -force "$mountpoint" >/dev/null || status=1
    }
  fi
  rmdir "$mountpoint" || status=1
  exit "$status"
}
trap cleanup EXIT
hdiutil attach -readonly -nobrowse -mountpoint "$mountpoint" "$dmg" >/dev/null
mounted=1

app="$mountpoint/ArchiveWiki.app"
plist="$app/Contents/Info.plist"
test -d "$app"
test -f "$plist"
plutil -lint "$plist" >/dev/null
plist_value() { /usr/libexec/PlistBuddy -c "Print :$1" "$plist"; }
[[ "$(plist_value CFBundleIdentifier)" == app.archivewiki.desktop ]] || fail 'incorrect bundle identifier'
[[ "$(plist_value CFBundleShortVersionString)" == "$version" ]] || fail 'incorrect bundle version'
[[ "$(plist_value CFBundleVersion)" == "$build" ]] || fail 'incorrect build version'
[[ "$(plist_value ArchiveWikiSourceCommit)" == "$commit" ]] || fail 'incorrect source commit'
[[ "$(plist_value ArchiveWikiSourceDirty)" == false ]] || fail 'source checkout was not clean'
[[ -L "$mountpoint/Applications" ]] || fail 'missing Applications shortcut'
[[ "$(readlink "$mountpoint/Applications")" == /Applications ]] || fail 'incorrect Applications shortcut'

for binary in "$app/Contents/MacOS/archivewiki" "$app/Contents/Resources/php" "$app/Contents/Resources/auth-helper"; do
  test -x "$binary"
  [[ "$(lipo -archs "$binary")" == arm64 ]] || fail "unexpected architecture: $binary"
done
codesign --verify --deep --strict --verbose=2 "$app"
echo "Verified ArchiveWiki $version ($build), commit $commit, arm64 disk image and app signature."
