// The visual editor writes a small DokuWiki subset to the existing edit form.
(function () {
  const journalTag = "{{tag>journal}}";
  const literalTokens =
    /%%|\/\/|''|\(\(|\)\)|&(?:[a-z]+|#\d+|#x[\da-f]+);|[\[\]{}_*\\~<|^\x60]|^(?:\s+|[-=]{2,}|>+|#{1,6}\s+|(?:\d+[.)]|[-+])\s+)/gi;
  const pageIdPattern = /^[\p{L}\p{N}\p{M}_-][\p{L}\p{N}\p{M}_.-]*(?::[\p{L}\p{N}\p{M}_-][\p{L}\p{N}\p{M}_.-]*)*$/u;

  // Study notes have generated permanent verse links and a Tag-plugin line.
  // Do not treat arbitrary fragments or plugin syntax as visual-editor content.
  const passageLinkPattern = /^bible:[a-z0-9_]+:[1-9][0-9]*#verse_[1-9][0-9]*(?:_[1-9][0-9]*)?$/;
  const topicTagPattern = /^[\p{L}\p{N}\p{M}_:-]+$/u;
  const pageLink = id => pageIdPattern.test(id) || passageLinkPattern.test(id);
  function normalizeStudyTags(value) {
    const tags = value.trim().split(/\s+/).filter(Boolean);
    return tags.every(tag => topicTagPattern.test(tag) && /[\p{L}\p{N}]/u.test(tag)) ? tags.join(" ") : null;
  }

  function linkPages(pages, currentId) {
    const unique = new Map();
    const key = title => title.trim().replace(/\s+/g, " ").normalize("NFC").toLowerCase();
    for (const page of pages) {
      if (!page || typeof page.id !== "string" || page.id === currentId ||
          !pageIdPattern.test(page.id) || typeof page.title !== "string" || !page.title.trim()) continue;
      unique.set(page.id, { id: page.id, title: page.title.trim().replace(/\s+/g, " ") });
    }
    const counts = new Map();
    for (const { title } of unique.values()) counts.set(key(title), (counts.get(key(title)) || 0) + 1);
    return Array.from(unique.values(), page => ({
      ...page, label: counts.get(key(page.title)) > 1 ? page.title + " — " + page.id.replaceAll(":", " / ") : page.title
    }));
  }

  function validNoteTitle(value) {
    // DokuWiki escapes headings and treats punctuation as literal text. Keep
    // that flexibility, but never serialize a control character or a new line.
    return typeof value === "string" && !/[\u0000-\u001f\u007f-\u009f\u2028\u2029]/u.test(value);
  }

  function quoteText(text) {
    return text.replace(literalTokens, token => "<nowiki>" + token + "</nowiki>");
  }

  function formatInline(runs) {
    let output = "";
    let text = "";
    let bold = false;
    let afterLink = false;
    function flush() {
      // A link already occupies the start of the run, so subsequent spaces stay inline.
      output += afterLink ? quoteText("x" + text).slice(1) : quoteText(text);
      text = "";
    }
    for (const run of runs) {
      if (!run.text) continue;
      if (bold !== run.bold) {
        flush();
        output += "**";
        bold = run.bold;
        afterLink = false;
      }
      if (run.link) {
        flush();
        output += "[[" + (run.unprefixed ? "" : ":") + run.link + "|" + run.text + "]]";
        afterLink = true;
      } else text += run.text;
    }
    flush();
    return output + (bold ? "**" : "");
  }

  function readInline(source) {
    const tokenPattern = /<nowiki>([\s\S]*?)<\/nowiki>|\[\[(:?)([^|\]]+)\|([^\[\]\r\n]+)\]\]|\*\*/g;
    const runs = [];
    let bold = false;
    let offset = 0;
    for (const match of source.matchAll(tokenPattern)) {
      if (match.index > offset) runs.push({ text: source.slice(offset, match.index), bold });
      if (match[1] !== undefined) runs.push({ text: match[1], bold });
      else if (match[2] !== undefined) {
        const [, , prefix, id, label] = match;
        // DokuWiki resolves namespaced links absolutely even without a leading colon.
        // The Move plugin may write this form when it updates an existing link.
        if ((!prefix && !id.includes(":")) || !pageLink(id) || !label.trim() || /\{\{.*\}\}/.test(label)) return null;
        runs.push({ text: label, bold, link: id, unprefixed: !prefix });
      } else bold = !bold;
      offset = match.index + match[0].length;
    }
    if (offset < source.length) runs.push({ text: source.slice(offset), bold });
    return runs;
  }

  function headingText(runs) {
    return runs.map(run => run.text).join("").trim();
  }

  function blockGroups(blocks) {
    let count = 0;
    let previousItem = false;
    for (const { type, runs } of blocks) {
      if (!headingText(runs)) continue;
      if (type !== "item" || !previousItem) count++;
      previousItem = type === "item";
    }
    return count;
  }

  function formatNote({ title, blocks, tagged, studyTags, studyTagAt }, defaultTitle) {
    if (!validNoteTitle(title) || !validNoteTitle(defaultTitle)) throw new Error("A note title must fit on one line.");
    if (studyTags !== undefined &&
        (typeof studyTags !== "string" || normalizeStudyTags(studyTags) !== studyTags ||
         !Number.isInteger(studyTagAt) || studyTagAt < 0)) throw new Error("Invalid study tags.");
    const text = [];
    let list = [];
    for (const { type, runs } of blocks) {
      const plain = headingText(runs);
      if (!plain) continue;
      const line = type === "heading" ? plain : formatInline(runs);
      if (type === "item") {
        list.push("  * " + line);
        continue;
      }
      if (list.length) text.push(list.join("\n"));
      list = [];
      text.push(type === "heading" ? "===== " + line + " =====" : line);
    }
    if (list.length) text.push(list.join("\n"));
    if (studyTags !== undefined) {
      text.splice(studyTagAt, 0, "{{tag>bible-study" + (studyTags ? " " + studyTags : "") + "}}");
    }
    text.unshift("====== " + (title.trim() || defaultTitle) + " ======");
    if (tagged) text.push(journalTag);
    return text.join("\n\n") + "\n";
  }

  function readNote(source, legacyTitle, defaultTitle, isStudyNote = false) {
    const value = source.replace(/\r\n/g, "\n").replace(/^\n+/, "").trimEnd();
    if (!value) return { title: "", blocks: [], tagged: false };
    const lines = value.split("\n");
    const title = lines.shift().match(/^====== (.+) ======$/)?.[1];
    if (!title || !validNoteTitle(title) || !validNoteTitle(defaultTitle)) return null;
    const tagged = lines[lines.length - 1] === journalTag;
    if (tagged) lines.pop();
    const blocks = [];
    let studyTags;
    let studyTagAt;
    for (const line of lines) {
      if (!line.trim()) continue;
      const studyTag = isStudyNote && line.match(/^\{\{tag>bible-study(?: (.+))?\}\}$/);
      if (studyTag) {
        const tags = studyTag[1] || "";
        // Keep the Tag-plugin block at its original position; custom or multiple
        // tag blocks stay in the wiki editor under the normal round-trip guard.
        if (studyTags !== undefined || normalizeStudyTags(tags) !== tags) return null;
        studyTags = tags;
        studyTagAt = blockGroups(blocks);
        continue;
      }
      const heading = line.match(/^===== (.+) =====$/);
      const item = line.match(/^  \* (.+)$/);
      const type = heading ? "heading" : item ? "item" : "paragraph";
      const runs = heading ? [{ text: heading[1], bold: false }] : readInline(item?.[1] ?? line);
      if (!runs) return null;
      blocks.push({ type, runs });
    }
    const note = { title, blocks, tagged, studyTags, studyTagAt };
    // Leave custom templates and wiki markup as they are if this editor could change them.
    if (formatNote(note, defaultTitle).trimEnd() !== value) return null;
    if (!isStudyNote && (title === defaultTitle || (title === legacyTitle && !blocks.length))) note.title = "";
    return note;
  }

  function readBody(body) {
    const blocks = [];
    let runs = [];
    let type = "paragraph";
    function flush() {
      if (runs.length) blocks.push({ type, runs });
      runs = [];
    }
    function visit(node, bold = false) {
      if (node.nodeType === Node.TEXT_NODE) {
        const lines = node.data.replaceAll("\u00a0", " ").split(/[\r\n]+/);
        lines.forEach((text, index) => {
          if (index) flush();
          if (text) runs.push({ text, bold });
        });
        return;
      }
      if (node.nodeType !== Node.ELEMENT_NODE) return;
      if (node.tagName === "BR") {
        flush();
        return;
      }
      const linkedPage = node.dataset?.awNoteLink;
      if (linkedPage && pageLink(linkedPage)) {
        runs.push({ text: node.textContent, bold, link: linkedPage, unprefixed: node.dataset.awNoteLinkUnprefixed === "true" });
        return;
      }
      const previous = type;
      const block = /^(?:P|DIV|H[1-6]|LI|[UO]L)$/.test(node.tagName);
      if (block) {
        flush();
        if (node.tagName === "LI") type = "item";
        else if (/^H[1-6]$/.test(node.tagName) && type !== "item") type = "heading";
      }
      const weight = node.style.fontWeight;
      const strong = bold || /^(?:B|STRONG)$/.test(node.tagName) || weight === "bold" || Number(weight) >= 600;
      for (const child of node.childNodes) visit(child, strong);
      if (block) {
        flush();
        type = previous;
      }
    }
    for (const node of body.childNodes) visit(node);
    flush();
    return blocks;
  }

  function visualLink(id, label, unprefixed) {
    const link = document.createElement("span");
    link.className = "aw-quick-note-link";
    link.contentEditable = "false";
    link.dataset.awNoteLink = id;
    if (unprefixed) link.dataset.awNoteLinkUnprefixed = "true";
    link.textContent = label;
    return link;
  }

  function showBody(body, blocks, isStudyNote) {
    body.replaceChildren();
    let list;
    let writingArea;
    for (let index = 0; index < blocks.length; index++) {
      const { type, runs } = blocks[index];
      const block = document.createElement(type === "heading" ? "h2" : type === "item" ? "li" : "p");
      for (const run of runs) {
        const content = run.link ? visualLink(run.link, run.text, run.unprefixed) : run.text;
        if (run.bold) {
          const bold = document.createElement("strong");
          bold.append(content);
          block.append(bold);
        } else block.append(content);
      }
      if (type === "item") {
        if (!list) {
          list = document.createElement("ul");
          body.append(list);
        }
        list.append(block);
      } else {
        list = undefined;
        body.append(block);
      }
      // A guided heading followed immediately by another heading gives keyboard
      // users no paragraph to type in. Empty visual paragraphs do not change the
      // saved source until the reader actually begins writing.
      if (isStudyNote && type === "heading" &&
          (!blocks[index + 1] || blocks[index + 1].type === "heading")) {
        const paragraph = document.createElement("p");
        paragraph.append(document.createElement("br"));
        body.append(paragraph);
        writingArea ||= paragraph;
      }
    }
    return writingArea;
  }

  function button(label, action) {
    const control = document.createElement("button");
    control.type = "button";
    control.textContent = label;
    control.addEventListener("click", action);
    return control;
  }

  function noteEditingContext(form, action) {
    const field = name => form?.elements.namedItem(name)?.value || "";
    const id = field("id");
    if (!id || !["edit", "preview"].includes(action) || Number(field("rev")) || !["", "."].includes(field("prefix")) || field("suffix")) return null;
    const basename = id.split(":").pop();
    const timestamp = basename.match(/^note_(\d{4}-\d{2}-\d{2})_(\d{2})(\d{2})\d{2}_[a-f0-9]{8}$/);
    const legacyTitle = basename.replaceAll("_", " ");
    const isStudyNote = /^bible:notes:entry:[^:]+$/.test(id);
    const defaultTitle = timestamp ? "Quick note · " + timestamp[1] + " at " + timestamp[2] + ":" + timestamp[3]
      : isStudyNote ? "Study Note" : validNoteTitle(legacyTitle) ? legacyTitle : "Untitled page";
    return { id, legacyTitle, defaultTitle, isQuickNote: Boolean(timestamp), isStudyNote };
  }

  const previewViewKey = "archivewiki.preview-editor-view";
  // The preview is a new document generated by DokuWiki. Remember only the
  // requested editor view, never the writing itself, for that one transition.
  function rememberPreviewView(storage, id, visual) {
    try { storage.setItem(previewViewKey, JSON.stringify({ id, visual })); } catch (_) {}
  }
  function takePreviewView(storage, id, action) {
    try {
      const value = storage.getItem(previewViewKey);
      storage.removeItem(previewViewKey);
      const view = JSON.parse(value);
      return action === "preview" && view?.id === id && view.visual === true;
    } catch (_) { return false; }
  }

  function writingWorkflow(context) {
    const instructions = context.isQuickNote
      ? "An empty title will use the note’s date and time. New Quick Notes begin in the Journal; you can file a saved note in another section. "
      : "";
    return instructions + "Drafts keep unfinished writing without changing the saved page. Choose Preview to check how the page will look, or Save to keep it in the wiki.";
  }

  function install() {
    const editor = document.querySelector("#dw__editform textarea#wiki__text:not([readonly])");
    const form = editor?.form;
    const action = window.JSINFO?.ACT;
    const context = noteEditingContext(form, action);
    if (!context) return;
    const { id, legacyTitle, defaultTitle, isQuickNote, isStudyNote } = context;
    let returnToVisual = false;
    try { returnToVisual = takePreviewView(window.sessionStorage, id, action); } catch (_) {}
    if (!readNote(editor.value, legacyTitle, defaultTitle, isStudyNote)) {
      if (isQuickNote || isStudyNote || returnToVisual) {
        const help = document.createElement("p");
        help.textContent = "This page contains formatting that the visual editor cannot preserve. Continue in the wiki editor to keep it intact.";
        editor.before(help);
      }
      return;
    }
    const editBox = form.closest(".editBox");
    if (!editBox) return;
    const style = document.createElement("style");
    style.textContent = __ARCHIVEWIKI_QUICK_NOTE_CSS__;
    document.head.append(style);

    const panel = document.createElement("section");
    panel.className = "aw-quick-note";
    panel.setAttribute("aria-label", isQuickNote ? "Quick Note" : isStudyNote ? "Study note" : "Visual editor");
    const title = document.createElement("input");
    title.type = "text";
    title.id = "aw-quick-note-title";
    title.autocomplete = "off";
    title.dir = "auto";
    const titleLabel = document.createElement("label");
    titleLabel.htmlFor = title.id;
    titleLabel.textContent = isQuickNote ? "Note title (optional)" : isStudyNote ? "Study note title (optional)" : "Page title";
    if (isQuickNote || isStudyNote) title.placeholder = defaultTitle;
    const titleError = document.createElement("p");
    titleError.id = "aw-quick-note-title-error";
    titleError.setAttribute("role", "status");
    titleError.setAttribute("aria-atomic", "true");
    title.setAttribute("aria-describedby", titleError.id);
    const body = document.createElement("div");
    body.id = "aw-quick-note-body";
    body.contentEditable = "true";
    body.dir = "auto";
    body.setAttribute("role", "textbox");
    body.setAttribute("aria-multiline", "true");
    body.setAttribute("aria-labelledby", "aw-quick-note-body-label");
    const bodyLabel = document.createElement("p");
    bodyLabel.id = "aw-quick-note-body-label";
    bodyLabel.className = "aw-editor-label";
    bodyLabel.textContent = isQuickNote ? "Note body" : isStudyNote ? "Study note body" : "Page body";
    const tagGroup = document.createElement("div");
    tagGroup.hidden = true;
    const tagLabel = document.createElement("label");
    const tagInput = document.createElement("input");
    tagInput.id = "aw-study-note-tags";
    tagInput.type = "text";
    tagInput.dir = "auto";
    tagInput.disabled = true;
    tagInput.autocomplete = "off";
    tagLabel.htmlFor = tagInput.id;
    tagLabel.textContent = "Topic tags (optional)";
    const tagHelp = document.createElement("p");
    tagHelp.id = "aw-study-note-tags-help";
    tagHelp.textContent = "The Bible study tag is included automatically. Separate topics with spaces. Use hyphens or underscores within a topic.";
    const tagError = document.createElement("p");
    tagError.id = "aw-study-note-tags-error";
    tagError.setAttribute("role", "status");
    tagError.setAttribute("aria-atomic", "true");
    tagInput.setAttribute("aria-describedby", tagHelp.id + " " + tagError.id);
    tagGroup.append(tagLabel, tagHelp, tagInput, tagError);
    const writingHelp = document.createElement("p");
    writingHelp.id = "aw-study-note-writing-help";
    writingHelp.textContent = "Write beneath the study headings. Use the formatting buttons for bold text, lists or links.";
    const workflowHelp = document.createElement("p");
    workflowHelp.id = "aw-visual-workflow-help";
    workflowHelp.textContent = writingWorkflow(context);
    body.setAttribute("aria-describedby", (isStudyNote ? writingHelp.id + " " : "") + workflowHelp.id);
    const status = document.createElement("p");
    status.className = "aw-quick-note-feedback";
    status.setAttribute("role", "status");
    status.setAttribute("aria-atomic", "true");

    let visual = false;
    let lastTitle = "";
    let tagged = false;
    let studyTags;
    let studyTagAt;
    let writingArea;
    let range;
    let originalSource;
    let initialVisual;
    function checkTitle() {
      const message = validNoteTitle(title.value) ? ""
        : "Use a single line for the title, without control characters. This title has not been saved; correct it or clear the field.";
      if (titleError.textContent !== message) titleError.textContent = message;
      if (message) {
        title.setAttribute("aria-invalid", "true");
        return false;
      }
      title.removeAttribute("aria-invalid");
      lastTitle = title.value;
      return true;
    }
    function checkStudyTags() {
      if (tagInput.disabled) return true;
      const nextTags = normalizeStudyTags(tagInput.value);
      const message = nextTags === null
        ? "Use at least one letter or number per topic tag. Colons, hyphens and underscores are also allowed. This value has not been saved; correct it or clear the optional field."
        : "";
      if (tagError.textContent !== message) tagError.textContent = message;
      if (message) {
        tagInput.setAttribute("aria-invalid", "true");
        return false;
      }
      tagInput.removeAttribute("aria-invalid");
      studyTags = nextTags;
      return true;
    }
    function sync() {
      const titleValid = checkTitle();
      const tagsValid = checkStudyTags();
      const blocks = readBody(body);
      // Keep saving valid writing even when one optional field is invalid.
      // Do not silently overwrite a previously saved title or tags.
      const note = formatNote({ title: lastTitle, blocks, tagged, studyTags, studyTagAt }, defaultTitle);
      const value = initialVisual === note ? originalSource : note;
      if (editor.value !== value) {
        editor.value = value;
        editor.dispatchEvent(new Event("input", { bubbles: true }));
      }
      return titleValid && tagsValid;
    }
    function readyToLeave(showFeedback, forSave = false) {
      if (!visual) return true;
      const valid = sync();
      if (!valid) {
        if (showFeedback) (title.hasAttribute("aria-invalid") ? title : tagInput).focus();
        return false;
      }
      if (forSave && !title.value.trim() && !body.textContent.trim()) {
        if (showFeedback) {
          status.textContent = "Add a title or write something before saving this note.";
          body.focus();
        }
        return false;
      }
      return true;
    }
    // The draft guard must check fields that the visual serializer cannot put
    // into the wiki source, not merely the last serialized editor.value.
    window.archivewikiVisualDraftReady = readyToLeave;
    function focusWriting() {
      body.focus();
      if (writingArea && isStudyNote && Number(form.elements.namedItem("date")?.value) === 0 &&
          body.contains(writingArea)) {
        const caret = document.createRange();
        caret.selectNodeContents(writingArea);
        caret.collapse(true);
        const selection = window.getSelection();
        selection.removeAllRanges();
        selection.addRange(caret);
        saveSelection();
      }
    }
    window.archivewikiFocusVisualEditor = function () {
      if (!visual) return false;
      focusWriting();
      return true;
    };
    function openVisual(moveFocus) {
      const model = readNote(editor.value, legacyTitle, defaultTitle, isStudyNote);
      if (!model) {
        status.textContent = "This page uses formatting available in the wiki editor. Continue editing here to preserve it.";
        return;
      }
      title.value = model.title;
      lastTitle = model.title;
      titleError.textContent = "";
      title.removeAttribute("aria-invalid");
      tagged = model.tagged;
      studyTags = model.studyTags;
      studyTagAt = model.studyTagAt;
      tagInput.value = studyTags ?? "";
      tagGroup.hidden = studyTags === undefined;
      tagInput.disabled = tagGroup.hidden;
      tagError.textContent = "";
      tagInput.removeAttribute("aria-invalid");
      originalSource = editor.value;
      writingArea = showBody(body, model.blocks, isStudyNote);
      initialVisual = formatNote(model, defaultTitle);
      range = undefined;
      status.textContent = "";
      visual = true;
      panel.hidden = false;
      editBox.classList.add("aw-quick-note-active");
      toVisual.hidden = true;
      if (moveFocus) focusWriting();
    }
    const toVisual = button("Open visual editor", () => openVisual(true));
    const toWiki = button("Use wiki editor", () => {
      if (!readyToLeave(true)) return;
      tagInput.disabled = true;
      closePicker(false);
      visual = false;
      panel.hidden = true;
      editBox.classList.remove("aw-quick-note-active");
      toVisual.hidden = false;
      editor.focus();
    });

    function saveSelection() {
      const selection = window.getSelection();
      if (selection.rangeCount && body.contains(selection.anchorNode) && body.contains(selection.focusNode)) {
        range = selection.getRangeAt(0).cloneRange();
        const anchor = selection.anchorNode;
        const context = anchor.nodeType === Node.ELEMENT_NODE ? anchor : anchor.parentElement;
        boldButton.setAttribute("aria-pressed", String(document.queryCommandState("bold")));
        headingButton.setAttribute("aria-pressed", String(Boolean(context.closest("h2"))));
        listButton.setAttribute("aria-pressed", String(Boolean(context.closest("ul"))));
      }
    }
    function command(name, value = null) {
      body.focus();
      if (range && body.contains(range.commonAncestorContainer)) {
        const selection = window.getSelection();
        selection.removeAllRanges();
        selection.addRange(range);
      }
      const applied = document.execCommand(name, false, value);
      sync();
      saveSelection();
      return applied;
    }
    const formats = document.createElement("div");
    formats.className = "aw-quick-note-formats";
    formats.setAttribute("role", "group");
    formats.setAttribute("aria-label", "Note formatting");
    const boldButton = button("Bold", () => command("bold"));
    const headingButton = button("Heading", () => {
      const start = range?.startContainer;
      const block = start && (start.nodeType === Node.ELEMENT_NODE ? start : start.parentElement)?.closest("p, li, div");
      const blockHasLink = block && block !== body && block.querySelector("[data-aw-note-link]");
      const selectionHasLink = range && Array.from(body.querySelectorAll("[data-aw-note-link]")).some(link => range.intersectsNode(link));
      if (blockHasLink || selectionHasLink) {
        status.textContent = "A heading cannot contain page links. Keep the link in a paragraph or list.";
        return;
      }
      command("formatBlock", headingButton.getAttribute("aria-pressed") === "true" ? "P" : "H2");
    });
    const listButton = button("Bulleted list", () => command("insertUnorderedList"));
    for (const control of [boldButton, headingButton, listButton]) control.setAttribute("aria-pressed", "false");

    const picker = document.createElement("div");
    picker.id = "aw-quick-note-link-picker";
    picker.className = "aw-quick-note-link-picker";
    picker.hidden = true;
    const queryLabel = document.createElement("label");
    queryLabel.htmlFor = "aw-quick-note-link-query";
    queryLabel.textContent = "Find a page by title";
    const query = document.createElement("input");
    query.id = queryLabel.htmlFor;
    query.type = "search";
    query.autocomplete = "off";
    query.dir = "auto";
    const searchStatus = document.createElement("p");
    searchStatus.setAttribute("role", "status");
    searchStatus.setAttribute("aria-atomic", "true");
    const matches = document.createElement("ul");
    matches.setAttribute("role", "list");
    matches.setAttribute("aria-label", "Matching pages");
    let linkTimer;
    let linkLookup;
    let linkComposing = false;
    function stopLinkSearch() {
      clearTimeout(linkTimer);
      linkLookup?.abort();
      linkLookup = undefined;
    }
    function closePicker(moveFocus) {
      stopLinkSearch();
      picker.hidden = true;
      linkButton.setAttribute("aria-expanded", "false");
      if (moveFocus) linkButton.focus();
    }
    function insertPageLink(page) {
      const label = page.title.trim().replace(/[\r\n]+/g, " ")
        .replaceAll("[", "［").replaceAll("]", "］").replaceAll("{{", "｛｛").replaceAll("}}", "｝｝");
      const caret = range?.cloneRange() || document.createRange();
      if (!range) caret.selectNodeContents(body);
      caret.collapse(false);
      const start = caret.startContainer;
      const element = start.nodeType === Node.ELEMENT_NODE ? start : start.parentElement;
      if (element?.closest("h2")) {
        closePicker(true);
        status.textContent = "Put the cursor in a paragraph or list to add a link.";
        return;
      }
      const nearLink = element?.closest("[data-aw-note-link]");
      if (nearLink) caret.setStartAfter(nearLink);
      range = caret;
      closePicker(false);
      const added = command("insertHTML", visualLink(page.id, label).outerHTML + " ");
      status.textContent = added ? "Added a link to " + page.title.trim() + "." :
        "Could not add the link. Put the cursor in the note body and try again.";
    }
    async function findPages(value) {
      const request = new AbortController();
      linkLookup = request;
      searchStatus.textContent = "Looking for matching pages…";
      const timeout = setTimeout(() => {
        if (linkLookup !== request) return;
        request.abort();
        linkLookup = undefined;
        searchStatus.textContent = "Page lookup timed out. Try searching again.";
      }, 8000);
      try {
        const params = new URLSearchParams({ q: value });
        const response = await fetch("/_archivewiki/page-titles?" + params, { signal: request.signal });
        if (!response.ok) throw new Error("Lookup failed");
        const pages = await response.json();
        if (linkLookup !== request || picker.hidden || query.value.trim() !== value) return;
        if (!Array.isArray(pages)) throw new Error("Lookup failed");
        const wanted = linkPages(pages, id);
        for (const page of wanted) {
          const item = document.createElement("li");
          item.append(button(page.label, () => insertPageLink(page)));
          matches.append(item);
        }
        searchStatus.textContent = wanted.length === 0 ? "No matching pages." :
          (wanted.length === 1 ? "1 matching page." : wanted.length + " matching pages.") +
          " Use Tab or Down Arrow to select a page, or Escape to cancel.";
      } catch (_) {
        if (linkLookup === request) searchStatus.textContent = "Could not find pages. Try searching again.";
      } finally {
        clearTimeout(timeout);
        if (linkLookup === request) linkLookup = undefined;
      }
    }

    const linkButton = button("Link to a page", () => {
      if (!picker.hidden) {
        closePicker(true);
        return;
      }
      saveSelection();
      linkComposing = false;
      query.value = "";
      matches.replaceChildren();
      searchStatus.textContent = "";
      status.textContent = "";
      picker.hidden = false;
      linkButton.setAttribute("aria-expanded", "true");
      query.focus();
    });
    linkButton.setAttribute("aria-controls", picker.id);
    linkButton.setAttribute("aria-expanded", "false");
    function queueLinkSearch() {
      stopLinkSearch();
      matches.replaceChildren();
      searchStatus.textContent = "";
      const value = query.value.trim();
      if (value && !linkComposing) linkTimer = setTimeout(() => findPages(value), 250);
    }
    query.addEventListener("input", event => {
      if (!event.isComposing) queueLinkSearch();
    });
    query.addEventListener("compositionstart", () => {
      linkComposing = true;
      queueLinkSearch();
    });
    query.addEventListener("compositionend", () => {
      linkComposing = false;
      queueLinkSearch();
    });
    picker.addEventListener("keydown", event => {
      if (event.isComposing || linkComposing || event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
      if (event.key === "Escape") {
        event.preventDefault();
        closePicker(true);
        return;
      }
      if (event.target === query && event.key === "Enter") {
        event.preventDefault();
        matches.querySelector("button")?.focus();
        return;
      }
      if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
      const buttons = Array.from(matches.querySelectorAll("button"));
      const current = buttons.indexOf(event.target);
      if (current === -1 && (event.target !== query || event.key === "ArrowUp")) return;
      const nextIndex = event.key === "ArrowDown" ? current + 1 : current - 1;
      const next = nextIndex === -1 ? query : buttons[nextIndex];
      if (!next) return;
      event.preventDefault();
      next.focus();
    });
    picker.append(queryLabel, query, searchStatus, matches, button("Cancel linking", () => closePicker(true)));
    formats.append(boldButton, headingButton, listButton, linkButton);

    const prompts = document.createElement("details");
    const summary = document.createElement("summary");
    summary.textContent = "Writing prompts";
    const ideas = document.createElement("ul");
    const writingPrompts = isStudyNote
      ? ["What do you notice in this passage?", "What questions do you have?", "How does this passage connect to your life or other passages?"]
      : ["What do you want to remember?", "What happened?", "What is one thing you want to do next?"];
    for (const text of writingPrompts) {
      const item = document.createElement("li");
      item.textContent = text;
      ideas.append(item);
    }
    prompts.append(summary, ideas);
    panel.append(workflowHelp, titleLabel, title, titleError);
    if (isStudyNote) panel.append(tagGroup);
    panel.append(bodyLabel);
    if (isStudyNote) panel.append(writingHelp);
    panel.append(formats, picker, body, prompts, toWiki);
    panel.hidden = true;
    editor.before(panel, toVisual, status);

    title.addEventListener("input", sync);
    tagInput.addEventListener("input", sync);
    body.addEventListener("input", sync);
    body.addEventListener("beforeinput", event => {
      if (event.inputType?.startsWith("format") && event.inputType !== "formatBold") event.preventDefault();
    });
    body.addEventListener("paste", event => {
      event.preventDefault();
      saveSelection();
      if (event.clipboardData) command("insertText", event.clipboardData.getData("text/plain"));
    });
    body.addEventListener("drop", event => event.preventDefault());
    document.addEventListener("selectionchange", saveSelection);
    const previewButton = form.querySelector('button[name="do[preview]"]');
    let previewClicked = false;
    previewButton?.addEventListener("click", () => {
      previewClicked = true;
      setTimeout(() => { previewClicked = false; }, 0);
    });
    form.addEventListener("submit", event => {
      const submittingPreview = event.submitter ? event.submitter.name === "do[preview]"
        : previewClicked || (previewButton && document.activeElement === previewButton);
      if (visual && event.submitter?.name === "do[save]") {
        // Explicit validation works even if the core wiki form disables native
        // validation, and does not trap users who choose Cancel instead.
        if (!readyToLeave(true, true)) {
          event.preventDefault();
          return;
        }
      }
      if (visual) sync();
      if (submittingPreview && !event.defaultPrevented) {
        // The application's draft guard may intercept and replay the submit;
        // remember the view only when the form is actually ready to submit.
        try { rememberPreviewView(window.sessionStorage, id, visual); } catch (_) {}
      }
    }, true);
    if (action !== "preview" || returnToVisual) openVisual(false);

    // DokuWiki can focus its source field during setup. Only redirect initial focus from that field.
    function focusNote() {
      if (action !== "preview" && visual && (document.activeElement === document.body || document.activeElement === editor)) {
        focusWriting();
      }
    }
    if (document.readyState === "complete") requestAnimationFrame(focusNote);
    else window.addEventListener("load", () => requestAnimationFrame(focusNote), { once: true });
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", install, { once: true });
  else install();
})();
