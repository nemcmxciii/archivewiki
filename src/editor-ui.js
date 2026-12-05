(function () {
  const writingViewKey = "archivewiki.simple-writing-view";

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
      editor.focus({ preventScroll: true });
      editor.scrollIntoView({ block: "center" });
    });
    const actions = document.createElement("p");
    actions.append(resume);
    preview.before(actions);

    function moveFocus() {
      // DokuWiki focuses the textarea while initializing. Leave any other interaction alone.
      if (document.activeElement !== editor && document.activeElement !== document.body) return;
      heading.focus({ preventScroll: true });
      heading.scrollIntoView({ block: "center" });
    }
    if (document.readyState === "complete") requestAnimationFrame(moveFocus);
    else window.addEventListener("load", () => requestAnimationFrame(moveFocus), { once: true });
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
    preparePreview(editor, box);

    const advancedTools = box.querySelector(":scope > .toolbar");
    if (!advancedTools) return;
    const controls = document.createElement("div");
    controls.className = "aw-editor-controls";
    const toggle = document.createElement("button");
    toggle.type = "button";
    toggle.textContent = "Simple writing view";
    controls.append(toggle);

    const basicTools = document.createElement("div");
    basicTools.id = "archivewiki-basic-writing-tools";
    basicTools.className = "aw-editor-basic-tools";
    toggle.setAttribute("aria-controls", basicTools.id);

    const instructions = document.createElement("p");
    instructions.textContent = "Write in your own words. Use Preview to see how the page will look.";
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
