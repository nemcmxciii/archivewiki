#!/usr/bin/env bash
# Exercise the bundled DokuWiki search-tools script and ArchiveWiki's search
# enhancements against synthetic markup in a non-persistent, invisible WKWebView.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"
TEMP="$(mktemp -d "${TMPDIR:-/tmp}/archivewiki-search-webkit.XXXXXXXX")"
trap 'rm -rf -- "$TEMP"' EXIT

tar xOf vendor/dokuwiki.tar dokuwiki/lib/scripts/jquery/jquery.min.js > "$TEMP/jquery.js"
tar xOf vendor/dokuwiki.tar dokuwiki/lib/scripts/search.js > "$TEMP/core-search.js"
cp src/search-ui.js "$TEMP/search-ui.js"
cat > "$TEMP/index.html" <<'EOF'
<!doctype html><html lang="en"><head><meta charset="UTF-8">
<script src="jquery.js"></script>
<script>
window.DokuCookie = { getValue: () => "off", setValue: () => {} };
window.LANG = { search_toggle_tools: "Search tools" };
window.JSINFO = { ACT: "search" };
window.fetch = () => Promise.resolve({ok: true, json: async () => [{id: "journal:family", title: "Family story"}]});
</script>
<script src="core-search.js"></script>
<script src="search-ui.js"></script>
<script>document.addEventListener("DOMContentLoaded", labelArchiveSearch);</script>
<style>
body { max-width: 340px; }
* { box-sizing: border-box; }
.advancedOptions .toggle ul { position: absolute; display: none; }
.advancedOptions .toggle.open ul { display: block; }
</style></head><body>
<header id="dokuwiki__header"><div id="dokuwiki__sitetools">
<form id="dw__search" class="search" role="search"><div class="no">
<input id="qsearch__in" name="q"><button type="submit">Search</button><div id="qsearch__out"></div>
</div></form></div></header>
<main id="dokuwiki__content"><form class="search-results-form"><fieldset class="search-form">
<input name="q" value="family"><button type="submit">Search</button>
<div class="advancedOptions" style="display: none" aria-hidden="true">
<div class="toggle" aria-haspopup="true"><div class="current">Any namespace</div><ul aria-expanded="false">
<li class="active">Any namespace</li><li><a href="/doku.php?do=search&amp;q=family+%40journal">journal (3)</a></li>
</ul></div>
<div class="toggle" aria-haspopup="true"><div class="current">Sort by hits</div><ul aria-expanded="false">
<li class="active">Sort by hits</li><li><a href="/doku.php?do=search&amp;q=family&amp;srt=mtime">Sort by last modified</a></li>
</ul></div>
</div></fieldset></form>
<div class="search_quickresult"><h2>Matching pagenames:</h2><ul class="search_quickhits">
<li><a class="wikilink1" title="journal:family" href="/doku.php?id=journal%3Afamily">family</a></li></ul></div>
<div class="nothing">Nothing was found.</div>
</main></body></html>
EOF
xcrun swiftc -swift-version 5 -module-cache-path "$TEMP/modules" scripts/test-genealogy-webkit.swift -o "$TEMP/test"
"$TEMP/test" "$TEMP" "$ROOT/scripts/test-search-webkit.js"
