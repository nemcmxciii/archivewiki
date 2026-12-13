#!/usr/bin/env bash
# Exercise the actual bundled jQuery/plugin in an invisible WKWebView on macOS.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"
TEMP="$(mktemp -d "${TMPDIR:-/tmp}/archivewiki-genealogy-webkit.XXXXXXXX")"
trap 'rm -rf -- "$TEMP"' EXIT

# Use only synthetic people and family sheets from the existing PHP test. This
# does not open, inspect, or modify the installed application or a personal wiki.
{
    printf '%s\n' '<!doctype html><html lang="en"><head><meta charset="UTF-8"><script src="jquery.js"></script><script>window.DOKU_BASE="/";</script><script src="genealogy.js"></script></head><body>'
    ./resources/php -r 'ob_start(); require "scripts/test-genealogy.php"; ob_end_clean(); echo $newFamilyForm, $newPersonRenderer->doc;'
    printf '%s\n' '</body></html>'
} > "$TEMP/index.html"
tar xOf vendor/dokuwiki.tar dokuwiki/lib/scripts/jquery/jquery.min.js > "$TEMP/jquery.js"
cp vendor/plugins/awgenealogy/script.js "$TEMP/genealogy.js"
xcrun swiftc -swift-version 5 -module-cache-path "$TEMP/modules" scripts/test-genealogy-webkit.swift -o "$TEMP/test"
"$TEMP/test" "$TEMP" "$ROOT/scripts/test-genealogy-webkit.js"
