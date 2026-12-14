# Third-party software bundled with ArchiveWiki

ArchiveWiki is a native shell around other people's open-source work. Please keep this notice with any copy you pass on.

| Component | What it is | License | Source |
|---|---|---|---|
| DokuWiki | The wiki engine | GPL-2.0 | https://www.dokuwiki.org |
| PHP (static build) | Runs DokuWiki; built with static-php-cli | PHP License v3.01 (plus the licenses of statically linked libraries) | https://www.php.net, https://github.com/crazywhalecc/static-php-cli |
| World English Bible Updated | Offline Scripture text | Public domain | [eBible.org publisher notice](https://ebible.org/engwebu/copyright.htm) |
| struct | Structured data for pages | GPL-2.0 | https://github.com/cosmocode/dokuwiki-plugin-struct |
| sqlite | SQLite helper (needed by struct) | GPL-2.0 (listed on its DokuWiki extension page; the repository ships no license file) | https://github.com/cosmocode/sqlite |
| bureaucracy | Forms | GPL-2.0 | https://github.com/splitbrain/dokuwiki-plugin-bureaucracy |
| move | Move and rename pages with link updates | GPL-2.0 | https://github.com/michitux/dokuwiki-plugin-move |
| tag | Tagging | GPL-2.0 | https://github.com/dokufreaks/plugin-tag |
| pagelist | Page lists (used by tag) | GPL-2.0 | https://github.com/dokufreaks/plugin-pagelist |
| include | Include pages in pages | GPL-2.0 | https://github.com/dokufreaks/plugin-include |
| wrap | Layout and style blocks | GPL-2.0 | https://github.com/selfthinker/dokuwiki_plugin_wrap |
| ArchiveWiki Genealogy | Family Group Sheets, person records, and legacy chart syntax (written for this project) | GPL-2.0, like the other DokuWiki plugins | `vendor/plugins/awgenealogy` |
| ArchiveWiki Portfolio | Residential-history and credential record tables (written for this project) | GPL-2.0, like the other DokuWiki plugins | `vendor/plugins/awportfolio` |
| gallery | Image galleries | GPL-2.0 | https://github.com/splitbrain/dokuwiki-plugin-gallery |
| zip 9.9.0 | Rust backup ZIP reader (Stored and Deflate) | MIT | https://github.com/zip-rs/zip2 |

Third-party plugin license files (LICENSE or COPYING) are kept inside their folders under `vendor/plugins/`. The ArchiveWiki plugins
are original project code; their GPL-2.0 license is stated above.
Third-party plugins were downloaded from their default branches on 2026-11-17. Each bundled plugin's revision date is listed in its `plugin.info.txt`.

Bundled components retain their own license terms. Redistribution requires reviewing their applicable notices and corresponding-source requirements for the exact versions being distributed, including libraries statically linked into PHP and transitive native dependencies. This list is a starting inventory, not a complete software bill of materials or a legal determination of redistribution compliance.

The original desktop application does not currently declare a project-wide license in this repository. The GPL-2.0 entries above apply to the listed plugins, not automatically to every project file. Public repository visibility alone is not a general license to redistribute or modify original application code. The maintainer should select and document a project license after reviewing dependencies and intended distribution. See [GitHub licensing guidance](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/licensing-a-repository).

## ZIP reader license

The ZIP reader is pinned in `Cargo.toml` and `Cargo.lock`. ArchiveWiki intentionally disables default features and only enables Deflate via the Rust zlib-rs backend; it performs its own private file extraction. The upstream MIT notice follows.

```text
The MIT License (MIT)

Copyright (c) 2014 Mathijs van de Nes

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
