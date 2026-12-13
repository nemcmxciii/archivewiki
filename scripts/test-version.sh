#!/usr/bin/env bash
# Test version derivation and CI/local build numbering in a disposable checkout.
set -euo pipefail
SOURCE="$(cd "$(dirname "$0")" && pwd)"
FIXTURE="$(mktemp -d "${TMPDIR:-/tmp}/archivewiki-version.XXXXXX")"
trap 'rm -rf "$FIXTURE"' EXIT
cd "$FIXTURE"
mkdir scripts
cp "$SOURCE/version.sh" "$SOURCE/bundle.sh" scripts/
cat > Cargo.toml <<'TOML'
[package]
name = "archivewiki"
version = "3.12.5" # shared release version
[dependencies]
version = "8.9.10"
TOML

equal() { [[ "$1" == "$2" ]] || { echo "Expected $2, got $1" >&2; exit 1; }; }
equal "$(bash scripts/version.sh version)" 3.12.5
equal "$(bash scripts/version.sh artifact)" ArchiveWiki-v3.12.5-macOS-arm64.dmg

equal "$(GITHUB_ACTIONS=true GITHUB_RUN_NUMBER=123 GITHUB_RUN_ATTEMPT=1 bash scripts/version.sh build)" 123.1.0
equal "$(GITHUB_ACTIONS=true GITHUB_RUN_NUMBER=123 GITHUB_RUN_ATTEMPT=2 bash scripts/version.sh build)" 123.2.0
equal "$(GITHUB_ACTIONS=true GITHUB_RUN_NUMBER=124 GITHUB_RUN_ATTEMPT=1 bash scripts/version.sh build)" 124.1.0
if GITHUB_ACTIONS=true GITHUB_RUN_NUMBER=0 GITHUB_RUN_ATTEMPT=1 bash scripts/version.sh build; then
  echo "Accepted an invalid CI build number" >&2; exit 1
fi
test ! -e build/local-build-sequence

unset GITHUB_ACTIONS GITHUB_RUN_NUMBER GITHUB_RUN_ATTEMPT
equal "$(bash scripts/version.sh build)" 1.0.1
equal "$(bash scripts/version.sh build)" 1.0.2
printf '99\n' > build/local-build-sequence
equal "$(bash scripts/version.sh build)" 1.1.1
printf '9900\n' > build/local-build-sequence
equal "$(bash scripts/version.sh build)" 2.0.1

# Refuse stale or malicious links without altering the linked target.
printf '41\n' > sentinel
cp sentinel expected-sentinel
rm build/local-build-sequence
ln -s "$FIXTURE/sentinel" build/local-build-sequence
if bash scripts/version.sh build; then
  echo "Accepted a symlinked local counter" >&2; exit 1
fi
cmp sentinel expected-sentinel
rm build/local-build-sequence
ln sentinel build/local-build-sequence
if bash scripts/version.sh build; then
  echo "Accepted a hardlinked local counter" >&2; exit 1
fi
cmp sentinel expected-sentinel
rm build/local-build-sequence
mv build real-build
ln -s real-build build
if bash scripts/version.sh build; then
  echo "Accepted a symlinked build directory" >&2; exit 1
fi
test ! -e real-build/local-build-sequence
rm build
mv real-build build

mkdir real-dist
ln -s real-dist dist
if bash scripts/bundle.sh > bundle.log 2>&1; then
  echo "Accepted a symlinked output directory" >&2; exit 1
fi
grep -q 'dist must be a real directory' bundle.log
rm dist
mkdir dist
ln -s "$FIXTURE/sentinel" dist/ArchiveWiki-v3.12.5-macOS-arm64.dmg.sha256
if bash scripts/bundle.sh > bundle.log 2>&1; then
  echo "Accepted a symlinked installer checksum" >&2; exit 1
fi
grep -q 'must be a regular file' bundle.log
cmp sentinel expected-sentinel

cat > Cargo.toml <<'TOML'
[package]
version = "03.12.5"
TOML
if bash scripts/version.sh version; then
  echo "Accepted an invalid semantic version" >&2; exit 1
fi
echo "Version and build number checks passed."
