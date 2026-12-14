# ArchiveWiki development and release guide

## Development environment

ArchiveWiki is a Rust/macOS (Tao, Wry/WKWebView) shell around local PHP and DokuWiki. Distribution is Apple silicon and macOS 12+. The current GitHub workflow installs Rust 1.100.0 with Clippy and rustfmt; consult `.github/workflows/build.yml` for the pinned toolchain, runner and checks. Local build prerequisites are Xcode command line tools, a compatible Rust/Cargo toolchain, Python 3, and macOS packaging tools (`swiftc`, `codesign`, `hdiutil`, `sips`, `iconutil`, `vtool`, `shasum`). Node.js is required only for development tests, not normal app use. Use Git to check out a clean branch, and never develop against your only personal archive.

```bash
rustc --version
cargo --version
python3 --version
node --version
bash scripts/fetch-deps.sh
python3 scripts/render-user-guide.py --check
cargo test --locked
```

`fetch-deps.sh` verifies pinned dependency archives and regenerates extracted resources. `resources/`, `target/`, `build/` and `dist/` are generated/ignored, not source. Keep `dependencies.lock`, `dependencies.sha256`, the vendored DokuWiki archive and Cargo lockfile consistent. Do not commit generated backup or personal files.

For an isolated debug run, use a new disposable Application Support directory rather than the installed app's data:

```bash
fixture="$(mktemp -d)"
mkdir -p "$fixture/wikis/default"
touch "$fixture/wikis/default/backup-auto-off" "$fixture/update-auto-off" "$fixture/hotkey-off"
DWA_TEST_SUPPORT="$fixture" cargo run --locked
```

`DWA_TEST_SUPPORT` is a **debug-only** test override. The release executable uses the normal ArchiveWiki support directory. The fixture flags disable automatic backup/update checks and the global note shortcut. This override does not change backup or snapshot destinations in Documents for manual operations (including safety backups, or backups from additional profiles). Do not use those actions or create/switch additional profiles in this simple fixture; use the disposable automated tests for preservation and multi-profile checks instead. Quit a running fixture normally. Do not launch two builds against the same support directory.

## Source map

| Area | Files | Responsibilities |
| --- | --- | --- |
| Native shell | `src/main.rs` | Profile catalog, app events/menu, startup/help, WebView integration, local PHP lifecycle, engine updates and app lock |
| Local server | `src/router.php` | Authorized loopback requests, protected paths, draft/search/filing endpoints |
| UI | `src/setup.js`, `src/editor-ui.js`, `src/quick-note.js`, `src/drafts.js`, `src/note-filing.js`, `src/search-ui.js`, `src/module-workflow.js`, `src/file-activity.js` | Guided setup, assisted writing, draft recovery, file activity and navigation enhancements |
| Style | `src/theme.css`, `src/terminal-palette.css`, module-specific CSS | Terminal-inspired theme, focus and reflow |
| Scripture | `src/bible-*.js`, JSON catalog/layout, `src/deuterocanon.rs`, `src/starter/bible/` | Reference parsing, literary reading, study notes, scripture source/content |
| Starter content | `src/starter.rs`, `src/starter/` | Stock pages, templates and preservation-aware content migration |
| Archival storage | `src/archive.rs`, `src/preservation.rs`, `src/snapshot.rs`, `src/file_activity.rs` | Validated archives, manifests, backup coordination, transactional recovery and safe file activity |
| Curated plugins | `vendor/plugins/awgenealogy/`, `vendor/plugins/awportfolio/`, other `vendor/plugins/` | DokuWiki modules; application plugins upgrade known-stock files while preserving custom ones |
| Build and release | `scripts/`, `.github/workflows/`, `dependencies.lock`, `Cargo.toml`, `Cargo.lock` | Verified dependency acquisition, packaging, testing, immutable publication |
| Documentation | `docs/USER_GUIDE.md`, `docs/USER_GUIDE.html`, `scripts/render-user-guide.py`, `SECURITY.md`, other `docs/` | User guidance; generated offline HTML is signed in the application bundle |

Runtime layout: one active per-launch loopback PHP server, session-token-protected browser requests, wiki files stored outside the app, separate account sessions and profile-keyed recent pages and journal prompts. Backups and restore coordinate with HTTP requests using the preservation lock. Do not weaken these boundaries to simplify a UI change.

## Change and test safely

- Change only the necessary workflow. Use plain-language controls, visible focus and standard links/buttons. Preserve keyboard navigation, text enlargement and editor draft checks. Use [Accessibility](ACCESSIBILITY.md) for manual evaluation, and the [User Guide](USER_GUIDE.md) for exact user labels.
- Add or update tests alongside the affected modules. Use synthetic records and non-persistent WebKit fixtures. Do not point tests at a production wiki or collect personal contents/logs. Verify customized pages/plugins are not silently overwritten on upgrades.
- Update the user guide for changed actions. Edit Markdown only and regenerate `docs/USER_GUIDE.html` with `python3 scripts/render-user-guide.py`; CI checks the generated HTML and restricted renderer. The bundle copies this same offline document, without runtime dependency downloads or remote assets.
- Review large changes to `src/main.rs` in small increments. Prefer extracting independently testable concerns into dedicated modules when doing related work; do not perform a wholesale refactor without regression and migration coverage.

### Validation commands

From the repository root:

```bash
for f in scripts/*.sh; do bash -n "$f"; done
bash -n 'Build ArchiveWiki.command'
bash scripts/test-fetch-deps.sh
bash scripts/test-version.sh
bash scripts/test-release-gates.sh
python3 scripts/render-user-guide.py --check
python3 scripts/test-user-guide.py
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
rustfmt --edition 2021 --check src/archive.rs src/snapshot.rs src/preservation.rs src/file_activity.rs
node --test scripts/test-*.cjs
python3 scripts/generate-bible-catalog.py --check
python3 scripts/generate-bible-layout.py --check
```

After fetching the locked resources, run the PHP and real WebKit checks (the shell tests use disposable local servers):

```bash
./resources/php scripts/test-genealogy.php
./resources/php scripts/test-awportfolio.php
bash scripts/test-genealogy-webkit.sh
bash scripts/test-search-webkit.sh
bash scripts/test-router.sh
bash scripts/test-preservation-lock.sh
bash scripts/test-drafts.sh
bash scripts/test-note-filing.sh
```

Use the [release accessibility matrix](ACCESSIBILITY.md), [backup drill instructions](BACKUP_AND_RECOVERY.md), and runtime release tests to supplement automation. A successful build is not proof of all accessibility or compatibility claims. Manual VoiceOver speech and Voice Control command tests remain necessary, and macOS 12 is the checked build minimum rather than a completed real-device test matrix.

## Build a candidate and verify it

```bash
bash scripts/bundle.sh
```

The script verifies dependencies, builds the locked Rust code, embeds the PHP runtime, DokuWiki, curated plugins and offline guide, creates/signs the app and generates the versioned DMG and checksum. A local build's Info.plist records source commit, dirty flag and build number. For release verification use `scripts/verify-dmg.sh PATH VERSION BUILD SOURCE_COMMIT TRUSTED_STAGED_APP`; pass the exact values from the built candidate. It checks mounted file contents against the trusted staged app, architecture, deployment target, signature and pinned runtime. Use a clean checkout for an official release.

## Release checklist

1. Confirm the current application version, dependency pins and changelog. Bump package version and Cargo lockfile together. Regenerate and verify docs, validate all affected workflows and run the isolated tests above.
2. Submit a PR to protected `main`; wait for ArchiveWiki dependency review, validation and build. Review exact files, ensure the branch is up to date and merge without bypassing checks. Fetch the merged commit in the clean checkouts.
3. Create a matching `vX.Y.Z` tag on that exact tested commit and push the tag, not additional unrelated changes. GitHub Actions builds and verifies it; the publication job compares installer/sidecar hashes and tag identity and publishes the verified immutable release.
4. Read the successful tag build and release metadata. Download the official DMG and companion checksum; verify both published asset digests and the DMG metadata; install only after quitting the old app and making a verified backup. Preserve the prior app as rollback and compare installed files to the trusted mounted installer.
5. Confirm app version/build/source commit, active-profile runtime versions, wiki and draft preservation, Help, core workflows and backup status. Record specific passing tests, limitations and any required user-side action.

For PHP/DokuWiki dependencies follow [Dependency integrity](../README.md#dependency-integrity). Keep upstream hashes and exact source/asset provenance. An immutable release cannot be corrected in place; issue a new version. Never store signing secrets in source or logs. The current releases are ad-hoc signed. Developer ID signing, Hardened Runtime compatibility, notarization, and independent build provenance/SBOM are planned distribution improvements, not current claims. See [Apple notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution/) and [GitHub build provenance](https://docs.github.com/en/actions/how-tos/secure-your-work/use-artifact-attestations/use-artifact-attestations).

Original application licensing is not yet declared project-wide; consult [Third-party notices](../THIRD_PARTY_NOTICES.md), [Contributing](../CONTRIBUTING.md) and the maintainer before distributing derivatives. See [Security](../SECURITY.md) for security reports and the security workflow.
