#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PHP="$ROOT/resources/php"
if [[ ! -x "$PHP" ]]; then PHP="$(command -v php)"; fi
TEMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/archivewiki-filing.XXXXXX")"
SERVER_PID=""
cleanup() {
  if [[ -n "$SERVER_PID" ]]; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  rm -rf "$TEMP_DIR"
}
trap cleanup EXIT

tar -xf "$ROOT/vendor/dokuwiki.tar" -C "$TEMP_DIR"
WIKI="$TEMP_DIR/dokuwiki"
cp -R "$ROOT/vendor/plugins/move" "$WIKI/lib/plugins/"
printf '<?php\n$conf["useacl"] = 0;\n$conf["updatecheck"] = 0;\n' > "$WIKI/conf/local.php"
mkdir -p "$WIKI/data/pages/journal" "$WIKI/data/pages/reference"
NOTE="note_2026-12-05_090000_102030ab"
printf '====== Family recipe ======\n\nThis note has a useful title.\n' > "$WIKI/data/pages/journal/$NOTE.txt"
# A different page already links to this note before filing.
printf '====== Reference ======\n\n[[journal:%s|Open the recipe]]\n' "$NOTE" > "$WIKI/data/pages/reference/start.txt"
(cd "$WIKI" && "$PHP" -n bin/indexer.php -c >/dev/null)

PORT="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()')"
BASE="http://127.0.0.1:$PORT"
ENDPOINT="$BASE/_archivewiki/note-filing"
COOKIE="$TEMP_DIR/cookies"
ARCHIVEWIKI_TOKEN=filing-fixture "$PHP" -n -S "127.0.0.1:$PORT" -t "$WIKI" "$ROOT/src/router.php" > "$TEMP_DIR/server.log" 2>&1 &
SERVER_PID=$!
for _ in $(seq 1 50); do
  if curl --silent --output /dev/null "$BASE/doku.php"; then break; fi
  sleep 0.1
done

test "$(curl --silent --output /dev/null --write-out '%{http_code}' "$ENDPOINT")" = 403
curl --silent --show-error --fail --cookie-jar "$COOKIE" "$BASE/doku.php?aw=filing-fixture" >/dev/null
request() { curl --silent --show-error --fail --cookie "$COOKIE" "$@"; }

test "$(request "$ENDPOINT?id=journal:$NOTE")" = '{"sections":["reference","genealogy","portfolio"],"token":""}'
request "$ENDPOINT" --data "id=journal:$NOTE&section=reference&sectok=" > "$TEMP_DIR/moved"
test "$(cat "$TEMP_DIR/moved")" = "{\"id\":\"reference:$NOTE\"}"
test ! -e "$WIKI/data/pages/journal/$NOTE.txt"
grep -q '^====== Family recipe ======$' "$WIKI/data/pages/reference/$NOTE.txt"
test "$(request "$ENDPOINT?section=reference")" = "[{\"id\":\"reference:$NOTE\",\"title\":\"Family recipe\"}]"
request "$BASE/doku.php?id=reference:start" | grep "reference.*$NOTE.*Open the recipe" >/dev/null

mkdir -p "$WIKI/data/pages/journal"
printf '====== Occupied destination ======\n' > "$WIKI/data/pages/journal/$NOTE.txt"
test "$(curl --silent --cookie "$COOKIE" --output /dev/null --write-out '%{http_code}' "$ENDPOINT" \
  --data "id=reference:$NOTE&section=journal&sectok=")" = 409
grep -q '^====== Occupied destination ======$' "$WIKI/data/pages/journal/$NOTE.txt"
grep -q '^====== Family recipe ======$' "$WIKI/data/pages/reference/$NOTE.txt"
echo "Note filing preserves titles, content, and wiki links, and refuses to replace an existing page."
