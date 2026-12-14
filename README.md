# ArchiveWiki

ArchiveWiki is a native macOS app for running one or more independent DokuWiki sites locally. It bundles DokuWiki and a
static PHP runtime, so you don't need to install PHP, a database server, Electron, or Node. Reading and editing your local
wiki works offline; online updates, extension downloads, and email delivery depend on internet/network access.

**Requirements:** Apple silicon (arm64) and macOS 12 or later. Normal use does not require developer tools.

## Start here

- [User Guide](docs/USER_GUIDE.md) — step-by-step tasks for new users; in ArchiveWiki use **Help → User Guide (Offline)** or the same link on the startup menu. The bundled, accessible HTML guide opens locally in the default browser without navigating away from your wiki.
- [Installation and updates](docs/INSTALLATION.md) — download, verify, update and recover an installation. For normal use, choose the official permanent GitHub release, not a local development build.
- [Backup and recovery](docs/BACKUP_AND_RECOVERY.md) — protect and restore each separate wiki.
- [Accessibility statement and evaluation](docs/ACCESSIBILITY.md) — features, practical workflows, feedback, standards and known limitations.
- [Security policy](SECURITY.md) — update and privacy guidance and safe vulnerability reporting.
- [Developer guide](docs/DEVELOPMENT.md) and [Contributing](CONTRIBUTING.md) — architecture, tests and releases.
- [Changelog](CHANGELOG.md) and [Third-party notices](THIRD_PARTY_NOTICES.md) — changes and licensing status.

## Contents

- [Install and build](#easiest-double-click)
- [Versioning and releases](#versioning-and-releases)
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
- [Portfolio](#portfolio)
- [WEB Study Bible](#web-study-bible)
- [Search](#search)
- [Quick capture](#quick-capture)
- [Returning to a section](#returning-to-a-section)
- [Theme](#theme-and-dark-mode)
- [Branding](#branding)
- [Updates](#updates)
- [Development and validation](#development-and-validation)
- [Notes](#notes)

## Easiest: double-click
Double-click **Build ArchiveWiki.command**. It checks for Apple's command line tools and Rust, offers to install Rust,
builds `dist/ArchiveWiki.app` and a versioned DMG with its SHA-256 checksum, and offers to copy the app to Applications. If macOS prompts
you about opening a trusted download, follow [Apple's Privacy & Security instructions](https://support.apple.com/en-us/102445).

## Ready-made .dmg without building locally
For the recommended installer, open [the latest ArchiveWiki release](https://github.com/nemcmxciii/archivewiki/releases/latest)
and download the versioned Apple silicon DMG (`ArchiveWiki-vX.Y.Z-macOS-arm64.dmg`) and its matching `.sha256` file.
To verify the download, put both files in the same folder, open Terminal in that folder, and run (replacing the version with
the exact one you downloaded):

```bash
shasum -a 256 -c ArchiveWiki-v0.6.0-macOS-arm64.dmg.sha256
```

Continue only when the checksum reports `OK`. Quit any running copy of ArchiveWiki, open the DMG, drag the app to
**Applications**, and choose **Replace** if prompted. Open the app from Applications to apply any wiki migrations.
Existing wiki pages, media, and backups live outside the app bundle. Make an up-to-date backup before replacing the app.

For development or testing, choose a successful run of [Build ArchiveWiki in GitHub Actions](https://github.com/nemcmxciii/archivewiki/actions/workflows/build.yml),
download the **ArchiveWiki-vX.Y.Z-macOS-arm64** artifact, and extract the ZIP. The run page identifies the tested commit and
lists the artifact ZIP's SHA-256 digest; the extracted DMG has its own checksum sidecar. These workflow artifacts expire.
Permanent GitHub Releases are preferred for installing or retaining a specific published version.

GitHub builds are ad-hoc signed, not Apple Developer ID signed or notarized. If macOS prompts you about a trusted download,
follow [Apple's instructions](https://support.apple.com/en-us/102445).

## Build manually (on the Mac)
Building requires Xcode command line tools, Rust, and Python 3 for verified dependency extraction.
```bash
xcode-select --install                                   # once
curl https://sh.rustup.rs -sSf | sh                      # once, if Rust isn't installed
./scripts/bundle.sh
open "dist/ArchiveWiki.app"
```
The repository includes a green text-mode 1024×1024 app icon at `assets/icon.png`. Replace it with a custom 1024×1024 PNG
before bundling to use a different app icon; rerunning the branding generator restores the built-in version.
DokuWiki comes from `vendor/dokuwiki.tar` (release "Mort" 2026-07-14d, requires PHP 8.2+). To use a different release,
update the pinned version and checksum and replace that tar (top folder `dokuwiki/`).
If the tar is absent, the script downloads the release pinned in `dependencies.lock`.
For a safe, isolated debug run, use the [development guide](docs/DEVELOPMENT.md). Do not run against your only personal archive.

## Versioning and releases

ArchiveWiki uses [Semantic Versioning](https://semver.org/) with the package version in `Cargo.toml` as the source of truth.
The same version is recorded in the macOS bundle's `CFBundleShortVersionString`, used in the installer filename, and must
match the release tag `vX.Y.Z`. The macOS build number distinguishes successive builds of the same version and CI reruns. In GitHub Actions it is
`RUN_NUMBER.RUN_ATTEMPT.0`. A local checkout maintains a separate increasing sequence with a nonzero third component.
The signed Info.plist also records the source Git commit and whether it had uncommitted changes; CI installers require a clean checkout.
Major, minor, and patch increments represent incompatible changes, compatible features, and fixes respectively; the
current 0.x line is still under active development. See [CHANGELOG.md](CHANGELOG.md) for release history.

Maintainer release process:

1. Update the package version and Cargo lockfile and add a changelog entry. Submit the changes in a pull request to `main`.
2. Wait for **ArchiveWiki dependency review**, **ArchiveWiki validation**, and **ArchiveWiki build** to pass, with the branch
   up to date. Merge the pull request; never bypass the required checks or push directly to `main`.
3. Fetch the updated `main` and create the matching version tag on its tested commit (for example, `v0.6.0`).
   Push only that tag. The tag build runs validation again and verifies that the source is on `main` and the tag matches
   the package version.
4. Build verification mounts the candidate read-only and compares its files with the trusted staged app, including
   the pinned PHP and DokuWiki runtime requirements. Confirm the release workflow succeeded and that GitHub Releases
   contains the versioned DMG and its SHA-256 checksum. Verify the downloaded DMG, install it, and check the app's version
   and primary workflows.

Versioned ArchiveWiki application releases are immutable after publication. If a release needs correction, increment the version
and publish a new release instead of replacing the existing installer or moving its tag. PHP dependency releases remain
separate and do not replace the latest application download. Older PHP releases predate repository immutability;
their recorded SHA-256 pins still protect builds against unexpected changes.

## Dependency integrity

`dependencies.lock` pins the build-time DokuWiki and PHP versions and their GitHub
Release SHA-256 digests. The current bundled versions are PHP 8.3.37 and DokuWiki 2026-07-14d.
Both were confirmed current in their respective release lines on December 13, 2026. PHP 8.3 receives security fixes through
December 31, 2027 ([PHP supported versions](https://www.php.net/supported-versions.php)); test a newer supported minor line
before then.
The vendored DokuWiki tar has its own checksum in
`dependencies.sha256`. Every build verifies the source archives against the expected checksums and
recreates `resources/php` and `resources/dokuwiki` from the verified contents. Cached source archives
under `build/` can be used offline when their checksums match. Existing extracted resources are regenerated.
Local build counters and output paths reject unsafe symbolic/hard-link situations; installer files are written to private
build staging directories before publication to their final names.
When updating DokuWiki, refresh the lockfile, vendored tar, and `dependencies.sha256`, then run validation.

For PHP, run **Build PHP** on the repository's main branch with the exact desired patch version
(for example `8.3.37`) and its official PHP source SHA-256. Enable publication when ready to issue the release.
The workflow uses a pinned StaticPHP builder, verifies the expected PHP version and runtime requirements,
and publishes it from a separate release job after matching the uploaded GitHub asset digest to the verified build.
Update the PHP version and the published asset's SHA-256 in
`dependencies.lock`, then rebuild and validate ArchiveWiki. GitHub Actions are pinned to source commits,
dependency review checks pull requests, and Dependabot proposes periodic Cargo and GitHub Actions updates.

`PHP_VERSION`, `PHP_URL`, and `PHP_SHA256` support alternate verified PHP downloads. Custom URLs need
an explicit PHP version and SHA-256. The default PHP release repository is `nemcmxciii/archivewiki`;
set `ARCHIVEWIKI_REPO` to select another repository. `DOKUWIKI_VERSION` and `DOKUWIKI_SHA256` support
alternate verified DokuWiki downloads. Provide a matching checksum whenever overriding the locked
DokuWiki version.
`ARCHIVEWIKI_PHP_SHA256` and `ARCHIVEWIKI_DOKUWIKI_SHA256` support runtime updater overrides.

## How it works
- `Contents/Resources/{php,dokuwiki}` ship inside the .app (pristine, read-only).
- ArchiveWiki prepares the local PHP and DokuWiki files before showing its welcome screen, so first launch or an update may take a
  little time. The context-aware screen offers **Create your first wiki** or **Import a backup** on first launch; afterwards it
  adapts to the local profiles with named links to open each available wiki or finish its setup, as well as create and import actions. Opening a wiki
  prompts for sign-in only if its access policy requires it. Hosted DokuWiki sites are not supported.
- Guided setup helps you create a wiki account and choose who can read or edit. It uses the wiki name you already chose when one is available and offers to start your first note after setup. After setup, ArchiveWiki removes `install.php` on the next launch and applies offline-friendly defaults (no DokuWiki update check, plain `doku.php?id=` URLs). **Wiki pages and media live in each profile's `wiki/data/` folder.**
  If a field needs correction, setup moves focus there and shows the explanation next to it.
- **File → Manage Wikis** lets you create, import, switch, and rename wikis, or delete an inactive custom wiki. Deletion permanently removes that wiki's pages and settings, but keeps its existing backup archives in Documents. The built-in Default Wiki is protected, and you must switch away from a wiki before deleting it. Renaming also updates its backup folder. Only one wiki is open at a time; the window title identifies it. **Switch Wiki…** opens the same named choices as **Wiki Menu**. Choose **Return to [wiki name]** to stay on the page you were using, or select a different wiki to reopen the app. Each wiki has separate DokuWiki login sessions and recent pages.
- The original wiki remains at `~/Library/Application Support/ArchiveWiki/wiki/`; additional profile data is stored under `~/Library/Application Support/ArchiveWiki/wikis/`. App-wide preferences and the PHP runtime are shared.
- When a profile first opens with a newer bundled DokuWiki, ArchiveWiki records a verified pre-update backup,
  stages the existing wiki and new engine separately, then verifies the replacement before committing it. The existing
  pages, media, and settings stay protected. An interrupted update rolls back before opening. ArchiveWiki's branding and starter
  migrations update recognized shipped content as described below.
- PHP runs as `php -S 127.0.0.1:47631` (falls back to a free port) with 4 workers, behind `router.php`, which blocks
  `data/ conf/ bin/ inc/ vendor/`, dotfiles, and non-loopback Host headers. While ArchiveWiki is running, its
  one-time DokuWiki password-reset links can also be opened in an external browser; only the reset endpoint and
  narrowly scoped reset-page assets are allowed without the app's per-launch session.
- Same-origin pop-up windows (including DokuWiki's media manager) open inside ArchiveWiki. External links open in your default browser. Downloads go to `~/Downloads`. **File activity** shows download progress and results. Choose **Show in Finder** to locate a saved file or **Dismiss** to clear its result.
- Home starts with quick-note, create/open-by-title, and archive-search actions, followed by recent pages and a directory
  of wiki sections. The recent-pages area offers first-use shortcuts; its list is stored on this Mac, kept separate for
  each wiki, and can be cleared there. A page title opens an existing page without editing it.
- An always-visible in-app toolbar provides **Back**, **Forward**, **Refresh**, and **Wiki Menu** to see your named wiki choices and return to the current page. If you were writing, the draft check runs before changing views.
  On a wiki page, press Tab from the start of the page to reveal **Skip to content**, then press Enter to go directly to the page.
  Menus: Edit (copy/paste), View (Startup Menu, Home, Back/Forward, Reload), File (Manage Wikis, Print,
  **Back Up & Restore**, Show Wiki Folder), Help (**User Guide (Offline)**).
- Logs: `php-server.log` in the Application Support folder.

## Access and passwords

Guided setup creates an administrator account by default and asks **Who can use this wiki?** The default is **Sign in to read or edit**.

- **Sign in to read or edit** (Closed Wiki) requires a wiki account for reading, editing, and uploading.
- **Anyone can read. Sign in to edit.** (Public Wiki) lets anyone using ArchiveWiki on this Mac read pages. Editing and uploading require a wiki account.
- **Anyone can read or edit** (Open Wiki) allows reading, editing, and uploading without signing in.

To set up a wiki without an account, open **Account options** and clear **Require wiki accounts**. Anyone using ArchiveWiki on this Mac
can then read or change pages. Licensing, self-registration, and optional anonymous usage reporting are in the advanced setup settings.
Usage reporting starts off.
These policies control access inside DokuWiki; ArchiveWiki still listens only on this Mac, not on the local network or
the public internet. Password-reset email links open in the default browser only while ArchiveWiki is running. Email
delivery itself depends on the wiki's mail configuration.

## Genealogy
The **ArchiveWiki Genealogy** plugin (`vendor/plugins/awgenealogy`, copied into your wiki like the other bundled plugins) adds:
- **Family Group Sheets** as the primary workflow: create one sheet per family unit or partnership, link existing people or create new person pages, record children and relationship types, and add sources;
- a **quick-add form** and searchable people directory on the Genealogy start page, for creating and finding individual person pages by name, dates, or places;
- **automatic family connections** on person pages: linked Family Group Sheets show that person's parents or partners, children, and siblings, so relatives are easy to discover without manually maintaining a second list. New sheets keep these relationships on the sheet instead of writing chart-specific father/mother links; existing person-page parent links are not automatically removed when a sheet changes. People the current reader cannot access are shown as private;
- a **person block** (`<person> ... </person>`) on each person's page: name, sex, born / birthplace, died / deathplace, `father`, `mother`
  (page names, resolved like links in the same section) and `living`. Birth and death facts can each carry a source citation; citations appear on the person page and can include a record, archive, page number, or URL;
The Genealogy start page leads with creating a Family Group Sheet, while still offering quick person creation and search. Recent people and Family Group Sheets are listed for quick return. New person pages include prompts for a life story, timeline, sources, and research notes; their family connections are rendered from linked Family Group Sheets, with an action to start a new sheet prefilled with that person. When an existing person is selected on a sheet, their page stays unchanged unless you opt in to update their profile; opting in for a biological child also updates parent links. The `genealogy:chart` page is removed during upgrade, even if edited; person records and family relationships are retained. Legacy chart syntax remains available for other customized pages.
Who may save follows DokuWiki's permissions. Person details stay in the page's `<person>` block, so no second structured-data store is needed.
Fact citations are free-text fields (up to 500 characters), not a normalized source catalog; they can identify a record, archive, page number, or URL.
Changing a Family Group's relationship type does not automatically remove existing father/mother links from person pages. Family Group saves reject parent links that would create circular ancestry.

## Bundled plugins
These third-party DokuWiki plugins ship inside the app and are copied into your wiki once, on first launch (or the first launch after
updating to a version that adds them), only if you don't already have them: **struct** + **sqlite** (structured data), **bureaucracy**
(forms), **move** (rename/move pages, updating links), **tag** + **pagelist**, **include**, **wrap** and **gallery**.
ArchiveWiki also bundles **awgenealogy** and **awportfolio**: Genealogy adds the features described above, and Portfolio renders
the residential-history and credential tables on your profile. The app upgrades these two ArchiveWiki plugins only when their files
exactly match a known, unmodified earlier bundled version. Removing a plugin is respected, and locally changed plugins are preserved.
Third-party extensions can be updated through DokuWiki's Extension Manager, which requires internet access. ArchiveWiki's bundled
project plugins receive updates with the app.
Not bundled on purpose: *dw2pdf* (adds ~45 MB; use File → Print → Save as PDF instead) and *graphviz* (needs the separate `dot` program).
See [third-party notices](THIRD_PARTY_NOTICES.md) for sources and licenses. The notice also ships in
`ArchiveWiki.app/Contents/Resources/`. Automated checks cover the bundled Genealogy and Portfolio workflows. Use
**Admin → Extension Manager** to inspect your installed extensions.

## Backups
- Go to **File → Back Up & Restore → Back Up Now** to save a verified ZIP of the active wiki in `~/Documents/ArchiveWiki Backups/`.
  Follow File activity until **Verified backup saved** appears, then choose **Show in Finder**. Each new backup has a per-file
  SHA-256 manifest, software-version metadata and a companion ZIP checksum (`.sha256`). Keep the ZIP and checksum together.
- **Back Up Automatically (Daily)** is enabled by default for each wiki while ArchiveWiki is open. It retains the newest 10
  automatic backups; pruning occurs only after a new backup passes verification. Manual and safety backups are never automatically deleted.
- **Backup Status…** shows daily backup status and the last recorded verified backup or failed attempt. **Verify Backup…** checks
  an existing archive without changing the wiki. Legacy ZIPs without checksums are still accepted if structurally valid, but the
  verification report distinguishes an intact package from independently checksum-verified content.
- **Restore from Backup…** verifies the selected archive, saves and verifies a safety copy of the current wiki, stages the archived
  files, and replaces its data and configuration before restarting. Interrupted or failed installs recover the previous folders. To
  test recovery without replacing your working archive, import a verified backup as a separate named wiki.
- New archives preserve saved recoverable drafts and their indexes, in addition to pages, revisions, media and settings. Regenerable
  caches, temporary files and locks are excluded. Unsaved text still in the editor cannot be captured. Keep any custom plugins and
  templates separately if you need them on another installation.
- Backups are private local files, not encrypted ZIPs. Use FileVault on your Mac and a separate encrypted backup destination.
  See the [backup and recovery guide](docs/BACKUP_AND_RECOVERY.md) for step-by-step verification, restoration drills and 3-2-1 preservation.
## App lock (optional)
File → **Require Touch ID or Password** turns it on (it tests the prompt first, so you can't lock yourself out). When on:
- the window stays hidden at launch until macOS confirms you (Touch ID, Apple Watch, or your login password);
- **Lock Now** (⇧⌘L) hides the main window, closes wiki pop-ups, and prompts you to unlock;
- **Lock After Inactivity** (5 / 15 / 30 minutes, default 15, or Never) locks after that long without keyboard or mouse input
  anywhere on the Mac, and also after the Mac has been asleep. "Never" means the lock applies only at launch and Lock Now.
- Cancelling the prompt offers **Try Again** or **Quit**. If macOS authentication is unavailable, **Quit** is the default and you can explicitly choose **Open Anyway** to open the wiki.

What it does **not** do: it doesn't encrypt anything. The wiki's files stay readable to anyone who can read your user account's files
(turn on FileVault for that), and backups are unencrypted zips. It keeps people out of the *window*, e.g. when you step away.
The prompt comes from a small helper (`helper/auth.swift`) built into the app by `scripts/bundle.sh`.

## Snapshots (integrity checking)
**File → Back Up & Restore → Snapshots & Verification (Advanced) → Create Archive Snapshot…** saves an intentional archival
checkpoint in `~/Documents/ArchiveWiki Snapshots/` (named subfolders for additional wikis). Snapshots use the same verified format
as routine backups: wiki data and configuration, recoverable drafts, `MANIFEST.sha256`, software-version `SNAPSHOT.txt`, and
a separate ZIP checksum. They are not automatically rotated. **Verify Snapshot…** safely checks an archive; snapshots can also
be imported or restored through the backup workflow.

The checksums detect accidental corruption and changes when the stored digests are trusted. The manifest travels inside the
ZIP, so keep the ZIP's checksum or its hash independently for stronger tamper evidence. A checksum is not a digital signature.
See the [backup and recovery guide](docs/BACKUP_AND_RECOVERY.md) for verification on another computer and encrypted off-device copies.

## Private local address
The wiki server only listens on 127.0.0.1, and each launch generates a random secret. The app window presents it once and
receives a session cookie; other requests without that cookie get "Forbidden", except for the narrowly scoped password-reset
flow described above. Raw requests cannot access protected wiki directories, including alternate-case spellings and filesystem
aliases; wiki pages and media are served through DokuWiki's own permission checks. This is a guard against other software on
your Mac reaching the wiki, not against someone who has full access to your account.

## Starter structure
On first run ArchiveWiki adds, only where nothing exists yet: a start page and sidebar; Journal, Genealogy, Portfolio
(a unified profile with separate residential / employment / credential record pages), Reference, and WEB Study Bible sections;
page templates for Genealogy, Journal, and Bible study notes; and a friendlier "page not found" message.
ArchiveWiki refreshes starter pages that still match a previous built-in version. The
[retired Genealogy chart page](#genealogy) is a documented migration exception. A future starter revision can add missing pages.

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

## WEB Study Bible

Open **WEB Study Bible** from Home. The public-domain WEB Updated 2024 edition is available offline and includes the standard
66 books plus 15 Deuterocanonical books or sections. The Greek editions of Esther and Daniel are presented in English
with their Deuterocanonical additions, alongside the standard WEB editions. [World English Bible public-domain notice](https://ebible.org/engwebu/copyright.htm)

- Read in a shorter, left-aligned column. Where the bundled text matches the publisher’s layout, prose follows paragraphs,
  poetry follows its indented lines and stanza breaks, and existing acrostic labels become headings. Customized chapters
  keep their text and paragraph structure. Use **View → Page Size** to enlarge the page up to 200%.
- Use Tab and Enter to jump to **Chapter text** or **Translation notes** when present. Each translation note links back to its reference.
  Your passage stays selected when you follow an in-page link, including if you reload the page at a translation note.
- Open **Chapter outline** where available to jump to a section, such as an acrostic heading in Psalm 119.
  **Previous chapter** and **Next chapter** near the top name the destination and let you continue in the same book.
- Use **Go to passage** for a chapter (`John 3`), verse (`Jn 3:16`), or range within one chapter (`John 3:16–18`).
  Examples stay visible as you type. In a book with one chapter, you can write `Jude 5` for Jude 1:5.
  If a chapter is open, you can enter just a verse or range, such as `16–18`. You can also browse by book and chapter.
- Choose **Study this chapter** or select the study link that names your passage, such as **Study John 3:16–18**.
  The **Write a study note for…** link is available in the **Selected passage** box immediately before the first selected verse.
  The note links back to its passage and has sections for observations, questions, reflection, and related passages.
  Choosing the same reference opens the same note. Use **Recover draft** to restore unfinished writing, or **Save** to keep it in the wiki.
- Open **Study notes** to browse saved notes or choose **Create a topic note** for a subject that spans several passages.
  In the visual editor, add topic tags in **Topic tags (optional)** to organize studies by subject; the Bible study tag is included automatically. Guided sections work immediately. To add
  structured fields and filters, follow **Set up the study fields**.

## Search
**View → Search Archive** (⌘K) jumps to the wiki's search box (or to the search page if the current page has none). Matching page titles appear below the field at narrow and wide window sizes. Use Tab or Down Arrow to move to a match, or Escape to close the list and keep your query. Choose **Find page titles** (or Down Arrow) to reopen suggestions. The title list displays up to 50 results. Choose **Search page text** or press Enter from the field to search inside pages. Full-text search offers keyboard-accessible section and sorting filters with their current choices identified. Both lists show a page's title when it has one, including the titles you give Quick Notes.
ArchiveWiki deliberately does *not* add your pages to macOS Spotlight, because Spotlight would show page titles and text outside the app
window, even while the app lock is on.

## Quick capture
- **File → New Note** (⇧⌘N) opens a new Quick Note in the Journal. Start writing in the note body and add a title if you want one. **Bold**, **Heading**, and **Bulleted list** show formatting while you write. Put the cursor in a paragraph or list item and choose **Link to a page** to find a page by title and insert a link. Use Tab or the arrow keys to reach a match, or Escape to return to the link button. After you choose a match, focus returns to the note body. Open **Writing prompts** if you want help getting started.
- Edit a saved Quick Note to continue in the visual editor. On other pages, **Open visual editor** is available when the editor can preserve the whole page, including its formatting. Choose **Use wiki editor** for the full editing tools.
- Choose **File this note** on a saved Quick Note, select a section, then choose **Move note**. The note opens in the new section and confirms where it moved. The note keeps its revision history, and links from other wiki pages follow the move. The destination section's access rules apply. Find recently filed notes on the destination section's home page or by searching for their titles.
- **File → Today's Journal Entry** (⇧⌘J) opens today's page in the Journal (`journal:<date>`) in the editor, from the journal template.
- The Journal page includes short prompts organized by category. Choose **Use this prompt** to open today's entry and add the prompt below any existing text. You can also save your own prompts under a category. Custom prompts are stored locally in this Mac's browser storage and kept separate for each wiki.
- **Global shortcut ⌃⌥⌘N** does the same as New Note even while another app is in front (toggle in the File menu). If macOS or another
  app already uses that combination, it's silently skipped. While the app is locked, the shortcut does nothing.
- While editing, **Draft saved** confirms ArchiveWiki has saved your current page text as an unpublished draft. ArchiveWiki checks the draft when you close the window or navigate from the editor with actions such as **New Note**, **Home**, or **Wiki Menu**. On Home, **Resume a draft** lists each draft with its title, a short excerpt when available, and when you last edited it. Choose **Continue draft** to return to writing or **Review options for draft** to review the changes. If the saved page changed after you started writing, continuing opens the comparison. Use **Go to draft actions** to skip past the comparison to its controls. **Save** publishes the page and clears its draft. **Cancel editing** asks before discarding unsaved writing. If a visual title or topic tag cannot be saved,
  correct it or clear the field before leaving to avoid losing that input; valid body text can still be draft-saved.
- **Simple writing view** brings common formatting controls together and hides the full editing toolbar. You can switch views at any time. Both views edit the same page text, including its DokuWiki formatting marks.
- **Preview** works from either the visual or wiki editor and moves keyboard focus to the rendered preview. Choose **Return to editing** to place focus back in the active writing area; the editing mode is retained when the page can still be represented safely. Preview does not publish the page.

## Returning to a section
On saved records, ArchiveWiki supplies contextual return links when the existing page does not already provide them.
Study notes link back to Study notes and, for standard passage notes, to the associated passage. Portfolio records link to the relevant profile section. Genealogy person and family-group pages retain usable links to the respective indexes. These links are part of the app's navigation; they do not modify the saved page or bypass wiki access settings.

## Theme and dark mode
- **IBM PC DOS text mode:** The startup menu and wiki use green-on-dark text, thin rules, and a two-pane index. The wiki
  keeps its navigation index beside the page on wider windows. Use the **Archive index** button to expand it on a narrow window.
- Focus an index link and use the arrow keys to move, Home or End to jump, and Enter to open the selection. Tab still
  moves between navigation, controls, and page content. The index identifies the current section, and **On this page** on long pages jumps to individual headings.
- **View → Page Size** remembers your preferred size from 100% to 200%. Press ⌘0 to reset to 100%.
- **View → Appearance** lets you choose Light, Dark, or Match macOS. Both palettes retain the green terminal look.
  Dark uses a deeper background. Photos and other media keep their original colors, and printing uses DokuWiki's print styles.
- ArchiveWiki ships its styles through DokuWiki's existing `conf/userstyle.css`. Upgrades replace the app's prior styles
  and preserve custom CSS and artwork.

## Branding
The open-book mark, terminal brackets, and green bitmap wordmark appear in the DokuWiki header in both appearance modes.
The app icon, favicon, and Apple touch icon share that design. ArchiveWiki installs its wiki assets under `data/media/wiki/`
and replaces recognized stock versions on upgrade. The migration from the first branding revision replaces the legacy
`logo.png` directly.

To use your own header logo, upload `wiki:logo.png` or `wiki:logo.svg` in DokuWiki's media manager. The bundled wordmark
visually replaces the wiki title while keeping it available to screen readers. Remove the title-hiding rule under
`ArchiveWiki branding v2` in `conf/userstyle.css` to display the title again. The macOS app icon comes from `assets/icon.png`.
Run `python3 scripts/generate-branding.py` to regenerate the stock icon and the assets in `assets/branding/`.

## Updates
- On launch (at most once per 24 h) ArchiveWiki checks DokuWiki's `stable` VERSION and the newest PHP patch release over HTTPS. Offline or failing checks are silent.
- When a newer release is available, choose **Update**, **Later** (the keyboard default), or **Skip This Version**.
- On Update, ArchiveWiki verifies the download, stops PHP, and saves a `pre-update-<version>-<time>.zip` with the wiki's data and
  configuration. It stages the new release in a separate copy that retains existing `data/` files and removes obsolete program files.
  The app reports success after DokuWiki responds over HTTP. If the restart check fails, ArchiveWiki restores the previous wiki.
  If ArchiveWiki closes during that check, it restores the previous wiki the next time it opens that profile.
- **PHP** works the same way (dialog → confirm), but stays within your installed minor line (e.g. 8.3.x → 8.3.y), so DokuWiki
  compatibility isn't put at risk. A running copy lives in `Application Support/ArchiveWiki/runtime/php`; the signed .app is never modified.
  The new build must run, report the expected version and include every extension the current build has. After swapping it in, ArchiveWiki
  restarts the server and confirms DokuWiki answers; if not, it switches back to the previous PHP (`php.prev`) automatically.
  A pending-update record identifies the exact previous runtime so an interruption before the health check can be recovered on launch.
  Moving to a new PHP *line* (e.g. 8.3 → 8.4) is deliberately manual: build an exact patch in that line with the **Build PHP** workflow,
  update the pinned version and SHA-256 in `dependencies.lock`, then rebuild the app.
- Only one update is applied at a time: if both are available, DokuWiki goes first and PHP is offered on the next check.
- **ArchiveWiki → Check for DokuWiki and PHP Updates…** runs a check on demand. **Automatically Check for DokuWiki and PHP Updates** controls the launch check.
- Updates live in Application Support, so they persist; a rebuilt app with an older bundled DokuWiki or PHP will not downgrade them.
- Installed plugins/templates are kept, but after a big release check them in Admin → Extension Manager for compatibility.
- DokuWiki and PHP update archives are checked against the SHA-256 digest published in their GitHub release metadata before extraction,
  then checked for expected versions and runtime requirements. Downloads and redirects require HTTPS.
  The app's bundled PHP replacement is prepared and validated before replacing the runtime; a verified newer runtime is never downgraded.

## Development and validation

From the repository root on a supported Mac with the build tools, Node.js, and Python 3 installed:

```bash
bash scripts/fetch-deps.sh
bash scripts/test-fetch-deps.sh
bash scripts/test-version.sh
bash scripts/test-release-gates.sh
python3 scripts/render-user-guide.py --check
python3 scripts/test-user-guide.py
./resources/php scripts/test-genealogy.php
bash scripts/test-genealogy-webkit.sh
bash scripts/test-search-webkit.sh
./resources/php scripts/test-awportfolio.php
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
bash scripts/test-router.sh
bash scripts/test-preservation-lock.sh
bash scripts/test-drafts.sh
bash scripts/test-note-filing.sh
node --test scripts/test-editor-drafts.cjs
node --test scripts/test-quick-note.cjs scripts/test-search-ui.cjs scripts/test-file-activity.cjs scripts/test-startup-menu.cjs scripts/test-module-workflow.cjs
node --test scripts/test-bible-references.cjs
node --test scripts/test-bible-study.cjs
node --test scripts/test-bible-note-links.cjs
node --test scripts/test-bible-reading.cjs
node --test scripts/test-bible-translation-notes.cjs
python3 scripts/generate-bible-catalog.py --check
python3 scripts/generate-bible-layout.py --check
resources/php -l src/router.php
bash scripts/bundle.sh
```

`scripts/test-genealogy.php` checks the Genealogy workflows, and `scripts/test-awportfolio.php` checks Portfolio record summaries.
`scripts/test-router.sh` exercises session protection, protected document path resolution and the password-reset exception.
`scripts/test-release-gates.sh` checks the PHP draft-release publication and digest gates with an offline mock. `scripts/test-drafts.sh` checks that drafts
survive a server relaunch and can be resumed, compared, saved, or discarded. `scripts/test-note-filing.sh` checks moves, links, and name collisions. `scripts/test-editor-drafts.cjs` checks the editor's draft
behavior. `scripts/test-bible-references.cjs` covers passage lookup. The catalog and layout checks verify the bundled books,
chapters, and reading metadata. The Quick Note and search tests cover formatting, preview mode retention, keyboard navigation, filters, and delayed search responses. Startup-menu and module-workflow tests cover profile selection, contextual navigation, and accessible return actions. The Bible study tests cover drafts, links, and chapter formatting. The file activity tests verify distinct actions and focus; the Genealogy and search WebKit tests check keyboard and focus with the bundled plugin and core search scripts. The build workflow runs these checks
before packaging. Backup creation, checksum verification, and transactional recovery also have Rust regression tests;
`scripts/test-preservation-lock.sh` checks backup coordination with active PHP requests. Rebuild and install the app to apply changes to the embedded router, reader, or starter pages.

For an optional file-level recovery drill with your own trusted archive, run (from a supported development checkout):

```bash
ARCHIVEWIKI_DRILL_ZIP="/path/to/your/backup.zip" cargo test --locked trusted_local_backup_restore_drill -- --ignored --nocapture
```

The drill restores into private, disposable folders, compares all restored files with the staged archive, and confirms prior test data
and configuration were retained. It does not open the live wiki or execute archived PHP configuration. Add
`ARCHIVEWIKI_DRILL_REQUIRE_CHECKSUMS=1` to require both a matching companion checksum and a valid internal manifest.
For a full interactive recovery drill, follow the [backup guide](docs/BACKUP_AND_RECOVERY.md) and import into a separately named wiki.

The [changelog](CHANGELOG.md#041--2026-12-13) describes the corrective Phase 1–4 review and the safeguards it added.
For keyboard, VoiceOver, Voice Control, cognitive accessibility, and enlarged-text checks, follow the [accessibility testing guide](docs/ACCESSIBILITY.md). Use a disposable wiki for any workflow that writes or removes data.

To regenerate reading metadata offline, run `python3 scripts/generate-bible-layout.py /path/to/WEB.zip`. The generator verifies
the checksum of the USFX file inside the archive against the bundled edition. The publisher’s current download may be a newer edition. The layout
check uses the metadata already in the repository.

## Licensing and distribution status

The repository does not yet declare a project-wide license for the original desktop application. Bundled components retain their respective license terms, including the project Genealogy and Portfolio plugins identified in the [third-party notices](THIRD_PARTY_NOTICES.md). Public source visibility does not by itself provide a general license to modify or redistribute original code. License selection and a full native-library/third-party inventory require maintainer review; no new rights are asserted by this documentation. See [GitHub licensing guidance](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/licensing-a-repository). Current builds are ad-hoc signed and not notarized; Developer ID distribution remains a future milestone.

## Notes
- Plugins/templates can be installed from the DokuWiki admin UI or by dropping them in `wiki/lib/plugins/`.
- For an existing open wiki, enable DokuWiki ACLs in its configuration and set up user and ACL files (`conf/users.auth.php`
  and `conf/acl.auth.php`) before restricting access. New wikis can select their access policy in the setup wizard.
- PHP: a static build made by the **Build PHP** workflow (static-php-cli, 8.3 line, includes `pdo_sqlite` for the sqlite/struct plugins).
  The build script downloads the pinned version from this repo's Releases. Run the workflow to publish a newer build, then update
  `dependencies.lock` to select it. The repo must be public for the app and build script to download the release.
- ArchiveWiki's in-app updater handles DokuWiki and PHP. To update the macOS app itself, replace it in Applications with a newer build.
