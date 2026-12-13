# Accessibility and usability testing

ArchiveWiki aims to support users with disabilities, neurodivergent users, and people new to wiki software. It keeps the terminal-style interface, with persistent navigation, plain-language labels, a visual writing option, recoverable drafts, prompts, and a selected reading size. These are accessibility features, not a guarantee of conformance or that every assistive technology will work with each DokuWiki extension.

## Getting started

- **Keyboard:** Use Tab and Shift-Tab to move between controls, and Enter to follow links. Space activates buttons and other standard controls. At the startup menu and Switch Wiki chooser, Up/Down also move between named wiki actions. Choose Return to the current wiki to stay on the page you were using. On wiki pages the first Tab stops at **skip to content**; activate it to bypass repeated navigation. In the archive index, use the arrow keys to move between links.
- **Search:** Choose **View → Search Archive** (Command-K) or use the header search. Tab or Down Arrow moves to title matches; Escape closes the suggestions without clearing the query. Find page titles or Down Arrow reopens them; Enter searches page text. Search filters use expandable controls that are keyboard operable.
- **Writing:** Choose **File → New Note** (Shift-Command-N). For everyday notes and standard Bible study notes, use the visual editor. Advanced formatting can be edited in the wiki editor. Drafts provide a way back to interrupted work. Preview works in both editors; choose Return to editing to focus the active writing area.
- **Reading:** Choose **View → Page Size** for 100%, 125%, 150%, 175%, or 200%. On a narrow or enlarged reading surface, expand **Archive index** to navigate; choose **On this page** to jump between headings on longer pages.
- **VoiceOver:** Enable the macOS screen reader in System Settings → Accessibility → VoiceOver. Use standard VoiceOver navigation and the rotor for headings, links, and form controls; the usual VoiceOver modifier is Control-Option (or Caps Lock).
- **Voice Control:** Enable Voice Control in System Settings → Accessibility → Voice Control. Try the item-name or item-number overlay for repeated names. Use the displayed number when an action's name is ambiguous. The speech recognizer and its language are managed by macOS.

## Release testing matrix

Use a separately named disposable wiki populated with sample data for recording, changing, or dismissing content. No personal pages should be written, exported, or deleted for a test. Repeat after installing the official release on macOS, and restore any temporary system accessibility settings.

| Workflow | Keyboard / zoom checks | VoiceOver and Voice Control checks |
| --- | --- | --- |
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
