#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PHP="$ROOT/resources/php"
if [[ ! -x "$PHP" ]]; then PHP="$(command -v php)"; fi

TEMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/archivewiki-drafts.XXXXXX")"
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
printf '<?php\n' > "$WIKI/conf/local.php"
cp "$ROOT/src/router.php" "$TEMP_DIR/router.php"

PORT="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()')"
BASE="http://127.0.0.1:$PORT"
ENDPOINT="$BASE/_archivewiki/drafts"
COOKIE="$TEMP_DIR/cookies"
request() { curl --silent --show-error --fail --cookie "$COOKIE" --cookie-jar "$COOKIE" "$@"; }
start() {
  ARCHIVEWIKI_TOKEN="$1" "$PHP" -n -S "127.0.0.1:$PORT" -t "$WIKI" "$TEMP_DIR/router.php" >> "$TEMP_DIR/server.log" 2>&1 &
  SERVER_PID=$!
  for _ in $(seq 1 50); do
    if curl --silent --output /dev/null "$BASE/doku.php"; then break; fi
    sleep 0.1
  done
}
stop() {
  kill "$SERVER_PID"
  wait "$SERVER_PID" 2>/dev/null || true
  SERVER_PID=""
}

start test-drafts-launch
test "$(curl --silent --output /dev/null --write-out '%{http_code}' "$ENDPOINT")" = 403
curl --silent --show-error --fail --cookie-jar "$COOKIE" "$BASE/doku.php?aw=test-drafts-launch" >/dev/null
test "$(request "$ENDPOINT")" = '[]'
request "$BASE/doku.php?do=edit&id=journal:quick_note" > "$TEMP_DIR/editor"
grep -q 'id="edbtn__save"' "$TEMP_DIR/editor"
test "$(request "$ENDPOINT" --data 'id=journal:quick_note&prefix=.&suffix=&date=0' --data-urlencode 'wikitext=A thought written just before leaving.')" = '{"saved":true}'
request "$ENDPOINT" --data 'id=journal:quick_note&release=1' >/dev/null
stop
start test-drafts-relaunch
rm "$COOKIE"
curl --silent --show-error --fail --cookie-jar "$COOKIE" "$BASE/doku.php?aw=test-drafts-relaunch" >/dev/null
test "$(request "$ENDPOINT")" = '["journal:quick_note"]'
request "$BASE/doku.php?do=draft&id=journal:quick_note" > "$TEMP_DIR/recovered"
grep -q 'A thought written just before leaving.' "$TEMP_DIR/recovered"
request "$BASE/doku.php" --data 'id=journal:quick_note&do%5Brecover%5D=Recover&date=0' --data-urlencode 'wikitext=A thought written just before leaving.' > "$TEMP_DIR/editor"
grep -q 'id="edbtn__save"' "$TEMP_DIR/editor"
test ! -e "$WIKI/data/pages/journal/quick_note.txt"
request "$BASE/doku.php" --data 'id=journal:quick_note&do%5Bcancel%5D=Cancel' >/dev/null
test "$(request "$ENDPOINT")" = '[]'

# Save should publish the page and remove the recovery draft.
request "$ENDPOINT" --data 'id=journal:quick_note&prefix=.&suffix=&date=0' --data-urlencode 'wikitext=Finish this note.' >/dev/null
request "$BASE/doku.php" --data 'id=journal:quick_note&do%5Bsave%5D=Save&prefix=.&suffix=&date=0' --data-urlencode 'wikitext=Finish this note.' >/dev/null
grep -q 'Finish this note.' "$WIKI/data/pages/journal/quick_note.txt"
test "$(request "$ENDPOINT")" = '[]'
stop

echo "Draft persistence, recovery, and cleanup checks passed."
