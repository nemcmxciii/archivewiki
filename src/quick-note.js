// The visual editor writes a small DokuWiki subset to the existing edit form.
(function () {
  const journalTag = "{{tag>journal}}";
  const literalTokens =
    /%%|\/\/|''|\(\(|\)\)|&(?:[a-z]+|#\d+|#x[\da-f]+);|[\[\]{}_*\\~<|^\x60]|^(?:\s+|[-=]{2,}|>+|#{1,6}\s+|(?:\d+[.)]|[-+])\s+)/gi;
  const pageIdPattern = /^[\p{L}\p{N}\p{M}_-][\p{L}\p{N}\p{M}_.-]*(?::[\p{L}\p{N}\p{M}_-][\p{L}\p{N}\p{M}_.-]*)*$/u;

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
        if ((!prefix && !id.includes(":")) || !pageIdPattern.test(id) || !label.trim() || /\{\{.*\}\}/.test(label)) return null;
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

  function formatNote({ title, blocks, tagged }, defaultTitle) {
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
    text.unshift("====== " + (title.trim() || defaultTitle) + " ======");
    if (tagged) text.push(journalTag);
    return text.join("\n\n") + "\n";
  }

  function readNote(source, legacyTitle, defaultTitle) {
    const value = source.replace(/\r\n/g, "\n").replace(/^\n+/, "").trimEnd();
    if (!value) return { title: "", blocks: [], tagged: false };
    const lines = value.split("\n");
    const title = lines.shift().match(/^====== (.+) ======$/)?.[1];
    if (!title) return null;
    const tagged = lines[lines.length - 1] === journalTag;
    if (tagged) lines.pop();
    const blocks = [];
    for (const line of lines) {
      if (!line.trim()) continue;
      const heading = line.match(/^===== (.+) =====$/);
      const item = line.match(/^  \* (.+)$/);
      const type = heading ? "heading" : item ? "item" : "paragraph";
      const runs = heading ? [{ text: heading[1], bold: false }] : readInline(item?.[1] ?? line);
      if (!runs) return null;
      blocks.push({ type, runs });
    }
    const note = { title, blocks, tagged };
    // Leave custom templates and wiki markup as they are if this editor could change them.
    if (formatNote(note, defaultTitle).trimEnd() !== value) return null;
    if (title === defaultTitle || (title === legacyTitle && !blocks.length)) note.title = "";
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
      if (linkedPage && pageIdPattern.test(linkedPage)) {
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

  function showBody(body, blocks) {
    body.replaceChildren();
    let list;
    for (const { type, runs } of blocks) {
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
    }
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
    if (!id || action !== "edit" || Number(field("rev")) || !["", "."].includes(field("prefix")) || field("suffix")) return null;
    const basename = id.split(":").pop();
    const timestamp = basename.match(/^note_(\d{4}-\d{2}-\d{2})_(\d{2})(\d{2})\d{2}_[a-f0-9]{8}$/);
    const legacyTitle = basename.replaceAll("_", " ");
    const defaultTitle = timestamp ? "Quick note · " + timestamp[1] + " at " + timestamp[2] + ":" + timestamp[3] : legacyTitle;
    return { id, legacyTitle, defaultTitle, isQuickNote: Boolean(timestamp) };
  }

  function install() {
    const editor = document.querySelector("#dw__editform textarea#wiki__text:not([readonly])");
    const form = editor?.form;
    const context = noteEditingContext(form, window.JSINFO?.ACT);
    if (!context) return;
    const { id, legacyTitle, defaultTitle, isQuickNote } = context;
    if (!readNote(editor.value, legacyTitle, defaultTitle)) return;
    const editBox = form.closest(".editBox");
    if (!editBox) return;
    const style = document.createElement("style");
    style.textContent = __ARCHIVEWIKI_QUICK_NOTE_CSS__;
    document.head.append(style);

    const panel = document.createElement("section");
    panel.className = "aw-quick-note";
    panel.setAttribute("aria-label", isQuickNote ? "Quick Note" : "Visual editor");
    const title = document.createElement("input");
    title.type = "text";
    title.id = "aw-quick-note-title";
    title.autocomplete = "off";
    title.dir = "auto";
    const titleLabel = document.createElement("label");
    titleLabel.htmlFor = title.id;
    titleLabel.textContent = isQuickNote ? "Note title (optional)" : "Page title";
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
    bodyLabel.textContent = isQuickNote ? "Note body" : "Page body";
    const status = document.createElement("p");
    status.className = "aw-quick-note-feedback";
    status.setAttribute("role", "status");
    status.setAttribute("aria-atomic", "true");

    let visual = false;
    let tagged = false;
    let range;
    let originalSource;
    let initialVisual;
    function sync() {
      const blocks = readBody(body);
      const note = formatNote({ title: title.value, blocks, tagged }, defaultTitle);
      const value = initialVisual === note ? originalSource : note;
      if (editor.value === value) return;
      editor.value = value;
      editor.dispatchEvent(new Event("input", { bubbles: true }));
    }
    function openVisual(moveFocus) {
      const model = readNote(editor.value, legacyTitle, defaultTitle);
      if (!model) {
        status.textContent = "This page uses formatting available in the wiki editor. Continue editing here to preserve it.";
        return;
      }
      title.value = model.title;
      tagged = model.tagged;
      originalSource = editor.value;
      showBody(body, model.blocks);
      initialVisual = formatNote(model, defaultTitle);
      range = undefined;
      status.textContent = "";
      visual = true;
      panel.hidden = false;
      editBox.classList.add("aw-quick-note-active");
      toVisual.hidden = true;
      if (moveFocus) body.focus();
    }
    const toVisual = button("Open visual editor", () => openVisual(true));
    const toWiki = button("Use wiki editor", () => {
      sync();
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
      try {
        const params = new URLSearchParams({ q: value });
        const response = await fetch("/_archivewiki/page-titles?" + params, { signal: request.signal });
        if (!response.ok) throw new Error("Lookup failed");
        const pages = await response.json();
        if (linkLookup !== request || picker.hidden) return;
        const wanted = Array.isArray(pages) ? pages.filter(page => page &&
          typeof page.id === "string" && page.id !== id && pageIdPattern.test(page.id) &&
          typeof page.title === "string" && page.title.trim()) : [];
        for (const page of wanted) {
          const item = document.createElement("li");
          const duplicate = wanted.some(other => other !== page && other.title === page.title);
          item.append(button(duplicate ? page.title + " (" + page.id.replaceAll(":", " / ") + ")" : page.title,
            () => insertPageLink(page)));
          matches.append(item);
        }
        searchStatus.textContent = wanted.length === 0 ? "No matching pages." :
          wanted.length === 1 ? "1 matching page." : wanted.length + " matching pages.";
      } catch (_) {
        if (linkLookup === request) searchStatus.textContent = "Could not find pages. Try searching again.";
      }
    }

    const linkButton = button("Link to a page", () => {
      if (!picker.hidden) {
        closePicker(true);
        return;
      }
      saveSelection();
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
    query.addEventListener("input", event => {
      stopLinkSearch();
      matches.replaceChildren();
      searchStatus.textContent = "";
      const value = query.value.trim();
      if (value && !event.isComposing) linkTimer = setTimeout(() => findPages(value), 250);
    });
    picker.addEventListener("keydown", event => {
      if (event.isComposing || event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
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
    for (const text of ["What do you want to remember?", "What happened?", "What is one thing you want to do next?"]) {
      const item = document.createElement("li");
      item.textContent = text;
      ideas.append(item);
    }
    prompts.append(summary, ideas);
    panel.append(titleLabel, title, bodyLabel, formats, picker, body, prompts, toWiki);
    panel.hidden = true;
    editor.before(panel, toVisual, status);

    title.addEventListener("input", sync);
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
    form.addEventListener("submit", event => {
      if (!visual) return;
      if (event.submitter?.name === "do[save]" && !title.value.trim() && !body.textContent.trim()) {
        event.preventDefault();
        status.textContent = "Add a title or write something before saving this note.";
        body.focus();
        return;
      }
      sync();
    }, true);
    openVisual(false);

    // DokuWiki can focus its source field during setup. Only redirect initial focus from that field.
    function focusNote() {
      if (visual && (document.activeElement === document.body || document.activeElement === editor)) {
        body.focus();
      }
    }
    if (document.readyState === "complete") requestAnimationFrame(focusNote);
    else window.addEventListener("load", () => requestAnimationFrame(focusNote), { once: true });
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", install, { once: true });
  else install();
})();
