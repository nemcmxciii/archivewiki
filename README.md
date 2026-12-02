# ArchiveWiki

ArchiveWiki is a native macOS app for running one or more independent DokuWiki sites locally. It bundles DokuWiki and a
static PHP runtime, so you don't need to install PHP, a database server, Electron, or Node. Reading and editing your local
wiki works offline; online updates, extension downloads, and email delivery depend on internet/network access.

**Requirements:** Apple silicon (arm64) and macOS 12 or later.

## Contents

- [Install and build](#easiest-double-click)
- [Dependency integrity](#dependency-integrity)
- [How it works](#how-it-works)
- [Access and passwords](#access-and-passwords)
- [Genealogy](#genealogy)
- [Bundled plugins](#bundled-plugins)
- [Backups](#backups)
- [Snapshots](#snapshots-integrity-checking)
- [App lock](#app-lock-optional)
- [Local security](#private-local-address)
- [Starter content](#starter-structure)
- [Search](#search)
- [Quick capture](#quick-capture)
- [Theme](#theme-and-dark-mode)
- [Branding](#branding)
- [Updates](#updates)
- [Development and validation](#development-and-validation)
- [Notes](#notes)

## Easiest: double-click
Double-click **Build ArchiveWiki.command**. It checks for Apple's command line tools and Rust (offering to install Rust),
builds `dist/ArchiveWiki.app` + `dist/ArchiveWiki.dmg`, and offers to copy the app to /Applications.
(If macOS blocks the .command because it was downloaded, right-click it → Open.)

## Ready-made .dmg without building locally
Push this folder to a GitHub repo; `.github/workflows/build.yml` builds the .dmg on an Apple-silicon runner
(Actions → Build ArchiveWiki → Run workflow → download the artifact). Open the downloaded .dmg and drag ArchiveWiki.app to
Applications. Apps built this way are downloaded, so macOS will quarantine them: right-click → Open the first time, or run
`xattr -dr com.apple.quarantine /Applications/ArchiveWiki.app`.
Removing that prompt entirely needs an Apple Developer ID certificate and notarization (a paid Apple developer account).

## Build manually (on the Mac)
```bash
xcode-select --install                                   # once
curl https://sh.rustup.rs -sSf | sh                      # once, if Rust isn't installed
./scripts/bundle.sh
open "dist/ArchiveWiki.app"
```
Optional: put a 1024×1024 `assets/icon.png` in place before bundling for an app icon.
DokuWiki comes from `vendor/dokuwiki.tar` (release "Mort" 2026-07-14c, requires PHP 8.2+). To use a different release,
update the pinned version and checksum, replace that tar (top folder `dokuwiki/`), and delete `resources/dokuwiki`.
If the tar is absent, the script downloads the release pinned in `dependencies.lock`.
Dev run: `./scripts/fetch-deps.sh && cargo run --locked`.

## Dependency integrity

`dependencies.lock` pins the build-time DokuWiki and PHP versions and their GitHub
Release SHA-256 digests. The vendored DokuWiki tar has its own checksum in
`dependencies.sha256`. Build and runtime update paths verify archives before
extraction. To update the bundled versions, build/publish the desired PHP release,
update the version and matching GitHub asset digest in `dependencies.lock`, refresh
the vendored DokuWiki tar and `dependencies.sha256` when changing DokuWiki, then run
the validation workflow before merging. `PHP_VERSION`, `PHP_URL`, `PHP_SHA256`,
`DOKUWIKI_VERSION`, and `DOKUWIKI_SHA256` support explicit build-time overrides;
`ARCHIVEWIKI_PHP_SHA256` and `ARCHIVEWIKI_DOKUWIKI_SHA256` support runtime updater
overrides.

## How it works
- `Contents/Resources/{php,dokuwiki}` ship inside the .app (pristine, read-only).
- ArchiveWiki prepares the local PHP and DokuWiki files before showing its welcome screen, so first launch or an update may take a
  little time. The context-aware screen offers **Create your first wiki** or **Import a backup** on first launch; afterwards it
  adapts to the local profiles to continue with the active wiki, open another, resume setup, create, or import. Opening a wiki
  prompts for sign-in only if its access policy requires it. Hosted DokuWiki sites are not supported.
- The first setup opens DokuWiki's wizard. It creates an administrator account and lets you choose who can read and edit. After setup, ArchiveWiki removes `install.php` and applies offline-friendly defaults (no DokuWiki update check, plain `doku.php?id=` URLs). Home offers simple starting steps. **Wiki pages and media live in each profile's `wiki/data/` folder.**
- **File → Manage Wikis** lets you create, import, switch, and rename wikis, or delete an inactive custom wiki. Deletion permanently removes that wiki's pages and settings, but keeps its existing backup archives in Documents. The built-in Default Wiki is protected, and you must switch away from a wiki before deleting it. Renaming also updates its backup folder. Only one wiki is open at a time; switching reopens the app, and each wiki has separate DokuWiki login sessions and recent pages.
- The original wiki remains at `~/Library/Application Support/ArchiveWiki/wiki/`; additional profile data is stored under `~/Library/Application Support/ArchiveWiki/wikis/`. App-wide preferences and the PHP runtime are shared.
- Upgrades (new bundled DokuWiki version) overwrite program files but never existing files in `data/`.
- PHP runs as `php -S 127.0.0.1:47631` (falls back to a free port) with 4 workers, behind `router.php`, which blocks
  `data/ conf/ bin/ inc/ vendor/`, dotfiles, and non-loopback Host headers. While ArchiveWiki is running, its
  one-time DokuWiki password-reset links can also be opened in an external browser; only the reset endpoint and
  narrowly scoped reset-page assets are allowed without the app's per-launch session.
- Same-origin pop-up windows (including DokuWiki's media manager) open inside ArchiveWiki; external links open in your default browser. Downloads go to `~/Downloads`.
- Home starts with quick-note, create/open-by-title, and archive-search actions, followed by recent pages and a directory
  of wiki sections. The recent-pages area offers first-use shortcuts; its list is stored on this Mac, kept separate for
  each wiki, and can be cleared there. A page title opens an existing page without editing it.
- An always-visible in-app toolbar provides **Back**, **Forward** and **Refresh**. Menus: Edit (copy/paste), View (Home,
  Back/Forward, Refresh), File (Manage Wikis, Print, **Back Up & Restore**, Show Wiki Folder).
- Logs: `php-server.log` in the Application Support folder.

## Access and passwords

DokuWiki requires an administrator account during setup, even if ordinary reading does not require a password. Its setup
wizard offers three access policies:

- **Open Wiki:** anyone using ArchiveWiki on this Mac can read, edit, and upload without signing in.
- **Public Wiki:** anyone can read; registered users must sign in to edit or upload. This is the recommended option for
  password-free reading with protected editing.
- **Closed Wiki:** only registered users can read, edit, and upload.

Open Wiki also permits anonymous edits and uploads; use it only if that is intentional.
These policies control access inside DokuWiki; ArchiveWiki still listens only on this Mac, not on the local network or
the public internet. Password-reset email links open in the default browser only while ArchiveWiki is running. Email
delivery itself depends on the wiki's mail configuration.

## Genealogy
The **ArchiveWiki Genealogy** plugin (`vendor/plugins/awgenealogy`, copied into your wiki like the other bundled plugins) adds:
- a **quick-add form** on the Genealogy start page: create a person with a name and optionally add dates, places, and source citations; a searchable local directory finds people by name, dates or places;
- **Family Group sheets**: a form for two parents or partners, partnership type and details, children, sources, and research notes. Each parent/partner can be assigned a father/mother role in the ancestor chart, or kept as a family-only link. Child relationships can be marked biological, adoptive, step, foster, guardian, or other/uncertain. Search for existing people to link their pages; choose **Clear person selection** to start a new person. Multiple Family Groups can represent multiple partnerships for one person;
- **automatic family connections** on person pages: linked Family Group sheets show that person's parents or partners, children, and siblings, so relatives are easy to discover without manually maintaining a second list. People the current reader cannot access are shown as private;
- a **person block** (`<person> ... </person>`) on each person's page: name, sex, born / birthplace, died / deathplace, `father`, `mother`
  (page names, resolved like links in the same section) and `living`. Birth and death facts can each carry a source citation; citations appear on the person page and can include a record, archive, page number, or URL;
- a **guided ancestor form**: `{{pedigree>genealogy:jane_doe}}` (add `?4` for a different number of generations). It shows one generation at a time, keeps progress across steps, and lets you save partial work. It lists the
  person, parents, grandparents, great-grandparents and 2nd great-grandparents one generation after another, so it flows vertically
  and works in a narrow window. Every person has name, born, birthplace, died, place of death, source citations, and a **Living** checkbox.
  Search for and select existing relatives to link them without changing their person pages, or enter a new name to create a page. Type a name to unlock the next generation, then press **Save changes**. One save validates everything first and applies nothing if
  something is wrong, then creates pages for new people, links selected existing people as father or mother, and updates anyone you edited.
New person pages include the form automatically; `genealogy:chart` has a person picker, and the Genealogy start page has a searchable people directory.
`genealogy:families:start` is the Family Groups workspace.
- an **Ancestor tree** view (the link above the form, or `?tree`): the traditional landscape chart with the standard numbering (1 = root, 2 = father,
  3 = mother, 2n / 2n+1 = parents of n), still editable with **+ add** and ✎. The **Descendants** view follows children in Family Groups and person-page parent links, labels non-biological relationships, and stops safely at repeated links. `?redact` hides living people's names in either tree view.
  `genealogy:chart_blank` is a blank tree to print and fill in by hand.
- printing (⌘P): the form prints as three columns of compact cards; the tree prints on one landscape page.
Who may save follows DokuWiki's permissions. Person details stay in the page's `<person>` block, so no second structured-data store is needed.
Fact citations are free-text fields (up to 500 characters), not a normalized source catalog; they can identify a record, archive, page number, or URL.
**Living:** a person with a death date, or born more than 110 years ago, is saved as
not living. Otherwise the checkbox decides, and it starts ticked for the person and their parents and unticked for older generations,
so you will not share someone who may still be alive by mistake. The ancestor chart follows only father and mother links. Descendant charts use Family Groups for partners and children, so one person can appear in multiple partnerships. Changing a Family Group's relationship type does not automatically remove existing father/mother links from person pages. Family Group and chart saves reject parent links that would create circular ancestry.

## Bundled plugins
These third-party DokuWiki plugins ship inside the app and are copied into your wiki once, on first launch (or the first launch after
updating to a version that adds them), only if you don't already have them: **struct** + **sqlite** (structured data), **bureaucracy**
(forms), **move** (rename/move pages, updating links), **tag** + **pagelist**, **include**, **wrap** and **gallery**.
ArchiveWiki also bundles **awgenealogy** and **awportfolio**: Genealogy adds the features described above, and Portfolio renders
the residential-history and credential tables on your profile. The app upgrades these two ArchiveWiki plugins only when their files
exactly match a known, unmodified earlier bundled version. Removing a plugin is respected (it isn't re-added), and a plugin you
installed or locally changed is not overwritten. Later plugin updates come through DokuWiki's Extension Manager (needs internet)
or a new ArchiveWiki release.
Not bundled on purpose: *dw2pdf* (adds ~45 MB; use File → Print → Save as PDF instead) and *graphviz* (needs the separate `dot` program).
Sources and licenses: `THIRD_PARTY_NOTICES.md`. The plugin versions are untested against this exact DokuWiki release, so check
Admin → Extension Manager after the first launch.

## Backups
- For everyday use, open **File → Back Up & Restore**:
  - **Back Up Now** saves a copy of the active wiki's pages, media, and settings as a zip in `~/Documents/ArchiveWiki Backups/`. Additional wikis use a named subfolder there; the existing default wiki keeps using the original folder.
  - **Back Up Automatically (Daily)** is on by default for each wiki. It runs while the app is open and keeps the newest 10 automatic backups per wiki.
  - **Restore from Backup…** lets you choose a backup zip. It checks the file, rejects unsafe paths and
  symbolic links, asks you to confirm, saves your current wiki as a `pre-restore` backup, stages the archive, then replaces `data/`
  and `conf/` together before restarting the server. If staging or replacement fails, the previous folders are put back.
  (The data and configuration that were replaced are kept with that wiki's profile until the next restore.)
- Older automatic backups are removed; manual and safety backups made before updates/restores are never deleted automatically.
- **Snapshots & Verification (Advanced)** is for checking file integrity with checksums; it is optional for everyday backups. Snapshots can also be restored.
- Backups are plain zips on your own disk; turn on FileVault if you want them encrypted at rest.

## App lock (optional)
File → **Require Touch ID or Password** turns it on (it tests the prompt first, so you can't lock yourself out). When on:
- the window stays hidden at launch until macOS confirms you (Touch ID, Apple Watch, or your login password);
- **Lock Now** (⇧⌘L) hides the window and asks again to come back;
- **Lock After Inactivity** (5 / 15 / 30 minutes, default 15, or Never) locks after that long without keyboard or mouse input
  anywhere on the Mac, and also after the Mac has been asleep. "Never" means the lock applies only at launch and Lock Now.
- Cancelling the prompt offers *Try Again* or *Quit*. If the Mac can't authenticate at all (no login password set), you're told and can
  choose *Open Anyway*.

What it does **not** do: it doesn't encrypt anything. The wiki's files stay readable to anyone who can read your user account's files
(turn on FileVault for that), and backups are plain zips. It keeps people out of the *window*, e.g. when you step away.
The prompt comes from a small helper (`helper/auth.swift`) built into the app by `scripts/bundle.sh`.

## Snapshots (integrity checking)
**File → Back Up & Restore → Snapshots & Verification (Advanced) → Create Archive Snapshot…** saves `~/Documents/ArchiveWiki Snapshots/ArchiveWiki-snapshot-<time>.zip` for the default wiki, or a named subfolder for another wiki: its `data/` and `conf/`
(pages, older revisions, media, settings; no caches), plus `MANIFEST.sha256` (a SHA-256 for every file) and `SNAPSHOT.txt`
(when, app/DokuWiki/PHP versions, file count). The zip's own checksum is saved beside it as `<name>.zip.sha256`.
**Verify Snapshot…** in the same submenu safely stages a snapshot and recomputes every hash, reporting changed, missing or unexpected files.
You can also verify with no ArchiveWiki at all: unzip, then run `shasum -a 256 -c MANIFEST.sha256` inside the folder.
A snapshot is also a valid backup: *Restore from Backup…* accepts it.

What this proves, and what it doesn't: it detects accidental damage and any later change to the files, *if you trust the checksums*.
The manifest travels inside the zip, so someone who could rewrite both the files and the manifest could fake a clean result. For real
tamper-evidence, keep a copy of the zip's `.sha256` file (or its one-line hash) somewhere separate, such as a printout, an email to yourself,
or another drive. Snapshots are plain, unencrypted zips.

## Private local address
The wiki server only listens on 127.0.0.1, and each launch generates a random secret. The app window presents it once and
receives a session cookie; other requests without that cookie get "Forbidden", except for the narrowly scoped password-reset
flow described above. This is a guard against other software on your Mac reaching the wiki, not against someone who has full
access to your account.

## Starter structure
On first run ArchiveWiki adds, only where nothing exists yet: a start page and sidebar; Journal, Family history, Portfolio
(a unified profile with separate residential / employment / credential record pages) and Reference sections;
page templates for Family history and Journal (new pages in those sections start from them); and a friendlier "page not found" message.
ArchiveWiki refreshes a starter page only when it still matches the previous built-in version, so your edits are preserved.
Missing starter pages may be added when a future release updates the starter content.

## Portfolio

The **Portfolio** section is a private, local profile for keeping a short professional headline, introduction, skills,
location, work experience, education, credentials, and residential history together on one page. Use the profile page's
edit action to replace its example overview; add experience, credentials, and address records directly in their profile
sections. Saved records are listed in tables in their matching sections, with links to each full record. Residential
history shows only each address and its move-in/move-out dates; Education & Credentials shows the credential/program,
school/issuer, earned/completed date, and expiration/renewal date when present. Existing profile records remain saved in
the local wiki and are not published online.
When upgrading from an earlier layout (Inbox, People, Records, Field Manual), pages from the old layout are removed only if you never
edited them; anything you changed stays where it is.

The local WEB Bible includes the standard 66 books plus 15 Deuterocanonical books or sections from the public-domain
WEB Updated 2024 edition. The Greek Esther and Daniel are provided as clearly labeled complete editions alongside the
standard WEB versions. These chapter pages are added only when missing; existing pages and personal study notes are
left untouched.

## Search
**View → Search Archive** (⌘K) jumps to the wiki's search box (or to the search page if the current page has none). Search stays inside the app:
ArchiveWiki deliberately does *not* add your pages to macOS Spotlight, because Spotlight would show page titles and text outside the app
window, even while the app lock is on.

## Quick capture
- **File → New Note** (⇧⌘N) opens DokuWiki's editor on a new, timestamped page in the Journal (`journal:note_<date>_<time>`); rename or move it later.
- **File → Today's Journal Entry** (⇧⌘J) opens today's page in the Journal (`journal:<date>`) in the editor, from the journal template.
- The Journal page includes short prompts organized by category. Choose **Use this prompt** to open today's entry with the prompt added to the editor, or save your own prompts under a category. Custom prompts are stored locally in this Mac's browser storage and kept separate for each wiki.
- **Global shortcut ⌃⌥⌘N** does the same as New Note even while another app is in front (toggle in the File menu). If macOS or another
  app already uses that combination, it's silently skipped. While the app is locked, the shortcut does nothing.
- Opening a note navigates the window, so any unsaved edit on the current page is left to DokuWiki's draft autosave.

## Theme and dark mode
- **DOS graphical theme:** ArchiveWiki styles DokuWiki through its existing `conf/userstyle.css` injection. The blue workspace,
  gray panels, square controls, compact monospace UI, and white document area do not change DokuWiki's page, search, editing,
  navigation, or plugin behavior. The stylesheet uses a centralized DOS-inspired palette and requires no network resources.
- **Dark mode:** follows macOS by default. **View → Appearance** lets you force *Light* or *Dark*. It's done in CSS (the page is
  colour-inverted, images are left alone, and the header uses `logo_dark.png`), so it covers every page and plugin, but a few
  colours can look slightly different from a hand-tuned dark theme. Printing keeps DokuWiki's normal print styling.
- If you replace the header logo with your own, delete the `html ... #dokuwiki__header .logo img { content: url(...) }` lines in
  `conf/userstyle.css` so the dark-mode swap doesn't put ArchiveWiki's logo back.

## Branding
The ArchiveWiki logo (disc + wordmark) replaces DokuWiki's header logo, and the disc replaces the browser-tab icon (`data/media/wiki/logo.png`, `favicon.ico`,
`apple-touch-icon.png`, plus a small rule in `conf/userstyle.css`). It is installed once and never overwrites files you
already have there. The wordmark is part of the logo image, so the wiki title text is hidden visually (kept for screen readers); delete the `ArchiveWiki branding v2` rule in `conf/userstyle.css` to show the title text again. To use a different logo, upload your own `wiki:logo.png` (or `.svg`) in DokuWiki's media manager.
The app icon comes from `assets/icon.png`; the wiki branding files are in `assets/branding/`.

## Updates
- On launch (at most once per 24 h) ArchiveWiki checks DokuWiki's `stable` VERSION and the newest PHP patch release over HTTPS. Offline or failing checks are silent.
- If a newer release exists you get a dialog: **Update / Later / Skip This Version**. Nothing happens without your click.
- On Update: it downloads the official release, unpacks and verifies it, writes a pre-update zip to the active wiki's backup folder
  (data + conf), stops PHP, applies the files (never overwriting existing `data/` files, removing files listed in DokuWiki's
  `deleted.files`), restarts and reloads. If applying fails, the previous program files are restored automatically.
- **PHP** works the same way (dialog → confirm), but stays within your installed minor line (e.g. 8.3.x → 8.3.y), so DokuWiki
  compatibility isn't put at risk. A running copy lives in `Application Support/ArchiveWiki/runtime/php`; the signed .app is never modified.
  The new build must run, report the expected version and include every extension the current build has. After swapping it in, ArchiveWiki
  restarts the server and confirms DokuWiki answers; if not, it switches back to the previous PHP (`php.prev`) automatically.
  Moving to a new PHP *line* (e.g. 8.3 → 8.4) is deliberately manual: publish that PHP line with the **Build PHP** workflow,
  update the pinned version and SHA-256 in `dependencies.lock`, then rebuild the app.
- Only one update is applied at a time: if both are available, DokuWiki goes first and PHP is offered on the next check.
- **ArchiveWiki → Check for Updates…** runs a check on demand; **Check for Updates Automatically** turns the launch check off/on.
- Updates live in Application Support, so they persist; a rebuilt app with an older bundled DokuWiki or PHP will not downgrade them.
- Installed plugins/templates are kept, but after a big release check them in Admin → Extension Manager for compatibility.
- DokuWiki and PHP update archives are checked against the SHA-256 digest published in their GitHub release metadata before extraction,
  then checked for expected versions and runtime requirements. Downloads also use HTTPS.

## Development and validation

From the repository root on a supported Mac:

```bash
bash scripts/fetch-deps.sh
php scripts/test-genealogy.php
php scripts/test-awportfolio.php
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
bash scripts/test-router.sh
resources/php -l src/router.php
bash scripts/bundle.sh
```

`scripts/test-genealogy.php` checks the Genealogy workflows, and `scripts/test-awportfolio.php` checks Portfolio record summaries.
`scripts/test-router.sh` exercises the loopback router's normal session protection and password-reset exception. The build workflow
runs these checks before packaging. The bundled router is compiled into the app, so source changes do not affect an already-installed copy:
rebuild the `.app`/`.dmg` and replace the old app to use them.

## Notes
- Plugins/templates can be installed from the DokuWiki admin UI or by dropping them in `wiki/lib/plugins/`.
- For an existing open wiki, enable DokuWiki ACLs in its configuration and set up user and ACL files (`conf/users.auth.php`
  and `conf/acl.auth.php`) before restricting access. New wikis can select their access policy in the setup wizard.
- PHP: a static build made by the **Build PHP** workflow (static-php-cli, 8.3 line, includes `pdo_sqlite` for the sqlite/struct plugins).
  The build script downloads the pinned version from this repo's Releases. Run the workflow to publish a newer build, then update
  `dependencies.lock` to select it. The repo must be public for the app and build script to download the release.
- The app is ad-hoc signed, which is fine for a locally built app. If you copy it to another Mac, right-click → Open.
