# Backing up and recovering ArchiveWiki

Your wiki is stored on your Mac, separately from the ArchiveWiki application. A backup is a portable copy of **one wiki**. Repeat manual backups for any other wikis you use.

## 1. Make a backup

1. Finish saving or leave your current edit long enough for ArchiveWiki's draft indicator to confirm it was saved.
2. In ArchiveWiki, choose **File → Back Up & Restore → Back Up Now**.
3. Wait for **Verified backup saved** in File activity. Choose **Show in Finder** to find the files.
4. Keep both the ZIP and the matching ZIP.sha256 together. Do not rename either inside a backup pair; copying the pair to another folder is safe.

ArchiveWiki makes a private staging copy, creates the ZIP and verifies a separate unpacked copy before publishing the ZIP and checksum. This can temporarily require up to about three times the archive's uncompressed payload size plus filesystem overhead. Leave additional free storage for the Mac. If an operation reports insufficient storage or fails halfway through, do not rely on a newly visible file until its matching checksum and manifest have been verified. Existing backup pairs are not overwritten.

Daily automatic backups are enabled for each wiki by default. They run while ArchiveWiki is open, not while the app is closed or the Mac is asleep. The newest 10 automatic backups per wiki are kept; manual and safety backups are not automatically pruned. **Backup Status…** shows whether daily backups are enabled, the last recorded verified backup, and whether the latest attempt failed. A record of a successful backup is not a guarantee that today’s stored copy is still intact.

Default wiki backups are in `~/Documents/ArchiveWiki Backups/`. Other wikis use named subfolders. **Create Archive Snapshot…** in the advanced menu saves a separately named preservation checkpoint in `~/Documents/ArchiveWiki Snapshots/`; snapshots do not rotate automatically.

## 2. Verify a backup without changing the wiki

Choose **File → Back Up & Restore → Verify Backup…**, then select the ZIP. ArchiveWiki makes a private local copy of the ZIP and any adjacent checksum, checks the companion checksum if present, safely unpacks it into private temporary storage, and checks the internal manifest if present. It rejects links, unsafe or aliased paths, duplicate ZIP entries, corrupt data, and unreasonably large/inconsistent manifest records; it also checks available storage against the ZIP's declared expanded size. Verification and restoration require room for the local ZIP copy and an unpacked copy. The report distinguishes:

- The ZIP and its companion SHA-256 matched.
- The archived files match the internal manifest.
- An older ZIP unpacked successfully but has no saved checksums. This is not proof that the contents are unchanged.
- A checksum mismatch, missing or extra file, unsafe archive entry, or unreadable ZIP. Do not restore that copy; try another backup.

Snapshots use the same procedure through **Verify Snapshot…**. On another Mac, with the ZIP and checksum in the same folder, Terminal can independently check the package:

```bash
shasum -a 256 -c wiki-backup-YYYYMMDD-HHMMSS.zip.sha256
```

Replace the example filename with the actual file. If the ZIP is trusted, extract it to an empty folder and run `shasum -a 256 -c MANIFEST.sha256` there to check the files. ArchiveWiki's verification additionally checks for extra files and unsafe entries.

## 3. Recover after a mistake or migration

Prefer a **non-destructive restoration drill**:

1. Verify the selected backup, then choose **File → Manage Wikis → Import Backup as New Wiki…** (or **Import a backup** from the Startup Menu).
2. Choose a unique new wiki name such as "Recovery Test". Import the verified ZIP. The existing wiki stays separate.
3. Confirm that the start page, recent saved notes, an older revision, a media file and (if applicable) a recoverable draft are available. Use the wiki account from the backup if sign-in is required.
4. Switch back to the original wiki when finished. Keep the recovery copy until you are satisfied. Do not delete any real wiki to make space for a drill.

To replace the currently selected wiki intentionally, choose **Restore from Backup…** and review the destination wiki name before confirming. ArchiveWiki verifies the selected archive and creates and verifies a safety backup before changing its data and configuration. It stages the restored folders and does not consider a restore complete until the restored server passes its health check. If installation is interrupted, or if the app closes after exchanging the folders but before confirming the server is healthy, the next launch attempts to recover the previous data and configuration. If the restored server does not start, ArchiveWiki attempts to roll back and reopen the previous wiki. The failed replacement is retained in internal recovery storage and the verified safety backup remains available. If a restore cannot be recovered automatically, stop and preserve the safety backup and the app's recovery folders. Do not repeatedly restore from an uncertain copy.

Only import or restore a ZIP from a trusted source. It includes wiki configuration, which may contain executable PHP settings, local account information and access-control rules.

## 4. Keep more than one copy

Use the [3-2-1 backup approach](https://www.cisa.gov/sites/default/files/publications/data_backup_options.pdf): your working archive plus two backup copies, on different storage media, including one off-site. For a personal archive:

- Keep the automatic verified backups on the Mac.
- Copy a recent manual backup and checksum to a separate encrypted drive or trusted encrypted backup system.
- Keep another verified copy offline or off-site. Disconnect the offline drive when not backing up.

Backups and snapshots are **unencrypted ZIP files**. FileVault protects them on a locked Mac, not after they are copied elsewhere; use an encrypted destination. Do not share the ZIPs publicly or attach them to email. Account credentials are stored in the wiki configuration, and backups may contain confidential pages, media, revision history, and drafts. ArchiveWiki does not configure an external destination, upload these files, or verify that an off-device copy exists.

For additional tamper evidence, keep the ZIP's checksum or a trusted copy of its hash separate from the ZIP. A person who can change both the backup and its checksum could replace both; this is not a cryptographic signature.

## 5. What the portable archive contains

New archives retain wiki `data/` and `conf/` (pages, media, older revisions, metadata, configuration including accounts and permissions), saved recoverable draft files and their indexes, a per-file SHA-256 manifest and a description of the software versions used. New backups preserve file modification times to at least the whole-second precision DokuWiki uses for revisions and draft recovery. They check those timestamps against the captured files during verification before publication. Ordinary ZIP timestamps use the standard UTC extended timestamp; dates outside the usual range use a 64-bit NTFS timestamp field. Sub-second precision is not guaranteed. Older archives made by other tools may have only a two-second local-time DOS timestamp, or ambiguous out-of-range timestamps that cannot always be recovered exactly. The per-file manifest covers file contents; the whole-ZIP checksum also covers its stored metadata. Temporary files, transient locks, and regenerable cache files other than drafts are excluded. Text you have typed that has not yet been saved by the editor cannot be captured.

The ZIP does not contain the application, custom third-party plugin or template code, unrelated app-wide preferences, or other wiki profiles. Keep a separate encrypted copy of the relevant plugin/template files and record their versions if you rely on them. Retain a matching ArchiveWiki release installer or note its version so you can recover even if the internet is unavailable.

ArchiveWiki accepts the standard Stored and Deflate ZIP compression methods. The ZIP format and SHA-256 are widely readable; some independent extractors may not preserve the 64-bit timestamps of unusual archival dates even though their file contents are readable. For very long-term collections, periodically inspect representative pages and media, retain original files, and migrate obsolete formats where appropriate. See the [NDSA Levels of Digital Preservation](https://www.ndsa.org/activities/levels-of-digital-preservation/) for a framework covering storage, file integrity, information security, metadata and content.

### Suggested routine

- Daily: leave ArchiveWiki open long enough for automatic backups.
- Weekly or after significant edits: make a manual backup and copy its ZIP plus checksum to separate storage.
- Monthly or after a software update: verify recent copies.
- Quarterly: practice a restoration into a separate wiki and confirm that expected material can be opened.

These are suggested habits, not externally scheduled tasks. Choose a frequency appropriate to the importance and rate of change of your material.
