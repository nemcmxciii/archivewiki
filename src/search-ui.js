function distinguishArchiveTitles(matches) {
  const names = new Map();
  const unique = new Map();
  for (const match of matches) {
    if (typeof match?.id !== "string" || !match.id || typeof match.title !== "string" || !match.title.trim()) continue;
    unique.set(match.id, match.title);
  }
  for (const title of unique.values()) {
    const key = title.trim().normalize("NFC").toLowerCase();
    names.set(key, (names.get(key) ?? 0) + 1);
  }
  return new Map(Array.from(unique, ([id, title]) => [id,
    names.get(title.trim().normalize("NFC").toLowerCase()) > 1
      ? title + " — " + id.split(":").map(part => part.replace(/_/g, " ")).join(" / ")
      : title
  ]));
}

async function labelArchiveSearchResults() {
  const linksById = new Map();
  for (const link of document.querySelectorAll(
    "#dokuwiki__content .search_quickhits a.wikilink1[title], #dokuwiki__content .search_fullpage_result dt a.wikilink1[title]"
  )) {
    const id = link.title;
    if (!linksById.has(id)) linksById.set(id, []);
    linksById.get(id).push(link);
  }
  const ids = Array.from(linksById.keys());
  const matches = [];
  for (let index = 0; index < ids.length; index += 50) {
    const query = new URLSearchParams();
    for (const id of ids.slice(index, index + 50)) query.append("page[]", id);
    try {
      const response = await fetch("/_archivewiki/page-titles", {
        method: "POST", mode: "same-origin", body: query
      });
      if (!response.ok) break;
      matches.push(...await response.json());
    } catch (_) {
      // DokuWiki's original result links are still usable if the labels cannot be loaded.
      break;
    }
  }
  for (const [id, title] of distinguishArchiveTitles(matches)) {
    const links = linksById.get(id) ?? [];
    const contextName = link => link.closest?.(".search_quickhits") ? "title match" : "page text match";
    const duplicateContexts = new Map();
    for (const link of links) {
      const context = contextName(link);
      duplicateContexts.set(context, (duplicateContexts.get(context) || 0) + 1);
    }
    const seen = new Map();
    for (const link of links) {
      const context = contextName(link);
      const number = (seen.get(context) || 0) + 1;
      seen.set(context, number);
      const label = links.length === 1 ? title
        : title + " — " + context + (duplicateContexts.get(context) > 1 ? " " + number : "");
      if (link.textContent !== label) link.textContent = label;
    }
  }
}

function addArchiveSearchLabel(input, text, id) {
  if (!input || input.labels.length || input.hasAttribute("aria-label") || input.hasAttribute("aria-labelledby")) return;
  input.id ||= id;
  const label = document.createElement("label");
  label.className = "aw-archive-search-label";
  label.htmlFor = input.id;
  label.textContent = text;
  input.before(label);
}

function labelArchiveSearch() {
  if (window.JSINFO?.ACT === "search") {
    const query = document.querySelector('#dokuwiki__content form.search-results-form input[name="q"]');
    addArchiveSearchLabel(query, "Search within pages", "aw-archive-page-text-query");
    labelArchiveSearchResults();
  }
  const input = document.getElementById("qsearch__in");
  if (!input?.form) return;
  addArchiveSearchLabel(input, "Search the archive", "qsearch__in");
  const form = input.form;
  const fallback = document.getElementById("qsearch__out");
  const submit = form.querySelector('button[type="submit"]');
  if (submit) {
    submit.textContent = "Search page text";
    submit.removeAttribute("title");
    submit.removeAttribute("aria-label");
    submit.removeAttribute("aria-labelledby");
  }
  if (!fallback || !form.contains(fallback)) return;

  const style = document.createElement("style");
  style.textContent = `
    #dw__search.aw-title-search { max-inline-size: 100%; }
    #dw__search.aw-title-search > .no {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: .35rem .5rem;
      text-align: start;
    }
    #dw__search.aw-title-search #qsearch__in {
      flex: 1 1 13rem;
      min-inline-size: 0;
    }
    #dw__search.aw-title-search button[type="submit"] {
      inline-size: auto;
      block-size: auto;
      min-block-size: 2rem;
      max-inline-size: 100%;
      margin-inline: 0;
      padding: .2rem .55rem;
      background-image: none;
      text-indent: 0;
      white-space: normal;
      overflow-wrap: anywhere;
    }
    .search-results-form .aw-archive-search-label { display: block; }
    .aw-archive-search-help { flex-basis: 100%; margin: 0; overflow-wrap: anywhere; }
    .aw-archive-search-status { flex-basis: 100%; margin: 0; overflow-wrap: anywhere; }
    .aw-archive-search-status:empty { position: absolute; }
    #aw-archive-search-results {
      box-sizing: border-box;
      flex-basis: 100%;
      max-block-size: min(18rem, 46vh);
      overflow: auto;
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
    #aw-archive-search-results[hidden] { display: none !important; }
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
  // WebKit can omit list semantics when CSS removes the list markers.
  list.setAttribute("role", "list");
  results.append(heading, list);
  const status = document.createElement("p");
  status.className = "aw-archive-search-status";
  status.id = "aw-archive-search-status";
  status.setAttribute("role", "status");
  status.setAttribute("aria-atomic", "true");
  const help = document.createElement("p");
  help.className = "aw-archive-search-help";
  help.id = "aw-archive-search-help";
  help.textContent = "Type a title for suggestions, or choose Search page text to search inside pages.";
  input.setAttribute("aria-describedby", [input.getAttribute("aria-describedby"), help.id].filter(Boolean).join(" "));
  input.setAttribute("aria-controls", results.id);
  input.autocomplete = "off";
  // The core widget looks up the old popup by ID when DokuWiki initializes.
  fallback.replaceWith(help, status, results);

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
    status.textContent = "Looking for matching page titles…";
    const timeout = setTimeout(() => {
      if (lookup !== request) return;
      request.abort();
      lookup = null;
      status.textContent = "Title matches could not be loaded. Use Search page text to search within pages.";
    }, 8000);
    try {
      const response = await fetch("/_archivewiki/page-titles?" + new URLSearchParams({ q: query }), {
        mode: "same-origin",
        signal: request.signal
      });
      if (!response.ok) throw new Error("The title search did not complete.");
      const matches = await response.json();
      if (lookup !== request || input.value.trim() !== query) return;
      for (const [id, title] of distinguishArchiveTitles(matches)) {
        const item = document.createElement("li");
        const link = document.createElement("a");
        link.href = "/doku.php?" + new URLSearchParams({ id });
        link.textContent = title;
        item.append(link);
        list.append(item);
      }
      const count = list.childElementCount;
      results.hidden = count === 0;
      status.textContent = count
        ? count + (count === 1 ? " matching page title." : " matching page titles.") + " Use Tab or Down Arrow to browse. Escape closes the list."
        : "No matching page titles. Use Search page text to search within pages.";
    } catch (_) {
      if (lookup === request) status.textContent = "Title matches could not be loaded. Use Search page text to search within pages.";
    } finally {
      clearTimeout(timeout);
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
