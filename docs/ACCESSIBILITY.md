# ArchiveWiki accessibility statement and testing guide

ArchiveWiki aims to support users with disabilities, neurodivergent users, and people new to wiki software. It keeps the terminal-style interface, with persistent navigation, plain-language labels, a visual writing option, recoverable drafts, prompts, and a selected reading size. These are accessibility features, not a guarantee of conformance or that every assistive technology will work with each DokuWiki extension.

## Statement and scope

ArchiveWiki aims to make everyday reading, writing, searching and preserving a personal archive usable with keyboard navigation, macOS assistive technologies, adjustable reading size and predictable controls. This statement covers the built-in macOS shell, standard DokuWiki pages and bundled ArchiveWiki workflows; third-party templates, plugins, imported media and user-authored pages can introduce barriers outside this tested scope.

The project uses **WCAG 2.2 AA as an evaluation target**, informed by WCAG2ICT, W3C cognitive guidance and ATAG 2.0. Full conformance has not been assessed, and no certification, universal accessibility or compatibility with all assistive technologies is claimed. The app is in active 0.x development. Current evidence describes specific workflows and configurations rather than the entire application. Known limitations include actual spoken VoiceOver and Voice Control interactions, formal manual conformance testing, and a real-device matrix covering every supported macOS version. Opening certain advanced DokuWiki workflows may still require raw wiki formatting. The new offline Help guide is available from the startup menu and Help → User Guide (Offline); it opens the local HTML in the default browser without leaving the editor.

If a barrier prevents you from completing a task, try the guidance below and report the workflow to the [issue tracker](https://github.com/nemcmxciii/archivewiki/issues). Include the version/build, macOS version, relevant accessibility settings, the short task, keyboard or assistive-technology steps, and expected versus actual behavior using fictional data. Avoid private pages, names, recordings, identifying screenshots, credentials, logs and backup files. For a security or privacy vulnerability use [SECURITY.md](../SECURITY.md). No guaranteed response timeline is established.

## Getting started

- **Keyboard:** Use Tab and Shift-Tab to move between controls, and Enter to follow links. Space activates buttons and other standard controls. At the startup menu and Switch Wiki chooser, Up/Down also move between named wiki actions. Choose Return to the current wiki to stay on the page you were using. On wiki pages the first Tab stops at **skip to content**; activate it to bypass repeated navigation. In the archive index, use the arrow keys to move between links.
- **Search:** Choose **View → Search Archive** (Command-K) or use the header search. Tab or Down Arrow moves to title matches; Escape closes the suggestions without clearing the query. Find page titles or Down Arrow reopens them; Enter searches page text. Search filters use expandable controls that are keyboard operable.
- **Writing:** Choose **File → New Note** (Shift-Command-N). For everyday notes and standard Bible study notes, use the visual editor. Advanced formatting can be edited in the wiki editor. Drafts provide a way back to interrupted work. Preview works in both editors; choose Return to editing to focus the active writing area.
- **Reading:** Choose **View → Page Size** for 100%, 125%, 150%, 175%, or 200%. On a narrow or enlarged reading surface, expand **Archive index** to navigate; choose **On this page** to jump between headings on longer pages.
- **VoiceOver:** Enable the macOS screen reader in System Settings → Accessibility → VoiceOver. Use standard VoiceOver navigation and the rotor for headings, links, and form controls; the usual VoiceOver modifier is Control-Option (or Caps Lock).
- **Voice Control:** Enable Voice Control in System Settings → Accessibility → Voice Control. Try the item-name or item-number overlay for repeated names. Use the displayed number when an action's name is ambiguous. The speech recognizer and its language are managed by macOS.

## Practical accessibility workflows

- **Executive function and ADHD:** start on Home, use Quick Note to capture one idea, and file it after saving. Use Resume a draft as the return point after an interruption; distinguish Draft saved, Preview and Save. The archive index and contextual return links are stable places to start rather than remembering page paths or commands. Use actionable status text and one clear next step when testing errors.
- **Written expression:** use the optional note title, simple visual formatting, writing prompts, guided study headings and Preview. Start with a few words and keep editing; an invalid title or tag is called out and must be corrected or cleared. Never treat an unconfirmed visual draft as fully saved.
- **Autism, routine and cognitive load:** the consistent terminal palette, labels, named wiki choices and predictable Cancel/Return actions support familiar workflows. Keep navigation labels, visible speech targets and form error location consistent. Do not add decorative motion or surprising changes that require rediscovery.
- **Entry-level technology skills:** choose File → New Note, View → Search Archive or File → Back Up & Restore → Back Up Now rather than memorizing shortcuts; use the [User Guide](USER_GUIDE.md) to follow a short task. Do not require wiki markup for standard notes; preserve advanced content rather than forcing visual conversion.
- **VoiceOver:** turn it on under System Settings → Accessibility → VoiceOver; use the VoiceOver modifier (usually Control-Option, or Caps Lock), the rotor, headings, links and form controls to navigate. Check that the startup menu reads the wiki choice, the editor reads field purpose and draft status, Preview returns to the active writing area, and results/confirmation messages can be found. If a name or status is unclear, report what was actually announced and where. See [Apple's VoiceOver User Guide](https://support.apple.com/guide/voiceover/welcome/mac).
- **Voice Control:** enable it in System Settings → Accessibility → Voice Control; use macOS item names/numbers if controls share similar names, and dictation when writing. Test actual spoken activation and text entry on a disposable record, including Cancel and Keep editing. If recognition fails, note the displayed control name, language and actual behavior without recording personal audio. See [Apple's Voice Control guide](https://support.apple.com/guide/mac-help/control-mac-and-apps-using-voice-control-mh40719/mac).
- **Low vision:** try 125–200% Page Size, light/dark settings and the Archive index disclosure on a narrow view. Check the offline Help guide in the browser's own zoom/reading settings. Respect the visible focus indicator and avoid color-only meanings.

These practices support users with different needs; they do not assume a single experience or preference for every disability. Invite users of the relevant assistive technologies and entry-level users to evaluate realistic tasks and incorporate their feedback.

## Release testing matrix

Use a separately named disposable wiki populated with sample data for recording, changing, or dismissing content. No personal pages should be written, exported, or deleted for a test. Repeat after installing the official release on macOS, and restore any temporary system accessibility settings.

| Workflow | Keyboard / zoom checks | VoiceOver and Voice Control checks |
| --- | --- | --- |
| Offline Help | Start Help at startup and while editing; test headings, contents links, skip link, browser zoom and return to the unchanged editor | Identify guide title, landmarks, link names and headings; verify normal browser voice/keyboard interaction |
| Startup and setup | Tab, Shift-Tab, Up/Down; open a named test wiki by Enter; return to the current page without switching; identify required fields and validation | Name the wiki actions and setup fields; check meaningful error announcements and direct activation |
| Home and search | Skip to content, index, title suggestions, reopen after Escape, full-text search, filter disclosure, empty/error states; inspect at 200% | Navigate landmarks/headings; identify distinct matches and result actions |
| Create a page / Quick Note / Journal | Create a titled test page; type and format a note; link a page; preview in both modes, return to writing, resume and compare a draft; save, file, reopen; test Cancel | Identify title, body, formatting and link controls; dictate text; check status and focus after saving/filing |
| WEB Study Bible | Enter John 3:16–18, inspect selection, follow study link, write a visual note, add topic tags, save and follow its backlink and return to Study notes; check outline and translation notes | Identify selected passage, heading levels, uniquely named study links, fields and numeric footnote labels |
| Genealogy | Add a test person; create a family group; navigate suggestion list with arrows/Enter/Escape; return to People/Family Group Sheets; add/remove children; check focus and errors | Distinguish Person 1, Person 2 and each child; verify name, selection state, and result status |
| Portfolio and Reference | Navigate sections and forms; read table headings/captions; inspect empty lists; enter a disposable record and return to the relevant profile section | Navigate tables by row/column; identify labeled form controls and correct result |
| File activity / File menu | Start a test backup; verify status, choose Show in Finder; dismiss one of several items; focus remains on another action or summary | Identify operation by a distinct item name; hear status once; invoke the intended action by name/number |

Also verify visible focus, zoom/reflow, no avoidable keyboard traps, understandable validation, preserved work after interruptions, predictable actions, and dark/light themes. Do not count a screen reader accessibility-tree inspection as proof of its spoken output, or a Voice Control overlay as proof of spoken recognition.

## Standards and evaluation

- [WCAG 2.2](https://www.w3.org/TR/WCAG22/) provides useful criteria for the embedded web interface. Priorities for this release include keyboard operation (2.1.1), focus order and visibility (2.4.3, 2.4.7, 2.4.11), visible names that match accessible names (2.5.3), labels and instructions (3.3.2), names/roles/values (4.1.2), and status messages (4.1.3).
- [ATAG 2.0](https://www.w3.org/TR/ATAG20/) is relevant because ArchiveWiki is an authoring tool. Part A supports accessible authoring interfaces; Part B guides support for creation of accessible content. Evaluate the editor, headings, link names, media alternatives, templates and preview, not just the navigation shell. Full ATAG conformance has not been assessed.
- [WCAG2ICT](https://www.w3.org/TR/wcag2ict/) explains how the WCAG criteria can inform native desktop software evaluation.
- [W3C cognitive and learning accessibility guidance](https://www.w3.org/TR/coga-usable/) supplements the criteria with usable language, predictable interactions, guidance and error recovery. Include actual users with cognitive disabilities and entry-level skills in usability testing; do not infer success solely from automated checks.

## December 12, 2026: Phase 4 evidence and limitations

The installed 0.3.0 baseline was inspected with macOS accessibility APIs and real keyboard input. Startup focus and arrow movement, Home's skip-to-content link and forward/reverse toolbar order, Journal prompts, Genealogy/Portfolio navigation, and a Bible passage selection were inspected. John 3:16–18 opened with focus at the labeled selected passage; Tab reached its study link. At 200% the Study Bible reading surface reflowed and exposed an archive-index disclosure button. The original 100% reading size was restored. Duplicate section-edit labels, repeated family-member controls, ambiguous study links, and focus issues motivated the revised interface.

VoiceOver and Voice Control were temporarily enabled in System Settings; their original off state and Voice Control overlay setting were restored. Automated screen/window capture did not expose the spoken VoiceOver captions or Voice Control overlay/recognition reliably; **end-to-end spoken interaction is not yet verified**. This is a test limitation, not a declaration that either feature is broken. Full manual assistive-technology testing on the released build, including dictation, spoken activation, and verification with users of those technologies, remains necessary before making a conformance claim.

The repository's regression tests cover key focus, naming, form, draft, editor, Bible, and file-operation behavior. They supplement rather than replace manual testing.


## December 13, 2026: Phase 1–4 re-audit

The installed 0.4.0 release was inspected after its GitHub installer was verified. Keyboard navigation from the startup menu,
Home skip link, search suggestions and Escape, passage lookup, visual Quick Note and Study Note controls, family-child add/remove
focus, portfolio table names, file activity dismissal and 200% Home reflow were verified. These checks used existing content
read-only or unsaved controls; writing and discard behavior was exercised with disposable fixture data.

The corrective 0.4.1 changes add regression coverage for invalid title/tag values that cannot enter the wiki draft,
including input arriving while a draft check is in progress. The editor retains valid body text while guiding the user to
correct or clear invalid input. It does not silently label an incomplete visual draft as saved. Repeated search and link
results receive distinct names; link lookup also has timeout and input-method guidance.

Continue the release testing matrix with both actual VoiceOver speech and actual Voice Control commands. Remote
accessibility-tree and keyboard checks **do not establish** that those spoken interactions are fully verified.

## Phase 5 workflow verification

The workflow changes use ordinary links, explicit search actions and native disclosure controls to reduce reliance on remembering a separate command or reopening an external dialog. The tests verify profile selection by a current, valid profile ID, keyboard behavior, preview mode and focus, search state, and contextual links on readable saved records. The profile chooser and module navigation do not bypass DokuWiki permissions. The existing manual spoken interaction checks remain necessary; these changes are not a declaration of WCAG conformance.


## December 13, 2026: Phase 5 evidence

On installed v0.5.0, real keyboard actions selected the named Test Wiki, returned to the Default Wiki, opened the Study Bible, and returned to the same page from the Wiki Menu. Title matches reopened after Escape using Down Arrow; full-text filter disclosures expanded and Escape returned keyboard focus. In a newly created temporary Quick Note, Preview exposed the rendered heading, Return to editing restored focus and text in the visual body, and Cancel discarded only the test draft. Existing Default Wiki pages and draft state were verified unchanged. An older unconfigured Test Wiki applied only recognized starter migrations, with its pre-update backup checked.

The real non-persistent WebKit fixtures tested module return links and reflow at 200% (synthetic pages), search disclosure and focus, and preview-mode behavior with a disposable wiki. This is supplementary evidence, not actual spoken interaction or a formal conformance audit.

## Recording release evidence

For each release record the exact app version, build/source commit, macOS version, hardware, app and display settings, wiki fixture, tested key sequence or spoken command, result and any issue number. Explicitly mark each workflow as passed, failed, not applicable or unverified; do not infer speech or user experience from an accessibility tree or a passing automated test. Include real keyboard, VoiceOver speech, Voice Control command recognition and dictation, enlarged text, both appearance modes and user review before claiming broader accessibility coverage. Phase 6 adds the offline guide and documentation; its availability and failure handling are regression-tested, and installed-release smoke testing should include the new Help action.
