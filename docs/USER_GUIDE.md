# ArchiveWiki User Guide

ArchiveWiki is a private, local wiki for keeping notes, records, research and Scripture study on your Mac. You can read and write without an internet connection. Start with one task; you do not need to learn wiki formatting or set up every section before using it.

## Start here

- To begin writing, open your wiki and choose **File → New Note**.
- To find a page, choose **View → Search Archive**.
- To protect your work, choose **File → Back Up & Restore → Back Up Now** and wait for a verified result.
- To return to this guide, choose **Help → User Guide (Offline)**. The guide opens in your browser without closing the wiki or leaving the page you are editing.

## Install or update ArchiveWiki

ArchiveWiki supports Apple silicon Macs and macOS 12 or later. To check, choose Apple menu → About This Mac. The current releases use ad-hoc signing, not Apple Developer ID signing or notarization.

1. Open the [official ArchiveWiki releases](https://github.com/nemcmxciii/archivewiki/releases/latest) and download the versioned Mac installer (DMG) and its matching SHA-256 checksum.
2. Verify the checksum before opening the DMG. The [installation guide](https://github.com/nemcmxciii/archivewiki/blob/main/docs/INSTALLATION.md) explains the verification step for beginners.
3. For an update, make a verified backup of each wiki you use, then quit ArchiveWiki normally.
4. Open the verified DMG and drag ArchiveWiki into Applications. Choose Replace only if updating the existing ArchiveWiki app.
5. Open ArchiveWiki from Applications. Wait while it prepares any necessary wiki update.

If macOS warns about the installer, pause and verify its source. See [Apple's guidance](https://support.apple.com/en-us/102445). Do not turn off Gatekeeper or install an unverified download. Your wiki files and backups are stored separately from the application.

## Open or create a wiki

A wiki is a collection of related pages and files. Each ArchiveWiki profile is separate and only one wiki opens at a time.

1. At the startup menu, choose **Continue with** your wiki, select a different named wiki, or choose **Create your first wiki**.
2. For a new wiki, choose a recognizable name and follow the setup screen. Select who can read or edit it. Sign-in is required for the default closed access setting.
3. Keep your account credentials somewhere safe. If the app says **Finish setting up** a wiki, its setup has not been completed yet.
4. To switch later, choose **Wiki Menu** in the toolbar or **File → Manage Wikis → Switch Wiki**. Choose the other wiki or **Return to** the current wiki to stay on your page.

Creating or importing a separate wiki does not replace your existing one. Deleting a wiki removes that wiki's local pages and settings permanently, so make a verified backup first and read the confirmation carefully.

## Find your way around

- **Home** is your starting page. You can return with View → Home or Shift-Command-H.
- **Archive index** lists the main sections. On a narrow window, open its disclosure button to see the links.
- **Back**, **Forward**, and **Refresh** are in the toolbar. **Wiki Menu** returns to the named wiki choices.
- On a long page, open **On this page** to jump between headings.
- Use **View → Page Size** to make text larger, up to 200%. Command-0 resets it to 100%. Choose **View → Appearance** for light, dark or match macOS.

Use Tab and Shift-Tab to move between controls. Enter follows links and Space activates buttons. The first Tab on a wiki page exposes Skip to content. At the startup menu and archive index, the arrow keys move between links. The active wiki's name appears in the window title.

## Capture a thought with Quick Note

Use a Quick Note when you want to write something now and decide where it belongs later.

1. Choose **File → New Note**, or press Shift-Command-N.
2. Type in **Note body**. Add an optional title; if it is empty the note uses a date-and-time title.
3. Use the formatting buttons for common formatting, or open **Writing prompts** if you need a starting idea. Choose Link to a page to connect this note to another page.
4. Choose **Preview** to see the page as a reader. **Return to editing** puts focus back in the writing area.
5. Choose **Save** to publish the note in your local Journal. You can edit it again later.

The visual editor is suitable for standard text and common formatting. If the app cannot preserve advanced markup visually, use the wiki editor. Both modes edit the same page. A preview is not a publication.

## Continue a draft

A draft is unpublished writing. When **Draft saved** appears, the app has stored the valid text it can preserve. It is not yet a saved wiki page.

1. On Home, look under **Resume a draft**.
2. Choose **Continue draft** to resume writing. If the saved page changed while you were writing, review the comparison and choose the appropriate action.
3. Complete the text and choose **Save**.

ArchiveWiki checks draft persistence when leaving many editing workflows. If a title or tag is invalid, correct it or clear that field before leaving, even if your body text has been saved as a draft. **Cancel editing** asks before discarding unsaved writing. Choose Keep editing if you are unsure. A saved page remains unchanged when you discard its draft.

## Organize and find notes

A Quick Note starts in Journal. To move a saved note to another section, choose **File this note**, select a destination and choose **Move note**. Review the confirmation and check the new location. The destination section's access rules apply; the move preserves revision history and updates wiki links.

To create a regular named page, use the title field on Home. Enter the title and use the create/open action. An existing title opens the saved page rather than replacing it.

1. Choose **View → Search Archive** or Command-K. Type part of a page title.
2. Choose a matching page. Tab or Down Arrow moves to suggestions, and Escape closes them without clearing the query. Choose **Find page titles** or Down Arrow to show them again.
3. Choose **Search page text** or press Enter to look for words inside pages. Use the expandable Search Tools filters to narrow by word matching, section, date or sort order.

## Write a journal entry

Choose **File → Today's Journal Entry**, or press Shift-Command-J. It opens today's entry in the editor. On the Journal page, choose a category and a writing prompt, then **Use this prompt** to add it after existing writing in today's entry. You can create custom prompts for that wiki. Save the entry when ready.

## Study the Bible

Open **WEB Study Bible** in the archive index. Scripture text is bundled for offline reading.

1. Use passage lookup to enter a reference such as John 3:16–18.
2. Open the selected passage. Read its literary layout, chapter navigation and available translation notes.
3. Follow the study-note action for the passage to begin a note. Use the guided writing areas and optional topic tags.
4. Preview and save the note. Return to Study notes or follow the passage backlink to continue reading.

Use the Study notes directory to browse saved notes. Choose a topic tag to connect notes with related themes. Scripture text and personal study notes are separate; verify references and interpretation using your own preferred study resources.

## Record family history

Open **Genealogy**. A Family Group Sheet brings a family unit, relationships, people and sources together. Person pages retain individual facts and research notes.

1. Start a Family Group Sheet, or use the people directory to find an existing person.
2. Select existing people by name or create new people as needed. Add the children, relationship types and source details you know.
3. Check that each person is the one you intended. Existing person records remain unchanged unless you opt to update them.
4. Save the sheet. Follow person or family links, and return to the People or Family Group Sheets directory.

Keep citations for birth, death and relationship information. If you do not know a fact, leave it blank rather than guessing. Keep sensitive living-person details private. Family Group Sheets, rather than genealogy charts, are the primary workflow.

## Build a portfolio or reference archive

Open **Portfolio** for the profile's organized records, such as experience, education and credentials, and residential history. Follow the relevant form or record-creation link, enter the facts you wish to keep, review them and save. A saved record can return to its relevant profile section.

Use **Reference** for sources, documents and longer-lived information you want to retrieve later. Link relevant wiki pages rather than duplicating the same information in several places. Use DokuWiki's media tools to attach files; keep the original important files in a separate backup.

## Make and verify backups

A backup is a portable copy of one wiki. It is separate from the installer and includes saved pages, media, revisions, configuration and recoverable drafts. An unsaved keystroke cannot be backed up.

1. Save your work first and choose **File → Back Up & Restore → Back Up Now**.
2. Wait for **Verified backup saved** in File activity. Choose Show in Finder to locate the ZIP and matching checksum. Keep them together.
3. Choose **Backup Status** to check daily backup settings. Daily backups run only while the app is open, and new automatic backups rotate.
4. Choose **Verify Backup** and select a previous ZIP. Do not use a backup that fails verification.
5. Keep another verified copy on encrypted separate storage. An ordinary ZIP is not encrypted, so do not share it publicly.

Before replacing a wiki, practice recovering to a separate named wiki using **Import Backup as New Wiki**. Restoring into the active wiki intentionally replaces its data and settings. Only restore a backup from a trusted source. Read the [backup and recovery guide](https://github.com/nemcmxciii/archivewiki/blob/main/docs/BACKUP_AND_RECOVERY.md) before attempting a full restore.

## Make the app more comfortable and private

- Use your preferred Page Size, appearance mode and macOS accessibility settings.
- Choose **File → Require Touch ID or Password** if you want the optional ArchiveWiki app lock; **Lock Now** locks immediately and you can set an inactivity interval.
- The app lock is not file encryption. Keep your Mac account protected, use FileVault and encrypted backups for private material.
- macOS VoiceOver and Voice Control are available through System Settings → Accessibility. ArchiveWiki's keyboard and accessible control behavior has been tested, but end-to-end spoken interaction is not yet verified. See the [accessibility statement](https://github.com/nemcmxciii/archivewiki/blob/main/docs/ACCESSIBILITY.md) for known limitations and the testing guide.

## If something goes wrong

- **I can't find a page:** Try a shorter title, Search page text, or the archive index. Check the window title to make sure you opened the intended wiki.
- **My writing is missing:** Check Home's Resume a draft section, then the saved page and its revision history. Do not discard a draft before reviewing it.
- **A backup or update failed:** Keep your current wiki and existing verified backup. Read the error, check free storage, and do not repeatedly restore an uncertain copy.
- **The archive won't open:** Quit normally and reopen the verified installed app. If it still fails, preserve your backups and local data. Do not reset, delete or replace wiki folders to troubleshoot.
- **A control is hard to use:** Try Tab, Shift-Tab, Enter, the Page Size setting, or the alternate writing mode when appropriate.

For non-sensitive bugs and accessibility feedback, use the [ArchiveWiki issue tracker](https://github.com/nemcmxciii/archivewiki/issues) and include the app version, macOS version and steps using made-up data. Never share private pages, backups, passwords, drafts, session tokens or identifying screenshots. For security concerns, follow the [security policy](https://github.com/nemcmxciii/archivewiki/blob/main/SECURITY.md) rather than posting vulnerability details publicly.
