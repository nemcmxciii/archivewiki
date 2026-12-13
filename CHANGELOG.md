# ArchiveWiki changelog

All notable changes to versioned ArchiveWiki releases are documented here. Versions follow [Semantic Versioning](https://semver.org/).
The project is in active 0.x development; the initial entries summarize earlier untagged development builds.

## [0.4.1] — 2026-12-13

Corrective maintenance release following the Phase 1–4 quality-control review.

### Fixed

- Engine upgrades supplied by the app now stage and verify before replacing an existing wiki; a verified pre-update backup and the previous wiki are preserved until the new engine is working. Bundled PHP is validated before atomically replacing the writable runtime, and an interrupted in-app PHP update restores the exact previous runtime.
- Loopback HTTP requests now reject alternate spellings and filesystem aliases that could bypass protected wiki-directory rules; runtime update downloads require HTTPS and ignore local curl configuration.
- Release checks compare the packaged app and pinned runtime with the trusted build. Local build outputs and PHP publication are guarded against mismatched or unsafe artifacts.
- Backup extraction, manifest processing and publication are more resilient to excessive expansion, interrupted writes and unusual file modification dates. A restore interrupted before its health check completes now returns to the previous wiki.
- Unsaved invalid visual-editor input can no longer be mistaken for an entirely saved draft. Search results and link suggestions have clearer distinct names, timeout guidance and improved keyboard and IME behavior.
- File activity avoids selecting dangling links or reserved download destinations, and reports ambiguous download results without revealing a potentially incorrect file.

The existing PHP 8.3.37 and DokuWiki 2026-07-14d pins, terminal theme, preserved wiki content and earlier backup compatibility remain unchanged.

## [0.4.0] — 2026-12-12

### Accessibility and usability

- Visual editing for standard WEB Study Bible notes, including guided writing areas, passage links, and topic tags; advanced wiki markup remains available in the wiki editor.
- Clearer keyboard and speech-navigation targets for study passages, section edits, and file activity; focus stays on a useful control when a file activity is dismissed.
- More descriptive genealogy person and family-group controls, keyboard-friendly person suggestions, and accessible portfolio summary tables.
- Clearer editing, search, and setup guidance to support users with cognitive and learning disabilities and people new to wiki software.
- Added regression coverage and an accessibility test guide for keyboard, screen-reader, speech-navigation, and enlarged-text checks.

### Compatibility

- Existing stock Genealogy and Portfolio plugins upgrade automatically; locally customized plugin files are left intact.
- No genealogy charts have been reintroduced. Your saved wiki pages and backup format are unchanged.

## [0.3.0] — 2026-12-12

### Added

- Backup Status and Verify Backup menu actions, including guidance for safer off-device copies and recovery drills.
- Per-file manifests, outer ZIP checksums, software version metadata and preservation of saved recoverable drafts in new backups.
- Verified staging, coordinated capture with wiki requests, safer archive extraction and interrupted-restore recovery.
- A dedicated backup and recovery guide, including trusted-source, encryption-at-rest and 3-2-1 recommendations.

### Compatibility

- Older backup ZIPs and snapshots can still be checked and restored; missing checksum evidence is clearly identified.
- New ZIPs and companion checksum files are kept locally. External encrypted backup storage remains user-managed.

## [0.2.0] — 2026-12-12

First versioned macOS application release.

### Added

- Guided capture with Quick Notes, optional note titles, visual formatting, draft recovery, page linking and filing into the archive.
- Accessible title suggestions and full-text search, keyboard navigation, and adjustable reading size.
- WEB Study Bible passage lookup, verse selection, study notes, chapter links and literary reading layouts.
- A consistent IBM PC DOS-inspired text-mode theme and matching application branding.
- Versioned Apple silicon installer, unique build metadata, published checksums, and a repeatable, protected release process.

### Improved

- Bundled DokuWiki **2026-07-14d** and PHP **8.3.37**, with verified archive extraction and a pinned, least-privilege PHP build pipeline.
- Pull request validation for dependency integrity, editor and search behavior, Scripture metadata, workflow regression tests, and Rust linting.
- Weekly dependency monitoring and pull request dependency review.

### Distribution and compatibility

- Apple silicon; macOS 12 or later.
- This release is ad-hoc signed, not Developer ID signed or notarized. Existing local wiki data is stored separately from the application bundle.

[0.2.0]: https://github.com/nemcmxciii/archivewiki/releases/tag/v0.2.0
[0.3.0]: https://github.com/nemcmxciii/archivewiki/releases/tag/v0.3.0
[0.4.0]: https://github.com/nemcmxciii/archivewiki/releases/tag/v0.4.0
[0.4.1]: https://github.com/nemcmxciii/archivewiki/releases/tag/v0.4.1
