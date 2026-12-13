#!/usr/bin/env bash
# Run the real PHP publish-job scripts against an offline mock GitHub CLI.
set -euo pipefail
SOURCE="$(cd "$(dirname "$0")/.." && pwd)"
FIXTURE="$(mktemp -d "${TMPDIR:-/tmp}/archivewiki-release.XXXXXX")"
trap 'rm -rf "$FIXTURE"' EXIT
cd "$FIXTURE"

# Extract actual workflow run blocks rather than maintaining a second copy.
ruby -ryaml -e '
  steps = YAML.load_file(ARGV[0])["jobs"]["publish"]["steps"]
  {"Verify release archive checksum" => "verify.sh", "Create, verify, and publish a new PHP dependency release" => "publish.sh"}.each do |name, path|
    step = steps.find { |entry| entry["name"] == name }
    abort("Missing release gate: #{name}") unless step && step["run"]
    File.write(path, step["run"])
  end
' "$SOURCE/.github/workflows/build-php.yml"
mkdir bin
if ! command -v sha256sum >/dev/null 2>&1; then
  cat > bin/sha256sum <<'SH'
#!/bin/sh
exec shasum -a 256 "$@"
SH
  chmod +x bin/sha256sum
fi
cat > bin/gh <<'PY'
#!/usr/bin/env python3
import hashlib
import json
import os
from pathlib import Path
import sys

args = sys.argv[1:]
scenario = os.environ["SCENARIO"]
tag = "php-" + os.environ["PHP_VERSION"]
sha = os.environ["GITHUB_SHA"]
api = "repos/" + os.environ["GITHUB_REPOSITORY"]
filename = tag + "-cli-macos-aarch64.tar.gz"
draft = Path("draft-created")
published = Path("published")

def emit(value):
    print(json.dumps(value))

if args[:2] == ["release", "create"]:
    assert args[2:5] == [tag, "release-assets/" + filename, "release-assets/" + filename + ".sha256"]
    assert args[args.index("--target") + 1] == sha and "--draft" in args and "--latest=false" in args
    assert not draft.exists()
    draft.touch()
elif args[:2] == ["api", api + "/git/matching-refs/tags/" + tag]:
    if scenario == "existing-tag" or (draft.exists() and scenario in ("tag-created", "moved-tag")):
        emit([{"ref": "refs/tags/" + tag, "object": {"type": "commit", "sha": sha if scenario == "tag-created" else "f" * 40}}])
    else:
        emit([])
elif args[:2] == ["api", "--paginate"]:
    assert args[2] == api + "/releases?per_page=100"
    if scenario == "api-error":
        sys.exit(23)
    if draft.exists() or scenario == "existing-draft":
        emit([{"id": 42, "tag_name": tag, "draft": True,
               "target_commitish": "f" * 40 if scenario == "wrong-target" else sha}])
    else:
        emit([])
elif args[:2] == ["api", api + "/releases/42/assets"]:
    assert draft.exists()
    assets = []
    for name in (filename, filename + ".sha256"):
        digest = hashlib.sha256(Path("release-assets", name).read_bytes()).hexdigest()
        assets.append({"name": name, "state": "uploaded", "digest": "sha256:" + digest})
    if scenario == "digest-mismatch":
        assets[0]["digest"] = "sha256:" + "0" * 64
    elif scenario == "sidecar-mismatch":
        assets[1]["digest"] = "sha256:" + "0" * 64
    emit(assets)
elif args[:3] == ["api", "--method", "PATCH"]:
    assert args[3:] == [api + "/releases/42", "-F", "draft=false", "-f", "make_latest=false"]
    assert draft.exists() and not published.exists()
    published.touch()
    emit({"tag_name": tag, "draft": False})
else:
    raise AssertionError(f"Unexpected mock GitHub command: {args!r}")
PY
chmod +x bin/gh
export PATH="$FIXTURE/bin:$PATH"
export GITHUB_REPOSITORY=fixture/archivewiki GITHUB_SHA=1234567890abcdef1234567890abcdef12345678
export PHP_VERSION=8.3.37 PHP_SOURCE_SHA256="$(printf '%064d' 0)" SPC_VERSION=3.0.0 SPC_SHA256="$(printf '%064d' 0)"
for SCENARIO in success tag-created existing-tag existing-draft api-error wrong-target digest-mismatch sidecar-mismatch moved-tag; do
  export SCENARIO
  mkdir -p "$FIXTURE/$SCENARIO/release-assets"
  cd "$FIXTURE/$SCENARIO"
  archive="php-$PHP_VERSION-cli-macos-aarch64.tar.gz"
  printf 'mock verified runtime' > "release-assets/$archive"
  (cd release-assets && sha256sum "$archive" > "$archive.sha256")
  export EXPECTED_SHA256="$(awk '{print $1}' "release-assets/$archive.sha256")"
  bash "$FIXTURE/verify.sh" >/dev/null
  if bash "$FIXTURE/publish.sh" > publish.log 2>&1; then
    [[ "$SCENARIO" == success || "$SCENARIO" == tag-created ]] || { echo "Unexpected release success: $SCENARIO" >&2; exit 1; }
    test -f published
  else
    if [[ "$SCENARIO" == success || "$SCENARIO" == tag-created ]]; then
      cat publish.log >&2; exit 1
    fi
    test ! -e published
  fi
  echo "Release gate: $SCENARIO passed."
done

# A sidecar mismatch or additional artifact must fail before publication.
printf 'wrong\n' > "release-assets/$archive.sha256"
if bash "$FIXTURE/verify.sh" > verify.log 2>&1; then
  echo 'Accepted a mismatched release checksum' >&2; exit 1
fi
(cd release-assets && sha256sum "$archive" > "$archive.sha256" && touch extra)
if bash "$FIXTURE/verify.sh" > verify.log 2>&1; then
  echo 'Accepted an unexpected release asset' >&2; exit 1
fi
echo 'PHP release publication checks passed.'
