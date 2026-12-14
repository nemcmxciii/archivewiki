# Installing, updating and verifying ArchiveWiki

## Choose the right installer

ArchiveWiki currently targets Apple silicon (`arm64`) Macs running macOS 12 or later. Confirm the chip and macOS version under **Apple menu → About This Mac**. Intel Macs, Windows and Linux are not supported by the distributed installer. The deployment target is verified by the build, but each supported macOS version has not been independently tested on real hardware.

Use the [official latest ArchiveWiki application release](https://github.com/nemcmxciii/archivewiki/releases/latest), not a separate `php-*` dependency release or a random repackaged download. A release contains `ArchiveWiki-vX.Y.Z-macOS-arm64.dmg` and its matching `.sha256` file. Versioned releases are immutable. GitHub Actions artifacts are development builds with a limited retention period; use permanent releases for normal installation.

## Verify the download

1. Download the DMG and its matching checksum into the same folder (usually Downloads). Leave their names unchanged.
2. Open Terminal from Applications → Utilities. Type `cd ~/Downloads` and press Return, or change to the actual folder containing both files.
3. Type `shasum -a 256 -c ArchiveWiki-vX.Y.Z-macOS-arm64.dmg.sha256` and press Return. Replace `X.Y.Z` with the version you downloaded. Alternatively, after changing to the correct folder, type `shasum -a 256 -c ` (with the final space), drag the checksum file from Finder into Terminal to insert its path, and press Return.
4. Continue only if the DMG reports `OK`. If verification fails, do not use the file. Download the exact matching pair again from the official release.

A matching checksum detects corruption or differences from the published expected bytes. It does not by itself establish a developer's identity. The current installer is **ad-hoc signed**, not Developer ID signed or Apple notarized. Check the source, version and the release's GitHub Actions link. If macOS refuses the app, read its warning and [Apple's official security guidance](https://support.apple.com/en-us/102445); do not disable security protections or run untrusted downloads. Developer ID signing and notarization are a future release milestone.

## Install and open

1. Double-click the verified DMG in Finder.
2. Drag ArchiveWiki to the Applications shortcut. Eject the disk image after copying.
3. Open ArchiveWiki from Applications, not from the mounted DMG. Complete guided setup or choose an existing named wiki.
4. To check the application version, use Finder → Applications → ArchiveWiki → Get Info, or the ArchiveWiki About menu. The bundle version and build number are recorded separately.
5. Use **Help → User Guide (Offline)** for the basic tasks. The guide opens the bundled HTML document in your default browser and needs no internet connection unless you follow a web link.

## Upgrade an existing installation without losing content

- Save or confirm draft persistence; use File → Back Up & Restore → Back Up Now for **each wiki**. Verify a current backup, keep its ZIP and checksum on separate encrypted storage, and preserve any custom plugin/template code separately. See [Backup and Recovery](BACKUP_AND_RECOVERY.md).
- Keep the previous verified release DMG and its checksum. Quit ArchiveWiki normally; don't replace a running application.
- Install the newer verified app from the official release. Open it and allow it to prepare the active wiki. An inactive profile applies bundled engine/starter migrations when next opened. The app stages engine upgrades and creates safety backups before replacing wiki files. Recognized shipped starter content may be refreshed.
- Check the application version, Help entry, current wiki, a representative saved page/media item, draft recovery, and Backup Status. Repeat for additional profiles when needed.

The application bundle is separate from wiki data. The Default Wiki resides in `~/Library/Application Support/ArchiveWiki/wiki/`; additional profiles reside below `~/Library/Application Support/ArchiveWiki/wikis/`. `~/Documents/ArchiveWiki Backups/` stores portable archives by profile; snapshots use `~/Documents/ArchiveWiki Snapshots/`. Deleting or replacing the `.app` does not normally remove wiki data. Never delete Application Support folders as part of an app update.

## If an installation or update fails

Do not continue with an unverified installer. Keep the previous app, your current wiki folders, the newest verified backup and safety backups. Quit normally and retry a known-good official installer when appropriate. A verified older app can be retained for rollback, but older engines may not understand updated data and the app normally avoids downgrading an installed wiki engine; do not assume replacing `.app` also reverses wiki migrations. Import a verified older backup as a separately named wiki to investigate safely. If a restore or update reports a problem, follow [Backup and Recovery](BACKUP_AND_RECOVERY.md) before modifying any folders.

For non-sensitive reproducible issues, share the installed version, macOS version, steps and a redacted error with the [repository issue tracker](https://github.com/nemcmxciii/archivewiki/issues). Follow [SECURITY.md](../SECURITY.md) for security concerns.
