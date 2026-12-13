#!/usr/bin/env bash
# Verify source archives and rebuild the bundled resources for macOS arm64.
set -euo pipefail
cd "$(dirname "$0")/.."
. ./dependencies.lock

fail() { echo "ERROR: $*" >&2; exit 1; }
command -v python3 >/dev/null 2>&1 || fail "Python 3 is required to extract dependency archives safely"
for dir in build resources; do
  [[ ! -L "$dir" ]] || fail "$dir must be a real directory"
  mkdir -p "$dir"
done
WORK="$(mktemp -d build/fetch-deps.XXXXXXXX)"
trap 'rm -rf "$WORK"' EXIT

normalized_digest() {
  [[ "$1" =~ ^[a-fA-F0-9]{64}$ ]] || fail "Invalid SHA-256 digest for $2"
  printf '%s' "$1" | tr '[:upper:]' '[:lower:]'
}

file_digest() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

copy_verified_cache() {
  local cache="$1" digest="$2" destination="$3"
  [[ ! -L "$cache" ]] || fail "Refusing symbolic link at $cache"
  if [[ ! -e "$cache" ]]; then return 1; fi
  [[ -f "$cache" ]] || fail "Expected a regular file at $cache"
  cp "$cache" "$destination" || fail "Could not copy $cache for verification"
  [[ "$(file_digest "$destination")" == "$digest" ]]
}

fetch_archive() {
  local cache="$1" url="$2" digest="$3" destination="$4"
  [[ "$url" == https://* ]] || fail "Dependency downloads must use HTTPS"
  if copy_verified_cache "$cache" "$digest" "$destination"; then
    echo "    verified cached archive $cache"
    return
  fi
  echo "    downloading expected source archive for $cache"
  curl -q --proto '=https' --proto-redir '=https' --tlsv1.2 --connect-timeout 15 --max-time 300 --retry 2 -fsSL "$url" -o "$destination"
  [[ "$(file_digest "$destination")" == "$digest" ]] || fail "Download failed SHA-256 verification"
  # Only publish a new cached archive after verifying its expected digest.
  cp "$destination" "$WORK/cache-update"
  mv -f "$WORK/cache-update" "$cache"
}

echo "==> DokuWiki"
DOKU_EXPECTED_VERSION="${DOKUWIKI_VERSION:-$LOCKED_DOKUWIKI_VERSION}"
DOKU_EXPECTED_DIGEST="$(normalized_digest "${DOKUWIKI_SHA256:-$LOCKED_DOKUWIKI_SHA256}" DokuWiki)"
[[ "$DOKU_EXPECTED_VERSION" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}[a-z]?$ ]] || fail "Invalid DokuWiki version"
if [[ "$DOKU_EXPECTED_VERSION" != "$LOCKED_DOKUWIKI_VERSION" && -z "${DOKUWIKI_SHA256:-}" ]]; then
  fail "Set DOKUWIKI_SHA256 when overriding the DokuWiki version"
fi
if [[ "$DOKU_EXPECTED_VERSION" == "$LOCKED_DOKUWIKI_VERSION" &&
      "$DOKU_EXPECTED_DIGEST" == "$(normalized_digest "$LOCKED_DOKUWIKI_SHA256" 'locked DokuWiki')" &&
      ( -e vendor/dokuwiki.tar || -L vendor/dokuwiki.tar ) ]]; then
  # The vendored tar is a repack of the official release, so it has its own lock.
  VENDOR_DIGEST="$(awk '$2 == "vendor/dokuwiki.tar" && NF == 2 { print $1; count++ } END { if (count != 1) exit 1 }' dependencies.sha256)" || fail "Missing or ambiguous vendored DokuWiki checksum"
  VENDOR_DIGEST="$(normalized_digest "$VENDOR_DIGEST" 'vendored DokuWiki')"
  copy_verified_cache vendor/dokuwiki.tar "$VENDOR_DIGEST" "$WORK/dokuwiki.tar" || fail "vendor/dokuwiki.tar failed SHA-256 verification"
  echo "    verified vendor/dokuwiki.tar"
  DOKU_ROOT=dokuwiki
else
  DOKU_ROOT="dokuwiki-$DOKU_EXPECTED_VERSION"
  fetch_archive build/dokuwiki.tgz \
    "https://github.com/dokuwiki/dokuwiki/releases/download/release-$DOKU_EXPECTED_VERSION/$DOKU_ROOT.tgz" \
    "$DOKU_EXPECTED_DIGEST" "$WORK/dokuwiki.tar"
fi
python3 scripts/extract-dependency.py "$WORK/dokuwiki.tar" "$DOKU_ROOT" "$WORK/dokuwiki"
[[ -f "$WORK/dokuwiki/doku.php" && -f "$WORK/dokuwiki/VERSION" ]] || fail "DokuWiki archive is incomplete"
DOKU_VERSION="$(awk 'NR == 1 { print $1 }' "$WORK/dokuwiki/VERSION")"
[[ "$DOKU_VERSION" == "$DOKU_EXPECTED_VERSION" ]] || fail "DokuWiki archive reports $DOKU_VERSION; expected $DOKU_EXPECTED_VERSION"
echo "    DokuWiki $DOKU_VERSION"

echo "==> static PHP"
PHP_REPO="${ARCHIVEWIKI_REPO:-nemcmxciii/archivewiki}"
PHP_EXPECTED_VERSION="${PHP_VERSION:-$LOCKED_PHP_VERSION}"
PHP_SOURCE="${PHP_URL:-https://github.com/$PHP_REPO/releases/download/php-$PHP_EXPECTED_VERSION/php-$PHP_EXPECTED_VERSION-cli-macos-aarch64.tar.gz}"
PHP_RELEASE_PATTERN='^https://github\.com/([[:alnum:]_.-]+/[[:alnum:]_.-]+)/releases/download/php-([0-9]+\.[0-9]+\.[0-9]+)/php-([0-9]+\.[0-9]+\.[0-9]+)-cli-macos-aarch64\.tar\.gz$'
if [[ "$PHP_SOURCE" =~ $PHP_RELEASE_PATTERN ]]; then
  RELEASE_REPO="${BASH_REMATCH[1]}"
  RELEASE_VERSION="${BASH_REMATCH[2]}"
  [[ "$RELEASE_VERSION" == "${BASH_REMATCH[3]}" ]] || fail "PHP release tag and filename identify different versions"
  [[ -z "${ARCHIVEWIKI_REPO:-}" || "$PHP_REPO" == "$RELEASE_REPO" ]] || fail "PHP_URL does not match ARCHIVEWIKI_REPO"
  [[ -z "${PHP_VERSION:-}" || "$PHP_EXPECTED_VERSION" == "$RELEASE_VERSION" ]] || fail "PHP_URL does not match PHP_VERSION"
  PHP_EXPECTED_VERSION="$RELEASE_VERSION"
  PHP_REPO="$RELEASE_REPO"
elif [[ -z "${PHP_SHA256:-}" || -z "${PHP_VERSION:-}" ]]; then
  fail "Set PHP_VERSION and PHP_SHA256 when PHP_URL does not identify a GitHub PHP release"
fi
[[ "$PHP_EXPECTED_VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "Invalid PHP version"

if [[ -n "${PHP_SHA256:-}" ]]; then
  PHP_EXPECTED_DIGEST="$PHP_SHA256"
elif [[ "$PHP_EXPECTED_VERSION" == "$LOCKED_PHP_VERSION" ]]; then
  # Even a mirror of the default version must serve the pinned archive.
  PHP_EXPECTED_DIGEST="$LOCKED_PHP_SHA256"
else
  PHP_EXPECTED_DIGEST="$(curl -q --proto '=https' --proto-redir '=https' --tlsv1.2 --connect-timeout 15 --max-time 60 -fsSL "https://api.github.com/repos/$PHP_REPO/releases/tags/php-$PHP_EXPECTED_VERSION" | python3 -c '
import json, sys
version = sys.argv[1]
release = json.load(sys.stdin)
name = "php-%s-cli-macos-aarch64.tar.gz" % version
assets = [a for a in release.get("assets", []) if a.get("name") == name]
digest = str(assets[0].get("digest") or "") if len(assets) == 1 else ""
if release.get("tag_name") != "php-" + version or not digest.startswith("sha256:"):
    raise SystemExit("GitHub release does not provide the expected asset digest")
print(digest[7:])' "$PHP_EXPECTED_VERSION")"
fi
PHP_EXPECTED_DIGEST="$(normalized_digest "$PHP_EXPECTED_DIGEST" PHP)"
fetch_archive build/php.tgz "$PHP_SOURCE" "$PHP_EXPECTED_DIGEST" "$WORK/php.tgz"
python3 scripts/extract-dependency.py "$WORK/php.tgz" php "$WORK/php"

# Execute only the freshly extracted, verified PHP. Never trust resources/php, even
# if it is executable and reports the correct version.
chmod 755 "$WORK/php"
xattr -d com.apple.quarantine "$WORK/php" 2>/dev/null || true
PHP_ACTUAL_VERSION="$("$WORK/php" -n -r 'echo PHP_VERSION;')"
[[ "$PHP_ACTUAL_VERSION" == "$PHP_EXPECTED_VERSION" ]] || fail "PHP archive reports $PHP_ACTUAL_VERSION; expected $PHP_EXPECTED_VERSION"
echo "    PHP $PHP_ACTUAL_VERSION"
MODS="$("$WORK/php" -n -m)"
has() { grep -qi "^$1\$" <<<"$MODS"; }
for m in xml dom mbstring zlib session pdo_sqlite sqlite3 ctype; do
  has "$m" || fail "PHP lacks required extension $m"
  echo "    $m ok"
done
for m in gd curl openssl intl; do
  if has "$m"; then echo "    $m ok"; else echo "    note: $m missing (optional)"; fi
done

# Both archives and staged resources are now valid; replace ignored build outputs.
rm -rf resources/dokuwiki resources/php
mv "$WORK/dokuwiki" resources/dokuwiki
mv "$WORK/php" resources/php
echo "Verified dependencies are ready in resources/."
