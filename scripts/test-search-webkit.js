// Synthetic file-backed page only; never open the installed application's wiki.
(async function () {
  function assert(ok, why) { if (!ok) throw new Error(why); }
  function key(input, name) {
    const event = new KeyboardEvent("keydown", {key: name, bubbles: true, cancelable: true});
    input.dispatchEvent(event);
    return event;
  }
  async function until(condition, why) {
    for (let i = 0; i < 40 && !condition(); i++) await new Promise(resolve => setTimeout(resolve, 25));
    assert(condition(), why);
  }

  const form = document.querySelector(".search-results-form");
  assert(form.querySelector('button[type="submit"]').textContent === "Search page text", "consistent text search label");
  assert(document.querySelector(".search_quickresult h2").textContent === "Matching page titles", "titles distinguished from text matches");
  assert(document.querySelector(".nothing").textContent.includes("matching page titles above"), "empty text result has guidance");
  const tools = form.querySelector(".advancedOptions");
  const toolButton = form.querySelector(".toggleAssistant");
  assert(toolButton && toolButton.getAttribute("aria-expanded") === "false", "core search tools can be opened");
  toolButton.click();
  await until(() => toolButton.getAttribute("aria-expanded") === "true", "core search tools open");
  const details = tools.querySelectorAll("details.aw-search-filter");
  assert(details.length === 2 && !tools.querySelector("div.current"), "mouse-only core filters replaced by native disclosures");
  document.documentElement.style.fontSize = "32px";
  const summary = details[0].querySelector("summary");
  const choices = details[0].querySelector("ul");
  const link = choices.querySelector("a");
  assert(summary.textContent === "Archive section: Any section" && summary.tabIndex === 0, "section selector has a clear native control");
  assert(choices.querySelector('[aria-current="true"]').textContent === "Any section (current)", "current option identified");
  assert(link.getAttribute("href") === "/doku.php?do=search&q=family+%40journal", "native search navigation preserved");
  summary.click();
  assert(details[0].open && getComputedStyle(choices).position === "static", "choices expand in document flow");
  const fieldsetBounds = form.querySelector("fieldset").getBoundingClientRect();
  assert(fieldsetBounds.width <= form.getBoundingClientRect().width + 1 &&
    summary.getBoundingClientRect().right <= fieldsetBounds.right,
  "search filters remain inside the form at increased text size");
  link.focus();
  assert(document.activeElement === link, "filter choice can receive focus");
  assert(key(link, "Escape").defaultPrevented && !details[0].open && document.activeElement === summary, "Escape closes filter and restores focus");
  const sort = details[1].querySelector("summary");
  assert(sort.textContent === "Sort: Number of matches", "sort is described in plain language");

  const input = document.getElementById("qsearch__in");
  const titleButton = document.getElementById("aw-archive-search-titles");
  const panel = document.getElementById("aw-archive-search-results");
  assert(titleButton.type === "button" && titleButton.textContent === "Find page titles", "explicit title action is not a full-text submit");
  input.focus();
  input.value = "family";
  input.dispatchEvent(new Event("input", {bubbles: true}));
  titleButton.click();
  await until(() => !panel.hidden && document.activeElement === panel.querySelector("a"), "explicit title action opens a focused match");
  assert(key(panel.querySelector("a"), "Escape").defaultPrevented && panel.hidden, "Escape dismisses title list");
  assert(input.value === "family" && document.activeElement === input, "query and focus retained");
  assert(key(input, "ArrowDown").defaultPrevented, "Down Arrow requests retained query");
  await until(() => !panel.hidden && document.activeElement === panel.querySelector("a"), "Down Arrow reopens the title list");
  return "PASS: WKWebView title lookup recovery and core search-tool disclosures, navigation, and focus";
})()
