(function () {
  const writingViewKey = "archivewiki.simple-writing-view";

  function applyPendingPageTitle(editor) {
    if (!window.location?.search) return;
    const token = new URLSearchParams(window.location.search).get("aw_title_seed");
    if (!token) return;
    const key = "archivewiki.new-page-title";
    let pending;
    try {
      pending = JSON.parse(window.sessionStorage.getItem(key) || "null");
      if (!pending || pending.token !== token) return;
      window.sessionStorage.removeItem(key);
    } catch (_) { return; }
    if (window.JSINFO?.ACT !== "edit" || pending.id !== window.JSINFO.id || editor.readOnly || editor.value !== "") return;
    if (document.getElementById("draft__status")?.textContent.trim()) return;
    const title = pending.title;
    // DokuWiki's heading renderer treats its content as literal text. Never
    // accept a multi-line seed or replace a pre-existing/template/draft value.
    if (typeof title !== "string" || !title || title !== title.trim() || title.length > 120 || /[\u0000-\u001f\u007f\u2028\u2029]/u.test(title)) return;
    editor.value = "====== " + title + " ======\n\n";
    editor.dispatchEvent(new Event("input", { bubbles: true }));
    editor.dispatchEvent(new Event("change", { bubbles: true }));
    editor.setSelectionRange(editor.value.length, editor.value.length);
  }

  function preparePreview(editor, box) {
    if (window.JSINFO?.ACT !== "preview") return;
    const start = box.parentElement.querySelector(":scope > #scroll__here");
    const preview = box.parentElement.querySelector(":scope > .preview");
    if (!start || !preview) return;

    let heading = start.nextElementSibling;
    if (!heading?.matches("h1, h2")) {
      heading = document.createElement("h2");
      heading.textContent = "Page preview";
      preview.before(heading);
    }
    heading.tabIndex = -1;

    const resume = document.createElement("button");
    resume.type = "button";
    resume.textContent = "Return to editing";
    resume.setAttribute("aria-controls", editor.id);
    resume.addEventListener("click", () => {
      // Visual notes may keep their writing view after preview. Do not send
      // focus to the hidden source field in that case.
      if (window.archivewikiFocusVisualEditor?.()) return;
      editor.focus({ preventScroll: true });
      editor.scrollIntoView({ block: "center" });
    });
    const actions = document.createElement("p");
    actions.append(resume);
    preview.before(actions);

    function moveFocus() {
      if (document.getElementById("aw-quick-note-body")) {
        resume.setAttribute("aria-controls", editor.id + " aw-quick-note-body");
      }
      // DokuWiki focuses the textarea while initializing. Leave any other interaction alone.
      if (document.activeElement !== editor && document.activeElement !== document.body) return;
      heading.focus({ preventScroll: true });
      heading.scrollIntoView({ block: "center" });
    }
    // WebKit may suppress animation frames while a preview is being prepared
    // in an inactive window. Schedule focus after load without waiting for paint.
    if (document.readyState === "complete") setTimeout(moveFocus, 0);
    else window.addEventListener("load", () => setTimeout(moveFocus, 0), { once: true });
  }

  function installEditorUi() {
    const editor = document.querySelector("#dw__editform textarea#wiki__text");
    if (!editor || document.getElementById("archivewiki-page-content-label")) return;

    const label = document.createElement("label");
    label.id = "archivewiki-page-content-label";
    label.className = "aw-editor-label";
    label.htmlFor = editor.id;
    label.textContent = "Page content";
    const form = editor.form;
    editor.before(label);

    const box = form.closest(".editBox");
    if (!box) return;
    // Keep screen-reader browse navigation around the standard form controls.
    if (box.getAttribute("role") === "application") box.removeAttribute("role");
    if (editor.readOnly) return;
    applyPendingPageTitle(editor);
    preparePreview(editor, box);

    const advancedTools = box.querySelector(":scope > .toolbar");
    if (!advancedTools) return;
    const controls = document.createElement("div");
    controls.className = "aw-editor-controls";
    const toggle = document.createElement("button");
    toggle.type = "button";
    toggle.textContent = "Simple writing view";
    controls.append(toggle);
    const viewHelp = document.createElement("p");
    viewHelp.id = "archivewiki-writing-view-help";
    toggle.setAttribute("aria-describedby", viewHelp.id);
    controls.append(viewHelp);

    const basicTools = document.createElement("div");
    basicTools.id = "archivewiki-basic-writing-tools";
    basicTools.className = "aw-editor-basic-tools";
    advancedTools.id ||= "archivewiki-full-formatting-tools";
    toggle.setAttribute("aria-controls", basicTools.id + " " + advancedTools.id);

    const instructions = document.createElement("p");
    instructions.textContent = "Write in your own words. Select words before choosing a formatting button, then use Preview to see how the page will look.";
    basicTools.append(instructions);

    const formats = [
      { label: "Bold", open: "**", close: "**", sample: "bold text", action: window.tb_format },
      { label: "Italic", open: "//", close: "//", sample: "italic text", action: window.tb_format },
      { label: "Bulleted list", open: "  * ", close: "", sample: "list item", action: window.tb_formatln }
    ].filter(format => typeof format.action === "function");
    if (formats.length) {
      const row = document.createElement("div");
      row.className = "aw-editor-format-buttons";
      row.setAttribute("role", "group");
      row.setAttribute("aria-label", "Basic formatting");
      formats.forEach(({ label, open, close, sample, action }) => {
        const button = document.createElement("button");
        button.type = "button";
        button.textContent = label;
        button.setAttribute("aria-controls", editor.id);
        button.addEventListener("click", function () {
          const previous = editor.value;
          action(button, { open, close, sample }, editor.id);
          if (editor.value !== previous) {
            editor.dispatchEvent(new Event("input", { bubbles: true }));
            editor.dispatchEvent(new Event("change", { bubbles: true }));
          }
        });
        row.append(button);
      });
      basicTools.append(row);
    }
    controls.append(basicTools);
    advancedTools.before(controls);

    let simple = false;
    try { simple = window.localStorage.getItem(writingViewKey) === "true"; } catch (_) {}

    function showWritingView() {
      toggle.setAttribute("aria-pressed", String(simple));
      box.toggleAttribute("data-aw-simple-writing", simple);
      advancedTools.hidden = simple;
      basicTools.hidden = !simple;
      viewHelp.textContent = simple
        ? "Simple writing view is on. Turn it off to see all formatting tools."
        : "Simple writing view is off. Turn it on to show only common formatting tools.";
    }

    toggle.addEventListener("click", function () {
      simple = !simple;
      showWritingView();
      try { window.localStorage.setItem(writingViewKey, String(simple)); } catch (_) {}
    });
    showWritingView();
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", installEditorUi, { once: true });
  } else {
    installEditorUi();
  }
})();
