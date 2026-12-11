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
page_lock() { "$PHP" -n -r 'echo $argv[1], "/data/locks/", md5($argv[2]), ".lock";' "$WIKI" "$1"; }
start() {
  local launch_token="$1"
  shift
  ARCHIVEWIKI_TOKEN="$launch_token" "$PHP" -n "$@" -S "127.0.0.1:$PORT" -t "$WIKI" "$TEMP_DIR/router.php" >> "$TEMP_DIR/server.log" 2>&1 &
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

# Match the desktop app's named profile configuration. Router requests must use this session too.
PROFILE_PRELOAD="$TEMP_DIR/session.php"
printf '<?php\ndefine("DOKU_SESSION_NAME", "DwaDraftProfileTest");\n' > "$PROFILE_PRELOAD"
start test-drafts-launch -d "auto_prepend_file=$PROFILE_PRELOAD"
test "$(curl --silent --output /dev/null --write-out '%{http_code}' "$ENDPOINT")" = 403
curl --silent --show-error --fail --cookie-jar "$COOKIE" "$BASE/doku.php?aw=test-drafts-launch" >/dev/null
test "$(request "$ENDPOINT")" = '[]'
request "$BASE/doku.php?do=edit&id=journal:quick_note" > "$TEMP_DIR/editor"
grep -q 'id="edbtn__save"' "$TEMP_DIR/editor"
test "$(request "$ENDPOINT" --data 'id=journal:quick_note&prefix=.&suffix=&date=0' \
  --data-urlencode 'wikitext='$'====== Family recipe ======\n\n**A thought** written just before leaving.\n\n===== Next steps =====\n\n  * Finish verification.[[:reference:reading_plan|Reading plan]]\n  * Try <nowiki>**literal**</nowiki> [[unfinished\n\n{{tag>journal}}')" = '{"saved":true}'
grep -q $'\tDwaDraftProfileTest\t' "$COOKIE"
test "$(grep -c $'\tDokuWiki\t' "$COOKIE")" = 0
LOCK="$(page_lock journal:quick_note)"
test -f "$LOCK"

# A different browser session cannot release this lock, and a separate page remains locked.
OWNING_COOKIE="$COOKIE"
COOKIE="$TEMP_DIR/other-cookies"
request "$BASE/doku.php?aw=test-drafts-launch" >/dev/null
request "$ENDPOINT" --data 'id=journal:quick_note&release=1' >/dev/null
test -f "$LOCK"
request "$BASE/doku.php?do=edit&id=journal:another_note" >/dev/null
OTHER_LOCK="$(page_lock journal:another_note)"
test -f "$OTHER_LOCK"
COOKIE="$OWNING_COOKIE"
request "$ENDPOINT" --data 'id=journal:quick_note&release=1' >/dev/null
test ! -f "$LOCK"
test -f "$OTHER_LOCK"
stop
start test-drafts-relaunch -d "auto_prepend_file=$PROFILE_PRELOAD"
rm "$COOKIE"
curl --silent --show-error --fail --cookie-jar "$COOKIE" "$BASE/doku.php?aw=test-drafts-relaunch" >/dev/null
test "$(request "$ENDPOINT")" = '["journal:quick_note"]'
request "$ENDPOINT?details=1" | python3 -c '
import json, sys
data = json.load(sys.stdin)
assert data["sectok"] == ""
[draft] = data["drafts"]
assert draft["id"] == "journal:quick_note"
assert draft["title"] == "Family recipe"
assert draft["excerpt"] == (
    "A thought written just before leaving. Next steps Finish verification. Reading plan Try **literal** [[unfinished"
)
assert draft["editedAt"] > 0
'
request "$BASE/doku.php?do=draft&id=journal:quick_note" > "$TEMP_DIR/recovered"
grep -q 'Family recipe' "$TEMP_DIR/recovered"
request "$BASE/doku.php" --data 'id=journal:quick_note&aw_continue_draft=1' > "$TEMP_DIR/editor"
grep -q 'id="edbtn__save"' "$TEMP_DIR/editor"
grep -q 'Family recipe' "$TEMP_DIR/editor"
grep -q '\*\*A thought\*\* written just before leaving.' "$TEMP_DIR/editor"
test "$(grep -c $'\tDokuWiki\t' "$COOKIE")" = 0
test ! -e "$WIKI/data/pages/journal/quick_note.txt"
grep -Eq 'name="date"[^>]*value="1"|value="1"[^>]*name="date"' "$TEMP_DIR/editor"
test "$(request "$ENDPOINT" --data 'id=journal:quick_note&prefix=.&suffix=&date=1' \
  --data-urlencode 'wikitext=One more thought before finishing.')" = '{"saved":true}'
request "$BASE/doku.php" --data 'id=journal:quick_note&aw_continue_draft=1' > "$TEMP_DIR/editor"
grep -q 'id="edbtn__save"' "$TEMP_DIR/editor"
grep -q 'One more thought before finishing.' "$TEMP_DIR/editor"
request "$BASE/doku.php" --data 'id=journal:quick_note&do%5Bcancel%5D=Cancel' >/dev/null
test "$(request "$ENDPOINT")" = '[]'

# Save should publish the page and remove the recovery draft.
request "$ENDPOINT" --data 'id=journal:quick_note&prefix=.&suffix=&date=0' --data-urlencode 'wikitext=Finish this note.' >/dev/null
request "$BASE/doku.php" --data 'id=journal:quick_note&do%5Bsave%5D=Save&prefix=.&suffix=&date=0' --data-urlencode 'wikitext=Finish this note.' >/dev/null
grep -q 'Finish this note.' "$WIKI/data/pages/journal/quick_note.txt"
test "$(request "$ENDPOINT")" = '[]'

# A draft started from an older revision opens the native comparison first.
test "$(request "$ENDPOINT" --data 'id=journal:quick_note&prefix=.&suffix=&date=1' \
  --data-urlencode 'wikitext=A version started before the current saved page.')" = '{"saved":true}'
request "$BASE/doku.php" --data 'id=journal:quick_note&aw_continue_draft=1' > "$TEMP_DIR/compare"
grep -q 'The saved page changed after this draft started.' "$TEMP_DIR/compare"
grep -q 'name="do\[recover\]"' "$TEMP_DIR/compare"
grep -q 'A version started before the current saved page.' "$TEMP_DIR/compare"
grep -q 'Finish this note.' "$WIKI/data/pages/journal/quick_note.txt"
stop

printf '<?php\n$conf["useacl"] = 1;\n$conf["authtype"] = "authplain";\n' > "$WIKI/conf/local.php"
printf '* @ALL 0\n* @user 8\n' > "$WIKI/conf/acl.auth.php"
password_hash="$("$PHP" -n -r 'echo password_hash("draft-fixture", PASSWORD_BCRYPT);')"
printf 'alice:%s:Alice Test:alice@example.invalid:user\nbob:%s:Bob Test:bob@example.invalid:user\n' \
  "$password_hash" "$password_hash" > "$WIKI/conf/users.auth.php"
start test-drafts-auth
COOKIE="$TEMP_DIR/alice-cookies"
request "$BASE/doku.php?aw=test-drafts-auth" >/dev/null
request "$BASE/doku.php" --data 'do=login&u=alice&p=draft-fixture' >/dev/null
alice_token="$(request "$ENDPOINT?details=1" | python3 -c 'import json, sys; print(json.load(sys.stdin)["sectok"])')"
test -n "$alice_token"
test "$(request "$ENDPOINT" --data "id=journal:my_recipe&prefix=.&suffix=&date=0&sectok=$alice_token" \
  --data-urlencode 'wikitext=Only Alice can resume this draft.')" = '{"saved":true}'
test "$(curl --silent --output /dev/null --write-out '%{http_code}' --cookie "$COOKIE" \
  "$BASE/doku.php" --data 'id=journal:my_recipe&aw_continue_draft=1')" = 403
request "$BASE/doku.php" --data "id=journal:my_recipe&aw_continue_draft=1&sectok=$alice_token" > "$TEMP_DIR/alice"
grep -q 'Only Alice can resume this draft.' "$TEMP_DIR/alice"
request "$ENDPOINT" --data "id=journal:my_recipe&release=1&sectok=$alice_token" >/dev/null

COOKIE="$TEMP_DIR/bob-cookies"
request "$BASE/doku.php?aw=test-drafts-auth" >/dev/null
request "$BASE/doku.php" --data 'do=login&u=bob&p=draft-fixture' >/dev/null
bob_token="$(request "$ENDPOINT?details=1" | python3 -c '
import json, sys
data = json.load(sys.stdin)
assert data["drafts"] == []
print(data["sectok"])
')"
test -n "$bob_token"
request "$BASE/doku.php" --data "id=journal:my_recipe&aw_continue_draft=1&sectok=$bob_token" > "$TEMP_DIR/bob"
grep -q 'This draft is no longer available.' "$TEMP_DIR/bob"
! grep -q 'Only Alice can resume this draft.' "$TEMP_DIR/bob"
stop

echo "Draft persistence, recovery, and cleanup checks passed."
