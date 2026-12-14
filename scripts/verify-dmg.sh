#!/usr/bin/env bash
# Release gate: inspect the actual mounted disk image, not only the staging app.
set -euo pipefail

if [[ $# -ne 4 && $# -ne 5 ]]; then
  echo "Usage: bash scripts/verify-dmg.sh PATH VERSION BUILD SOURCE_COMMIT [TRUSTED_STAGED_APP]" >&2
  exit 1
fi
dmg="$1"
version="$2"
build="$3"
commit="$4"
staged="${5:-}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
. "$ROOT/dependencies.lock"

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
for dir in "$app" "$app/Contents" "$app/Contents/MacOS" "$app/Contents/Resources" "$app/Contents/Resources/dokuwiki"; do
  [[ -d "$dir" && ! -L "$dir" ]] || fail "missing or linked app directory: $dir"
done
[[ -f "$plist" && ! -L "$plist" ]] || fail 'missing or linked Info.plist'
plutil -lint "$plist" >/dev/null
plist_value() { /usr/libexec/PlistBuddy -c "Print :$1" "$plist"; }
[[ "$(plist_value CFBundleIdentifier)" == app.archivewiki.desktop ]] || fail 'incorrect bundle identifier'
[[ "$(plist_value CFBundleShortVersionString)" == "$version" ]] || fail 'incorrect bundle version'
[[ "$(plist_value CFBundleVersion)" == "$build" ]] || fail 'incorrect build version'
[[ "$(plist_value ArchiveWikiSourceCommit)" == "$commit" ]] || fail 'incorrect source commit'
[[ "$(plist_value ArchiveWikiSourceDirty)" == false ]] || fail 'source checkout was not clean'
[[ "$(plist_value LSMinimumSystemVersion)" == 12.0 ]] || fail 'incorrect advertised macOS minimum'
[[ -L "$mountpoint/Applications" ]] || fail 'missing Applications shortcut'
[[ "$(readlink "$mountpoint/Applications")" == /Applications ]] || fail 'incorrect Applications shortcut'

for binary in "$app/Contents/MacOS/archivewiki" "$app/Contents/Resources/php" "$app/Contents/Resources/auth-helper"; do
  [[ -f "$binary" && -x "$binary" && ! -L "$binary" ]] || fail "missing or linked executable: $binary"
  [[ "$(lipo -archs "$binary")" == arm64 ]] || fail "unexpected architecture: $binary"
  minimum="$(vtool -arch arm64 -show-build "$binary" | awk '
    $1 == "cmd" { command = $2 }
    $1 == "minos" || (command == "LC_VERSION_MIN_MACOSX" && $1 == "version") { print $2 }
  ')"
  [[ "$minimum" =~ ^[0-9]+\.[0-9]+(\.[0-9]+)?$ ]] &&
    awk -v min="$minimum" 'BEGIN { split(min, p, "."); exit !(p[1] < 12 || (p[1] == 12 && p[2] == 0 && p[3] == 0)) }' ||
    fail "unexpected minimum macOS version: $binary ($minimum)"
done
codesign --verify --deep --strict --verbose=2 "$app"

doku_version_file="$app/Contents/Resources/dokuwiki/VERSION"
[[ -f "$doku_version_file" && ! -L "$doku_version_file" ]] || fail 'missing or linked DokuWiki VERSION'
[[ "$(awk 'NR == 1 {print $1}' "$doku_version_file")" == "$LOCKED_DOKUWIKI_VERSION" ]] || fail 'incorrect bundled DokuWiki version'

guide="$app/Contents/Resources/ArchiveWiki User Guide.html"
[[ -f "$guide" && ! -L "$guide" ]] || fail 'missing or linked offline user guide'
cmp -s "$guide" "$ROOT/docs/USER_GUIDE.html" || fail 'offline user guide differs from the checked-in source output'

if [[ -n "$staged" ]]; then
  # CI provides its own trusted, freshly built app. Compare all regular paths
  # and file bytes before checking the trusted PHP runtime. Without this arg
  # the verifier never executes software from the downloaded disk image.
  python3 - "$app" "$staged" <<'PY'
import filecmp
import os
from pathlib import Path
import stat
import sys

def onerror(error):
    raise error

def inventory(root):
    if not stat.S_ISDIR(root.lstat().st_mode):
        raise ValueError(f"not a regular app directory: {root}")
    paths = {}
    for folder, dirs, files in os.walk(root, followlinks=False, onerror=onerror):
        for name in dirs + files:
            path = Path(folder) / name
            mode = path.lstat().st_mode
            if not (stat.S_ISDIR(mode) or stat.S_ISREG(mode)):
                raise ValueError(f"unsupported app entry: {path}")
            paths[path.relative_to(root)] = (stat.S_ISDIR(mode), path)
    return paths

actual = inventory(Path(sys.argv[1]))
expected = inventory(Path(sys.argv[2]))
if actual.keys() != expected.keys():
    raise SystemExit("ERROR: Mounted app file listing differs from staged app")
for relative, (is_dir, path) in actual.items():
    expected_dir, expected_path = expected[relative]
    if is_dir != expected_dir or (not is_dir and not filecmp.cmp(path, expected_path, shallow=False)):
        raise SystemExit(f"ERROR: Mounted app differs from staged app: {relative}")
PY
  php="$staged/Contents/Resources/php"
  [[ "$("$php" -n -r 'echo PHP_VERSION;')" == "$LOCKED_PHP_VERSION" ]] || fail 'incorrect bundled PHP version'
  "$php" -n -r '
      foreach (explode(",", "xml,dom,mbstring,zlib,session,pdo_sqlite,sqlite3,ctype,gd,curl,openssl") as $module) {
          if (!extension_loaded($module)) { fwrite(STDERR, "Missing PHP extension: $module\n"); exit(1); }
      }
      if (!function_exists("mb_ereg") || (new PDO("sqlite::memory:"))->query("SELECT 1")->fetchColumn() != 1) exit(1);
  ' || fail 'bundled PHP runtime requirements not met'
fi
echo "Verified ArchiveWiki $version ($build), commit $commit, arm64 disk image and app signature."
