#!/usr/bin/env bash
# Derive release metadata from Cargo.toml and allocate an Apple-compatible build number.
set -euo pipefail
cd "$(dirname "$0")/.."

version="$(awk '
  /^[[:space:]]*\[/ { package = ($0 ~ /^[[:space:]]*\[package\][[:space:]]*(#.*)?$/) }
  package && /^[[:space:]]*version[[:space:]]*=/ {
    if ($0 !~ /^[[:space:]]*version[[:space:]]*=[[:space:]]*"[^"]+"[[:space:]]*(#.*)?$/) {
      print "invalid version"
      next
    }
    sub(/^[[:space:]]*version[[:space:]]*=[[:space:]]*"/, "")
    sub(/"[[:space:]]*(#.*)?$/, "")
    print
  }
' Cargo.toml)"
[[ "$version" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] || {
  echo "ERROR: Cargo.toml must specify a release version in MAJOR.MINOR.PATCH form" >&2
  exit 1
}

case "${1:-version}" in
  version)
    printf '%s\n' "$version"
    ;;
  artifact)
    printf 'ArchiveWiki-v%s-macOS-arm64.dmg\n' "$version"
    ;;
  build)
    if [[ "${GITHUB_ACTIONS:-}" == true ]]; then
      # GitHub increments run numbers for each new workflow run and attempt
      # numbers for reruns. CI reserves the zero third component.
      [[ "${GITHUB_RUN_NUMBER:-}" =~ ^[1-9][0-9]{0,3}$ &&
         "${GITHUB_RUN_ATTEMPT:-}" =~ ^[1-9][0-9]?$ ]] || {
        echo "ERROR: GitHub run number and attempt do not fit CFBundleVersion" >&2
        exit 1
      }
      printf '%s.%s.0\n' "$GITHUB_RUN_NUMBER" "$GITHUB_RUN_ATTEMPT"
    else
      # Each local checkout has an increasing sequence. The nonzero third
      # component distinguishes local development builds from CI releases.
      python3 - <<'PY'
from pathlib import Path
import fcntl
import os
import stat

try:
    Path("build").mkdir(exist_ok=True)
    directory = os.open("build", os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        descriptor = os.open("local-build-sequence", os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW | os.O_NONBLOCK,
                             0o600, dir_fd=directory)
    finally:
        os.close(directory)
except OSError as error:
    raise SystemExit(f"ERROR: Could not open a safe local build sequence: {error}") from None
with os.fdopen(descriptor, "r+", encoding="ascii") as state:
    metadata = os.fstat(state.fileno())
    if not stat.S_ISREG(metadata.st_mode) or metadata.st_nlink != 1:
        raise SystemExit("ERROR: Local build sequence must be a regular file with no additional hard links")
    fcntl.flock(state.fileno(), fcntl.LOCK_EX)
    state.seek(0)
    previous = state.read(65)
    if len(previous) > 64:
        raise SystemExit("ERROR: Invalid local build sequence")
    previous = previous.strip()
    if previous and (not previous.isdecimal() or int(previous) < 1):
        raise SystemExit("ERROR: Invalid local build sequence")
    sequence = int(previous or "0") + 1
    major, remainder = divmod(sequence - 1, 100 * 99)
    minor, patch = divmod(remainder, 99)
    if major >= 9999:
        raise SystemExit("ERROR: Local build sequence does not fit CFBundleVersion")
    state.seek(0)
    state.truncate()
    state.write(f"{sequence}\n")
    state.flush()
    os.fsync(state.fileno())
print(f"{major + 1}.{minor}.{patch + 1}")
PY
    fi
    ;;
  *)
    echo "Usage: scripts/version.sh [version|artifact|build]" >&2
    exit 1
    ;;
esac
