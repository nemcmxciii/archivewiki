# ArchiveWiki security policy

## Supported releases and updates

ArchiveWiki is a 0.x application under active development. The maintainer's intended security-update target is the latest published application release; no long-term support branch, fixed response SLA or guarantee of future maintenance is established. Update to the latest **application** release from [GitHub Releases](https://github.com/nemcmxciii/archivewiki/releases/latest) after making and verifying a backup of each wiki. Separate `php-*` releases supply runtime dependencies and are not application installers.

The current bundled runtime pins are recorded in `dependencies.lock`. DokuWiki and PHP have their own support and advisories; users can review [PHP supported versions](https://www.php.net/supported-versions.php) and [DokuWiki releases](https://github.com/dokuwiki/dokuwiki/releases). In-app update checks cover DokuWiki and PHP, not every native dependency or the ArchiveWiki app itself. Extension updates depend on DokuWiki's Extension Manager and require separate trust and maintenance decisions.

## Report a vulnerability safely

Do not publish an exploit, session token, account password, unredacted screenshot, wiki content, draft, backup ZIP, or private filesystem path in a GitHub issue or pull request. Use synthetic data to demonstrate a problem and limit any testing to your own disposable installation.

1. Visit the repository's [Security advisories page](https://github.com/nemcmxciii/archivewiki/security/advisories). If **Report a vulnerability** is available, use GitHub's private reporting channel and provide the affected version, environment, impact and a minimal reproduction using made-up data.
2. If private reporting is unavailable, open a minimal [public issue](https://github.com/nemcmxciii/archivewiki/issues/new) asking the maintainer to establish a private reporting channel. Do not include technical vulnerability details or identifying information in that issue. Wait for the maintainer to establish a suitable channel before sharing sensitive details.
3. Allow the maintainer to investigate and coordinate disclosure before publishing details. No acknowledgement or remediation time is guaranteed; do not assume a report was received until acknowledged.

Private vulnerability reporting was not enabled when checked on December 13, 2026. Enabling it and documenting an independently maintained private contact is recommended before wider distribution. Ordinary accessibility and functional issues without security-sensitive details can be reported through the public issue tracker.

## Security boundary and privacy limitations

- ArchiveWiki runs a PHP/DokuWiki server bound to a local loopback address, not a hosted or public wiki. The application restricts local requests using a per-launch secret and rejects protected or ambiguous file paths. Password-reset email links are a narrowly scoped exception for the local reset workflow. Do not expose the server through port forwarding, public tunnels or proxies.
- Profiles have separate wiki files and DokuWiki sessions; account and access-control choices determine who can read or modify a wiki through DokuWiki. The **ArchiveWiki app lock** uses macOS authentication when available. It is not encryption, a file-system permission scheme or a replacement for a protected Mac login. The app may offer a clearly labeled exit/open option if macOS authentication is unavailable. Do not rely on it to protect against a person or process with access to your macOS account or disk.
- Local wiki folders, saved drafts, backups and snapshots may contain private pages, history, files and account configuration. ZIP backups are not encrypted; their checksums and manifests detect changes but are not digital signatures. Use FileVault, a protected Mac account and separate encrypted backup destinations.
- Import and restore only archives from a trusted source. Wiki configuration can contain executable PHP and access settings. Verify a backup before use, keep a verified safety copy, and preserve custom plugins/templates separately. Refer to [Backup and Recovery](docs/BACKUP_AND_RECOVERY.md).
- ArchiveWiki does not send the contents of your wiki to an application-hosted cloud service. Software updates, extension downloads, external links, email/password reset and any manually installed third-party plugin may use the network. Optional DokuWiki usage reporting is off by default. Consider the behavior of extensions before installing them.
- Installed releases are ad-hoc signed and not Apple notarized. A verified installer and SHA-256 checksum protect release integrity, not full publisher identity or protection from all malware. Install through the [official release](https://github.com/nemcmxciii/archivewiki/releases/latest) only and follow the [installation guide](docs/INSTALLATION.md).

## Maintainer security process

- Keep PHP and DokuWiki pins current within supported lines; verify upstream release information, source and asset hashes. Rebuild and test before changing the lockfile. Review Dependabot proposals, direct and transitive dependencies, vendored plugins and native libraries.
- Protect `main` with required dependency review, validation and build checks, and use an up-to-date pull request. Do not bypass branch protection. Pin GitHub Actions to reviewed commits; use least-privilege workflow tokens and separate source execution from release-publication privileges.
- Release versioned installers from tested `main` commits. Verify source, architecture, minimum macOS version, signatures, dependency files, installer bytes and uploaded SHA-256 digests before publishing. Never replace an immutable release; publish a new version instead.
- Test security-related changes against disposable synthetic wikis: session and protected-path restrictions, password reset, interruption and rollback, archive extraction, draft/backup preservation, and profile isolation. Never upload personal wiki data as fixtures or logs.
- Record security-relevant changes in the changelog. Plan for a newer supported PHP line, fuller third-party/native-library inventory, build provenance and Developer ID signing/notarization. These remain improvements, not claims of current coverage.

Reference frameworks: [NIST Secure Software Development Framework](https://csrc.nist.gov/pubs/sp/800/218/final), [GitHub Actions security guidance](https://docs.github.com/en/actions/reference/security/secure-use), and [GitHub private vulnerability reporting](https://docs.github.com/en/code-security/security-advisories/working-with-repository-security-advisories/privately-reporting-a-security-vulnerability).
