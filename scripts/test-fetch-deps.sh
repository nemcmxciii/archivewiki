#!/usr/bin/env bash
# Exercise the dependency fetcher offline with small, disposable source archives.
set -euo pipefail
SOURCE="$(cd "$(dirname "$0")" && pwd)"
FIXTURE="$(mktemp -d "${TMPDIR:-/tmp}/archivewiki-fetch.XXXXXX")"
trap 'rm -rf "$FIXTURE"' EXIT
cd "$FIXTURE"
mkdir -p scripts vendor build resources/dokuwiki tools
cp "$SOURCE/fetch-deps.sh" "$SOURCE/extract-dependency.py" scripts/

unset PHP_VERSION PHP_URL PHP_SHA256 ARCHIVEWIKI_REPO DOKUWIKI_VERSION DOKUWIKI_SHA256 TEST_DOWNLOAD_FILE
export TEST_CURL_LOG="$FIXTURE/curl.log" TEST_MARKER="$FIXTURE/stale-executed"
export COPYFILE_DISABLE=1
cat > tools/curl <<'SH'
#!/bin/sh
printf '%s\n' "$*" >> "$TEST_CURL_LOG"
[ -n "${TEST_DOWNLOAD_FILE:-}" ] || exit 19
while [ "$#" -gt 0 ]; do
  if [ "$1" = -o ]; then cp "$TEST_DOWNLOAD_FILE" "$2"; exit; fi
  shift
done
exit 19
SH
chmod +x tools/curl
export PATH="$FIXTURE/tools:$PATH"

digest() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

make_php() {
  printf '#!/bin/sh\n' > php
  printf 'version="%s"\n' "$1" >> php
  cat >> php <<'SH'
case "$2" in
  -r) printf '%s' "$version" ;;
  -m) printf '%s\n' xml dom mbstring zlib session pdo_sqlite sqlite3 ctype gd curl openssl ;;
  *) exit 1 ;;
esac
SH
  tar -czf "$2" php
}

make_doku() {
  local root="$1" version="$2" archive="$3"
  mkdir -p "$root"
  printf '%s "Fixture"\n' "$version" > "$root/VERSION"
  printf 'fixture doku.php\n' > "$root/doku.php"
  tar -cf "$archive" "$root/VERSION" "$root/doku.php"
  rm -rf "$root"
}

run() { bash scripts/fetch-deps.sh > run.log 2>&1 || { cat run.log; exit 1; }; }
reject() {
  if bash scripts/fetch-deps.sh > run.log 2>&1; then
    cat run.log
    echo "Expected dependency fetch to reject: $1" >&2
    exit 1
  fi
}

make_doku dokuwiki 2026-07-14d vendor/dokuwiki.tar
make_doku dokuwiki-2026-07-14d 2026-07-14d build/dokuwiki.tgz
make_php 8.3.37 build/php.tgz
cp vendor/dokuwiki.tar good-vendor.tar
cp build/php.tgz good-php.tgz
VENDOR_HASH="$(digest vendor/dokuwiki.tar)"
DOKU_HASH="$(digest build/dokuwiki.tgz)"
PHP_HASH="$(digest build/php.tgz)"
printf '%s  vendor/dokuwiki.tar\n' "$VENDOR_HASH" > dependencies.sha256
cat > dependencies.lock <<EOF
LOCKED_DOKUWIKI_VERSION=2026-07-14d
LOCKED_DOKUWIKI_SHA256=$DOKU_HASH
LOCKED_PHP_VERSION=8.3.37
LOCKED_PHP_SHA256=$PHP_HASH
EOF

# Existing executable resources and extracted DokuWiki files are not trust roots.
cat > resources/php <<'SH'
#!/bin/sh
touch "$TEST_MARKER"
exit 1
SH
chmod +x resources/php
printf 'stale' > resources/dokuwiki/VERSION
printf 'unexpected' > resources/dokuwiki/extra.php
run
test ! -e "$TEST_MARKER"
test ! -e "$TEST_CURL_LOG"
test ! -e resources/dokuwiki/extra.php
cmp resources/php php
grep -q '^2026-07-14d ' resources/dokuwiki/VERSION

# Recheck the vendored archive even when resources exist.
printf 'tampered' >> vendor/dokuwiki.tar
reject "tampered vendor tar"
grep -q 'SHA-256 verification' run.log
cp good-vendor.tar vendor/dokuwiki.tar
mv dependencies.sha256 saved.sha256
reject "missing vendor digest"
mv saved.sha256 dependencies.sha256

# An invalid PHP archive is never executed. A verified replacement can be
# downloaded, and if it cannot be obtained the build must stop.
printf 'tampered' >> build/php.tgz
reject "wrong cached PHP checksum"
test -s "$TEST_CURL_LOG"
cmp resources/php php
TEST_DOWNLOAD_FILE="$FIXTURE/good-php.tgz" run
cmp build/php.tgz good-php.tgz
test ! -e "$TEST_MARKER"
grep -q -- '^-q --proto =https --proto-redir =https --tlsv1.2 ' "$TEST_CURL_LOG"

# A digest alone does not make an unsupported layout or wrong release acceptable.
mkdir malicious
cp php malicious/php
ln -s /tmp malicious/escape
tar -czf build/php.tgz -C malicious php escape
PHP_SHA256="$(digest build/php.tgz)" reject "PHP archive contains another member"
grep -q 'exactly one regular file' run.log
make_php 8.3.36 build/php.tgz
PHP_SHA256="$(digest build/php.tgz)" reject "PHP version mismatch"
grep -q 'expected 8.3.37' run.log
cp good-php.tgz build/php.tgz

python3 - <<'PY'
import io, tarfile
with tarfile.open("vendor/dokuwiki.tar", "w") as archive:
    entry = tarfile.TarInfo("dokuwiki/../escape")
    entry.size = 1
    archive.addfile(entry, io.BytesIO(b"x"))
PY
printf '%s  vendor/dokuwiki.tar\n' "$(digest vendor/dokuwiki.tar)" > dependencies.sha256
reject "DokuWiki archive has an unsafe path"
grep -q 'Unsafe archive path' run.log
python3 - <<'PY'
import tarfile
with tarfile.open("vendor/dokuwiki.tar", "w") as archive:
    entry = tarfile.TarInfo("dokuwiki/escape")
    entry.type = tarfile.SYMTYPE
    entry.linkname = "/tmp"
    archive.addfile(entry)
PY
printf '%s  vendor/dokuwiki.tar\n' "$(digest vendor/dokuwiki.tar)" > dependencies.sha256
reject "DokuWiki archive contains a symbolic link"
grep -q 'Unexpected DokuWiki archive member' run.log
cp good-vendor.tar vendor/dokuwiki.tar
printf '%s  vendor/dokuwiki.tar\n' "$VENDOR_HASH" > dependencies.sha256

# The official-source fallback is also reusable offline.
mv vendor/dokuwiki.tar saved-vendor.tar
rm -f "$TEST_CURL_LOG"
run
test ! -e "$TEST_CURL_LOG"
mv saved-vendor.tar vendor/dokuwiki.tar

# Explicit overrides bind both the requested version and its known digest even
# with cached output, and a DokuWiki override cannot silently use the vendor tar.
make_doku dokuwiki-2026-07-14e 2026-07-14e build/dokuwiki.tgz
DOKUWIKI_VERSION=2026-07-14e reject "DokuWiki version override with no digest"
grep -q 'Set DOKUWIKI_SHA256' run.log
DOKUWIKI_VERSION=2026-07-14e DOKUWIKI_SHA256="$(digest build/dokuwiki.tgz)" run
grep -q '^2026-07-14e ' resources/dokuwiki/VERSION
make_php 8.3.38 build/php.tgz
PHP_VERSION=8.3.38 PHP_SHA256="$(digest build/php.tgz)" run
grep -q 'PHP 8.3.38' run.log
test ! -e "$TEST_CURL_LOG"
PHP_VERSION=8.3.38 PHP_URL=https://github.com/nemcmxciii/archivewiki/releases/download/php-8.3.37/php-8.3.37-cli-macos-aarch64.tar.gz PHP_SHA256="$(digest build/php.tgz)" reject "conflicting PHP override"
grep -q 'PHP_URL does not match PHP_VERSION' run.log

echo "Dependency integrity checks passed."
