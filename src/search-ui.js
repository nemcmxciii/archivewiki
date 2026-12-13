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

function labelArchiveTextSubmit(submit) {
  if (!submit) return;
  submit.textContent = "Search page text";
  submit.removeAttribute("title");
  submit.removeAttribute("aria-label");
  submit.removeAttribute("aria-labelledby");
}

function archiveSearchFilterLabel(value) {
  const names = new Map([
    ["Exact match", "Word matching: Exact match"],
    ["Starts with", "Word matching: Starts with"],
    ["Ends with", "Word matching: Ends with"],
    ["Contains", "Word matching: Contains"],
    ["Custom", "Word matching: Custom"],
    ["Any namespace", "Archive section: Any section"],
    ["Any time", "Date: Any time"],
    ["Past week", "Date: Past week"],
    ["Past month", "Date: Past month"],
    ["Past year", "Date: Past year"],
    ["Sort by hits", "Sort: Number of matches"],
    ["Sort by last modified", "Sort: Last modified"]
  ]);
  return value.startsWith("@")
    ? "Archive section: " + value.slice(1).split(":").join(" / ")
    : names.get(value) || value;
}

function archiveSearchFilterOption(value) {
  return new Map([
    ["Any namespace", "Any section"],
    ["Sort by hits", "Number of matches"],
    ["Sort by last modified", "Last modified"]
  ]).get(value) || value;
}

function enhanceArchiveSearchFilters(form) {
  const tools = form.querySelector(".advancedOptions");
  if (!tools) return;
  for (const toggle of Array.from(tools.children)) {
    if (!toggle.classList.contains("toggle")) continue;
    const children = Array.from(toggle.children);
    const current = children.find(child => child.classList.contains("current"));
    const list = children.find(child => child.tagName.toLowerCase() === "ul");
    if (!current || !list) continue;

    // DokuWiki's original div.current only listens for pointer clicks and its
    // absolute-positioned choice list can cover adjacent controls at high zoom.
    // Retain the server-generated filter URLs but use native disclosures.
    const details = document.createElement("details");
    details.className = "aw-search-filter";
    const summary = document.createElement("summary");
    summary.textContent = archiveSearchFilterLabel(current.textContent.trim());
    summary.tabIndex = 0;
    list.removeAttribute("aria-expanded");
    list.setAttribute("role", "list");
    for (const choice of Array.from(list.children)) {
      const link = choice.querySelector("a");
      const label = link || choice;
      const oldText = label.textContent.trim();
      const newText = archiveSearchFilterOption(oldText);
      if (newText !== oldText) label.textContent = newText;
      if (choice.classList.contains("active")) {
        choice.setAttribute("aria-current", "true");
        choice.append(document.createTextNode(" (current)"));
      }
    }
    details.append(summary, list);
    toggle.replaceWith(details);
    details.addEventListener("keydown", event => {
      if (event.key !== "Escape" || !details.open || event.isComposing ||
          event.altKey || event.metaKey || event.ctrlKey || event.shiftKey) return;
      event.preventDefault();
      details.open = false;
      summary.focus();
    });
  }
}

function enhanceArchiveSearchResults() {
  const query = document.querySelector('#dokuwiki__content form.search-results-form input[name="q"]');
  addArchiveSearchLabel(query, "Search within pages", "aw-archive-page-text-query");
  if (query?.form) {
    labelArchiveTextSubmit(query.form.querySelector('button[type="submit"]'));
    enhanceArchiveSearchFilters(query.form);
  }
  const titleHeading = document.querySelector("#dokuwiki__content .search_quickresult h2");
  const textHeading = document.querySelector("#dokuwiki__content .search_fulltextresult h2");
  if (titleHeading) titleHeading.textContent = "Matching page titles";
  if (textHeading) textHeading.textContent = "Matching page text";
  const empty = document.querySelector("#dokuwiki__content .nothing");
  if (empty) {
    empty.textContent = !query?.value.trim()
      ? "Enter a few words to find them within your archive pages."
      : titleHeading
        ? "No matching page text. You can still open the matching page titles above, or try different words."
        : "No matching page text. Try fewer words or a different phrase.";
  }
  const style = document.createElement("style");
  style.textContent = `
    #dokuwiki__content .search-results-form .aw-archive-search-label { display: block; }
    #dokuwiki__content .search-results-form fieldset {
      box-sizing: border-box; min-inline-size: 0; max-inline-size: 100%;
    }
    #dokuwiki__content .search-results-form input[name="q"] {
      box-sizing: border-box; width: min(100%, 28rem); max-width: 100%;
    }
    #dokuwiki__content .search-results-form button { max-inline-size: 100%; white-space: normal; overflow-wrap: anywhere; }
    #dokuwiki__content .search-results-form button.toggleAssistant {
      float: none; display: block; margin-inline: 0; margin-block-end: .35rem;
    }
    #dokuwiki__content .aw-search-filter { margin: .35rem 0; overflow-wrap: anywhere; }
    #dokuwiki__content .aw-search-filter summary {
      min-block-size: 2rem; padding: .35rem .5rem;
      color: var(--aw-terminal-text, #b2edac); cursor: pointer;
      border: 1px solid var(--aw-terminal-line, #58955c);
      background: var(--aw-terminal-surface, #17281b);
    }
    #dokuwiki__content .aw-search-filter summary:focus-visible,
    #dokuwiki__content .aw-search-filter a:focus-visible {
      outline: 2px solid var(--aw-terminal-focus, #cef7c8); outline-offset: 2px;
    }
    #dokuwiki__content .aw-search-filter ul { margin-block: .35rem .65rem; overflow-wrap: anywhere; }
    #dokuwiki__content .aw-search-filter li[aria-current] { font-weight: 700; }
    #dokuwiki__content .search_quickhits li {
      float: none; width: auto; margin: .25rem 1.3rem; overflow-wrap: anywhere;
    }
  `;
  document.head.append(style);
}

function labelArchiveSearch() {
  if (window.JSINFO?.ACT === "search") {
    enhanceArchiveSearchResults();
    labelArchiveSearchResults();
  }
  const input = document.getElementById("qsearch__in");
  if (!input?.form) return;
  addArchiveSearchLabel(input, "Search the archive", "qsearch__in");
  const form = input.form;
  const fallback = document.getElementById("qsearch__out");
  const submit = form.querySelector('button[type="submit"]');
  labelArchiveTextSubmit(submit);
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
    #dw__search.aw-title-search button[type="submit"],
    #dw__search.aw-title-search #aw-archive-search-titles {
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
  help.textContent = "Type a title for suggestions. Choose Find page titles to show them again, or Search page text (Enter) to search inside pages.";
  const titleButton = document.createElement("button");
  titleButton.id = "aw-archive-search-titles";
  titleButton.type = "button";
  titleButton.textContent = "Find page titles";
  titleButton.setAttribute("aria-controls", results.id);
  input.setAttribute("aria-describedby", [input.getAttribute("aria-describedby"), help.id].filter(Boolean).join(" "));
  input.setAttribute("aria-controls", results.id);
  input.autocomplete = "off";
  // The core widget looks up the old popup by ID when DokuWiki initializes.
  fallback.replaceWith(titleButton, help, status, results);

  let timer;
  let lookup;
  let composing = false;
  let focusFirstOnMatch = false;

  function dismiss() {
    clearTimeout(timer);
    timer = null;
    lookup?.abort();
    lookup = null;
    focusFirstOnMatch = false;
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
      focusFirstOnMatch = false;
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
      if (!Array.isArray(matches)) throw new Error("The title search returned unreadable results.");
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
      status.textContent = count >= 50
        ? "Showing the first 50 matching page titles. Add more of the title to narrow the results. Use Tab or Down Arrow to browse. Escape closes the list."
        : count
        ? count + (count === 1 ? " matching page title." : " matching page titles.") + " Use Tab or Down Arrow to browse. Escape closes the list."
        : "No matching page titles. Use Search page text to search within pages.";
      if (focusFirstOnMatch && (document.activeElement === input || document.activeElement === titleButton)) {
        list.querySelector("a")?.focus();
      }
    } catch (_) {
      if (lookup === request) status.textContent = "Title matches could not be loaded. Use Search page text to search within pages.";
    } finally {
      clearTimeout(timeout);
      if (lookup === request) {
        lookup = null;
        focusFirstOnMatch = false;
      }
    }
  }

  function queueMatches() {
    dismiss();
    const query = input.value.trim();
    if (!composing && query) timer = setTimeout(() => showMatches(query), 250);
  }

  function findTitles() {
    if (composing) return;
    const query = input.value.trim();
    if (!query) {
      status.textContent = "Enter some words from a page title first.";
      input.focus();
      return;
    }
    if (!results.hidden) {
      list.querySelector("a")?.focus();
      return;
    }
    focusFirstOnMatch = true;
    // A committed query may already be scheduled or in flight. In that case
    // reuse it instead of issuing another lookup; move focus only on request.
    if (!lookup) {
      clearTimeout(timer);
      showMatches(query);
    }
  }

  titleButton.addEventListener("click", () => {
    titleButton.focus();
    findTitles();
  });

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
    if (event.key === "Escape" && (!results.hidden || timer || lookup || status.textContent)) {
      event.preventDefault();
      input.focus();
      dismiss();
      return;
    }
    if (event.key === "ArrowDown" && results.hidden && input.value.trim() &&
        (event.target === input || event.target === titleButton)) {
      event.preventDefault();
      findTitles();
      return;
    }
    if (results.hidden || (event.key !== "ArrowDown" && event.key !== "ArrowUp")) return;
    const links = Array.from(list.querySelectorAll("a"));
    const current = links.indexOf(event.target);
    if (event.target !== input && event.target !== titleButton && current === -1) return;
    if (event.key === "ArrowUp" && current === -1) return;
    const position = event.key === "ArrowDown" ? current + 1 : current - 1;
    const next = position === -1 ? input : links[position];
    if (!next) return;
    event.preventDefault();
    next.focus();
  });
}
