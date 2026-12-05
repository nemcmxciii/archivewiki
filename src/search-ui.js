function labelArchiveSearch() {
  const input = document.getElementById("qsearch__in");
  if (!input?.form) return;
  if (!input.labels.length && !input.hasAttribute("aria-label") && !input.hasAttribute("aria-labelledby")) {
    const label = document.createElement("label");
    label.className = "aw-archive-search-label";
    label.htmlFor = input.id;
    label.textContent = "Search the archive";
    input.before(label);
  }

  const form = input.form;
  const fallback = document.getElementById("qsearch__out");
  const submit = form.querySelector('button[type="submit"]');
  if (submit) {
    submit.textContent = "Search page text";
    submit.removeAttribute("title");
  }
  if (!fallback || !form.contains(fallback)) return;

  const style = document.createElement("style");
  style.textContent = `
    #dw__search.aw-title-search { max-inline-size: 100%; }
    #dw__search.aw-title-search > .no { text-align: start; }
    #dw__search.aw-title-search button { white-space: normal; }
    #aw-archive-search-results {
      box-sizing: border-box;
      max-block-size: min(18rem, 46vh);
      overflow: auto;
      margin-block-start: .35rem;
      padding: .3rem .55rem;
      border: 1px solid var(--aw-terminal-line, #58955c);
      background: var(--aw-terminal-surface, #17281b);
      color: var(--aw-terminal-text, #b2edac);
      overflow-wrap: anywhere;
    }
    #aw-archive-search-results p { margin: .15rem 0; font-weight: 700; }
    #aw-archive-search-results ul { display: block; margin: 0; padding: 0; list-style: none; }
    #aw-archive-search-results a { display: block; padding: .25rem .15rem; color: inherit; }
    #aw-archive-search-results a:focus-visible {
      outline: 2px solid var(--aw-terminal-focus, #cef7c8);
      outline-offset: -2px;
    }
    @media (max-width: 40rem) {
      #dokuwiki__sitetools #dw__search.aw-title-search { float: none; width: 100%; }
    }
  `;
  document.head.append(style);
  form.classList.add("aw-title-search");

  const results = document.createElement("section");
  results.id = "aw-archive-search-results";
  results.hidden = true;
  const heading = document.createElement("p");
  heading.id = "aw-archive-search-heading";
  heading.textContent = "Matching page titles";
  results.setAttribute("aria-labelledby", heading.id);
  const list = document.createElement("ul");
  results.append(heading, list);
  const status = document.createElement("p");
  status.className = "a11y";
  status.setAttribute("role", "status");
  status.setAttribute("aria-atomic", "true");
  input.setAttribute("aria-controls", results.id);
  input.autocomplete = "off";
  // The core widget looks up the old popup by ID when DokuWiki initializes.
  fallback.replaceWith(results, status);

  let timer;
  let lookup;
  let composing = false;

  function dismiss() {
    clearTimeout(timer);
    timer = null;
    lookup?.abort();
    lookup = null;
    results.hidden = true;
    list.replaceChildren();
    status.textContent = "";
  }

  async function showMatches(query) {
    timer = null;
    const request = new AbortController();
    lookup = request;
    try {
      const response = await fetch("/lib/exe/ajax.php", {
        method: "POST",
        mode: "same-origin",
        signal: request.signal,
        body: new URLSearchParams({ call: "qsearch", q: encodeURIComponent(query) })
      });
      if (!response.ok) throw new Error("The title search did not complete.");
      const html = await response.text();
      if (lookup !== request || input.value.trim() !== query) return;
      const template = document.createElement("template");
      template.innerHTML = html;
      for (const match of template.content.querySelectorAll("li a[href]")) {
        let destination;
        try {
          destination = new URL(match.getAttribute("href"), location.href);
        } catch (_) {
          continue;
        }
        if (destination.origin !== location.origin || destination.protocol !== location.protocol) continue;
        const name = match.textContent.trim();
        if (!name) continue;
        const item = document.createElement("li");
        const link = document.createElement("a");
        link.href = destination.href;
        link.textContent = name;
        item.append(link);
        list.append(item);
      }
      const count = list.childElementCount;
      results.hidden = count === 0;
      status.textContent = count
        ? count + (count === 1 ? " matching page title." : " matching page titles.") + " Press Down Arrow to browse."
        : "No matching page titles. Use Search page text to search within pages.";
    } catch (_) {
      if (lookup === request) status.textContent = "Title matches could not be loaded. You can still search page text.";
    } finally {
      if (lookup === request) lookup = null;
    }
  }

  function queueMatches() {
    dismiss();
    const query = input.value.trim();
    if (!composing && query) timer = setTimeout(() => showMatches(query), 250);
  }

  input.addEventListener("input", event => {
    if (!event.isComposing) queueMatches();
  });
  input.addEventListener("compositionstart", () => {
    composing = true;
    dismiss();
  });
  input.addEventListener("compositionend", () => {
    composing = false;
    queueMatches();
  });
  form.addEventListener("focusout", event => {
    // WebKit can blur the input before clicking a result without moving focus to the link.
    if (event.relatedTarget && !form.contains(event.relatedTarget)) dismiss();
  });
  document.addEventListener("pointerdown", event => {
    if (!form.contains(event.target)) dismiss();
  });
  form.addEventListener("submit", dismiss);
  form.addEventListener("keydown", event => {
    if (event.isComposing || composing || event.altKey || event.metaKey || event.ctrlKey || event.shiftKey) return;
    if (event.key === "Escape" && (!results.hidden || timer || lookup)) {
      event.preventDefault();
      input.focus();
      dismiss();
      return;
    }
    if (results.hidden || (event.key !== "ArrowDown" && event.key !== "ArrowUp")) return;
    const links = Array.from(list.querySelectorAll("a"));
    const current = links.indexOf(event.target);
    if (event.target !== input && current === -1) return;
    if (event.key === "ArrowUp" && current === -1) return;
    const position = event.key === "ArrowDown" ? current + 1 : current - 1;
    const next = position === -1 ? input : links[position];
    if (!next) return;
    event.preventDefault();
    next.focus();
  });
}
