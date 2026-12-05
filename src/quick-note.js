// The visual editor writes a small DokuWiki subset to the existing edit form.
(function () {
  const journalTag = "{{tag>journal}}";
  const literalTokens =
    /%%|\/\/|''|\(\(|\)\)|&(?:[a-z]+|#\d+|#x[\da-f]+);|[\[\]{}_*\\~<|^\x60]|^(?:\s+|[-=]{2,}|>+|#{1,6}\s+|(?:\d+[.)]|[-+])\s+)/gi;

  function quoteText(text) {
    return text.replace(literalTokens, token => "<nowiki>" + token + "</nowiki>");
  }

  function formatInline(runs) {
    const merged = [];
    for (const run of runs) {
      if (!run.text) continue;
      const last = merged[merged.length - 1];
      if (last?.bold === run.bold) last.text += run.text;
      else merged.push({ ...run });
    }
    return merged.map(({ text, bold }) => bold ? "**" + quoteText(text) + "**" : quoteText(text)).join("");
  }

  function readInline(source) {
    const tokenPattern = /<nowiki>([\s\S]*?)<\/nowiki>|\*\*/g;
    const runs = [];
    let bold = false;
    let offset = 0;
    for (const match of source.matchAll(tokenPattern)) {
      if (match.index > offset) runs.push({ text: source.slice(offset, match.index), bold });
      if (match[1] === undefined) bold = !bold;
      else runs.push({ text: match[1], bold });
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
    const value = source.replace(/\r\n/g, "\n").replace(/^\n+|\n+$/g, "");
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

  function showBody(body, blocks) {
    body.replaceChildren();
    let list;
    for (const { type, runs } of blocks) {
      const block = document.createElement(type === "heading" ? "h2" : type === "item" ? "li" : "p");
      for (const run of runs) {
        if (!run.bold) block.append(run.text);
        else {
          const bold = document.createElement("strong");
          bold.textContent = run.text;
          block.append(bold);
        }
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

  function install() {
    const editor = document.querySelector("#dw__editform textarea#wiki__text:not([readonly])");
    const form = editor?.form;
    const id = form?.elements.namedItem("id")?.value || "";
    const date = form?.elements.namedItem("date");
    const noteId = id.match(/^journal:note_(\d{4}-\d{2}-\d{2})_(\d{2})(\d{2})\d{2}_[a-f0-9]{8}$/);
    // Recovering a draft can put the draft timestamp in the date field even before a page exists.
    const unpublished = (date && Number(date.value) === 0)
      || document.getElementById("dokuwiki__top")?.classList.contains("notFound");
    if (!noteId || !unpublished || window.JSINFO?.ACT !== "edit") return;
    const editBox = form.closest(".editBox");
    if (!editBox) return;
    const style = document.createElement("style");
    style.textContent = __ARCHIVEWIKI_QUICK_NOTE_CSS__;
    document.head.append(style);

    const defaultTitle = "Quick note · " + noteId[1] + " at " + noteId[2] + ":" + noteId[3];
    const legacyTitle = id.split(":").pop().replaceAll("_", " ");
    const panel = document.createElement("section");
    panel.className = "aw-quick-note";
    panel.setAttribute("aria-label", "Quick Note");
    const title = document.createElement("input");
    title.type = "text";
    title.id = "aw-quick-note-title";
    title.autocomplete = "off";
    title.dir = "auto";
    const titleLabel = document.createElement("label");
    titleLabel.htmlFor = title.id;
    titleLabel.textContent = "Note title (optional)";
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
    bodyLabel.textContent = "Note body";
    const status = document.createElement("p");
    status.className = "aw-quick-note-feedback";
    status.setAttribute("role", "status");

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
        status.textContent = "This draft uses wiki formatting. Keep editing it in the wiki editor to preserve that formatting.";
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
      if (moveFocus) (model.title || model.blocks.length ? body : title).focus();
    }
    const toVisual = button("Open visual editor", () => openVisual(true));
    const toWiki = button("Use wiki editor", () => {
      sync();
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
      document.execCommand(name, false, value);
      sync();
      saveSelection();
    }
    const formats = document.createElement("div");
    formats.className = "aw-quick-note-formats";
    formats.setAttribute("role", "group");
    formats.setAttribute("aria-label", "Note formatting");
    const boldButton = button("Bold", () => command("bold"));
    const headingButton = button("Heading", () => command("formatBlock",
      headingButton.getAttribute("aria-pressed") === "true" ? "P" : "H2"));
    const listButton = button("Bulleted list", () => command("insertUnorderedList"));
    for (const control of [boldButton, headingButton, listButton]) control.setAttribute("aria-pressed", "false");
    formats.append(boldButton, headingButton, listButton);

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
    panel.append(titleLabel, title, bodyLabel, formats, body, prompts, toWiki);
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
        (title.value || body.firstChild ? body : title).focus();
      }
    }
    if (document.readyState === "complete") requestAnimationFrame(focusNote);
    else window.addEventListener("load", () => requestAnimationFrame(focusNote), { once: true });
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", install, { once: true });
  else install();
})();
