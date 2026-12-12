#!/usr/bin/env bash
# Test version derivation and CI/local build numbering in a disposable checkout.
set -euo pipefail
SOURCE="$(cd "$(dirname "$0")" && pwd)"
FIXTURE="$(mktemp -d "${TMPDIR:-/tmp}/archivewiki-version.XXXXXX")"
trap 'rm -rf "$FIXTURE"' EXIT
cd "$FIXTURE"
mkdir scripts
cp "$SOURCE/version.sh" scripts/
cat > Cargo.toml <<'TOML'
[package]
name = "archivewiki"
version = "3.12.5" # shared release version
[dependencies]
version = "8.9.10"
TOML

[[ "$(bash scripts/version.sh version)" == 3.12.5 ]]
[[ "$(bash scripts/version.sh artifact)" == ArchiveWiki-v3.12.5-macOS-arm64.dmg ]]

[[ "$(GITHUB_ACTIONS=true GITHUB_RUN_NUMBER=123 GITHUB_RUN_ATTEMPT=1 bash scripts/version.sh build)" == 123.1.0 ]]
[[ "$(GITHUB_ACTIONS=true GITHUB_RUN_NUMBER=123 GITHUB_RUN_ATTEMPT=2 bash scripts/version.sh build)" == 123.2.0 ]]
[[ "$(GITHUB_ACTIONS=true GITHUB_RUN_NUMBER=124 GITHUB_RUN_ATTEMPT=1 bash scripts/version.sh build)" == 124.1.0 ]]
if GITHUB_ACTIONS=true GITHUB_RUN_NUMBER=0 GITHUB_RUN_ATTEMPT=1 bash scripts/version.sh build; then
  echo "Accepted an invalid CI build number" >&2; exit 1
fi
test ! -e build/local-build-sequence

unset GITHUB_ACTIONS GITHUB_RUN_NUMBER GITHUB_RUN_ATTEMPT
[[ "$(bash scripts/version.sh build)" == 1.0.1 ]]
[[ "$(bash scripts/version.sh build)" == 1.0.2 ]]
printf '99\n' > build/local-build-sequence
[[ "$(bash scripts/version.sh build)" == 1.1.1 ]]
printf '9900\n' > build/local-build-sequence
[[ "$(bash scripts/version.sh build)" == 2.0.1 ]]

cat > Cargo.toml <<'TOML'
[package]
version = "03.12.5"
TOML
if bash scripts/version.sh version; then
  echo "Accepted an invalid semantic version" >&2; exit 1
fi
echo "Version and build number checks passed."
