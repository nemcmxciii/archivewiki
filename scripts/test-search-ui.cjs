const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const source = fs.readFileSync(path.join(__dirname, "../src/search-ui.js"), "utf8");

function fixture({ searchResults = [] } = {}) {
  const nodes = [];
  const listeners = new Map();
  const scheduled = new Map();
  const requests = [];
  let timerId = 0;

  function element(tagName) {
    const attributes = {};
    const node = {
      tagName,
      children: [],
      classList: { add() {} },
      textContent: "",
      setAttribute(key, value) { attributes[key] = value; },
      getAttribute(key) { return attributes[key] ?? null; },
      hasAttribute(key) { return key in attributes; },
      removeAttribute(key) { delete attributes[key]; },
      append(...children) { this.children.push(...children); },
      replaceChildren(...children) { this.children = children; },
      before(node) {
        if (node.tagName === "label" && this.labels) this.labels.push(node);
      },
      replaceWith() {},
      focus() { document.activeElement = this; },
      contains(other) { return this === other || this.children.some(child => child.contains(other)); },
      get childElementCount() { return this.children.length; },
      addEventListener(type, listener) { listeners.set(`${tagName}:${type}`, listener); },
      querySelectorAll(tag) {
        return this.children.flatMap(child => [
          ...(child.tagName === tag ? [child] : []),
          ...child.querySelectorAll(tag)
        ]);
      }
    };
    nodes.push(node);
    return node;
  }

  const form = element("form");
  const input = element("input");
  input.id = "qsearch__in";
  input.form = form;
  input.labels = [];
  const placeholder = element("div");
  placeholder.id = "qsearch__out";
  const button = element("button");
  form.querySelector = () => button;
  form.append(input, button, placeholder);
  const fullTextQuery = element("input");
  fullTextQuery.labels = [];

  const document = {
    head: element("head"),
    activeElement: input,
    getElementById: id => nodes.find(node => node.id === id),
    addEventListener() {},
    querySelector: () => fullTextQuery,
    querySelectorAll: () => searchResults,
    createElement: element
  };

  vm.runInNewContext(`${source}\nlabelArchiveSearch();`, {
    document,
    window: { JSINFO: { ACT: searchResults.length ? "search" : "show" } },
    URLSearchParams,
    AbortController,
    setTimeout(callback, delay) {
      scheduled.set(++timerId, { callback, delay });
      return timerId;
    },
    clearTimeout(id) { scheduled.delete(id); },
    // Resolve even after abort to prove that a late response cannot reopen the panel.
    fetch(url, options) {
      return new Promise(resolve => requests.push({
        url,
        options,
        finish: matches => resolve({ ok: true, json: async () => matches }),
        fail: () => resolve({ ok: false })
      }));
    }
  });
  const panel = document.getElementById("aw-archive-search-results");
  const status = document.getElementById("aw-archive-search-status");
  const help = document.getElementById("aw-archive-search-help");
  return {
    input, panel, status, help, button, fullTextQuery, requests,
    get focused() { return document.activeElement; },
    type(value, event = {}) {
      input.value = value;
      listeners.get("input:input")(event);
    },
    composing(type) { listeners.get(`input:${type}`)(); },
    focusOut(relatedTarget) { listeners.get("form:focusout")({ relatedTarget }); },
    key(target, key) { listeners.get("form:keydown")({ key, target, preventDefault() {} }); },
    tick(delay) {
      const callbacks = [...scheduled].filter(([, entry]) => delay === undefined || entry.delay === delay);
      callbacks.forEach(([id]) => scheduled.delete(id));
      callbacks.forEach(([, entry]) => entry.callback());
    }
  };
}

const waitForRequest = () => new Promise(resolve => setImmediate(resolve));
const matches = [
  { id: "journal:note_2026-12-05_130000_aabbccdd", title: "Family recipe" },
  { id: "bible:start", title: "Bible study" }
];

test("title suggestions link to wiki pages and leave page-text search available", async () => {
  const app = fixture();
  assert.equal(app.input.labels[0].textContent, "Search the archive");
  assert.equal(app.input.labels[0].htmlFor, app.input.id);
  assert.equal(app.button.textContent, "Search page text");
  assert.equal(app.input.getAttribute("aria-describedby"), app.help.id);
  assert.match(app.help.textContent, /title for suggestions/);
  app.type("C++ & Family");
  app.tick();
  assert.equal(app.status.textContent, "Looking for matching page titles…");
  const request = new URL(app.requests[0].url, "http://localhost");
  assert.equal(request.pathname, "/_archivewiki/page-titles");
  assert.equal(request.searchParams.get("q"), "C++ & Family");
  app.requests[0].finish(matches);
  await waitForRequest();
  assert.equal(app.panel.hidden, false);
  assert.equal(app.panel.querySelectorAll("ul")[0].getAttribute("role"), "list");
  assert.equal(app.status.textContent, "2 matching page titles. Use Tab or Down Arrow to browse. Escape closes the list.");
  const links = app.panel.querySelectorAll("a");
  assert.deepEqual(links.map(link => link.textContent), ["Family recipe", "Bible study"]);
  assert.equal(new URL(links[0].href, "http://localhost").searchParams.get("id"), matches[0].id);
  app.focusOut(null);
  assert.equal(app.panel.hidden, false);
  app.key(app.input, "ArrowDown");
  assert.equal(app.focused, links[0]);
  app.key(links[0], "ArrowDown");
  assert.equal(app.focused, links[1]);
  app.key(links[1], "Escape");
  assert.equal(app.input.value, "C++ & Family");
  assert.equal(app.focused, app.input);
  assert.equal(app.panel.hidden, true);
  assert.equal(app.status.textContent, "");
});

test("duplicate titles have distinct visible search labels and destinations", async () => {
  const app = fixture();
  app.type("notes");
  app.tick();
  app.requests[0].finish([
    { id: "journal:family_notes", title: "Notes" },
    { id: "reference:meeting_notes", title: "notes" },
    { id: "journal:family_notes", title: "Notes" }
  ]);
  await waitForRequest();
  const links = app.panel.querySelectorAll("a");
  assert.deepEqual(links.map(link => link.textContent), ["Notes — journal / family notes", "notes — reference / meeting notes"]);
  assert.deepEqual(links.map(link => new URL(link.href, "http://localhost").searchParams.get("id")), ["journal:family_notes", "reference:meeting_notes"]);
  assert.match(app.status.textContent, /^2 matching/);
});

test("timed out title requests show fallback guidance and cannot reopen from a late response", async () => {
  const app = fixture();
  app.type("notes");
  app.tick(250);
  app.tick(8000);
  assert.equal(app.requests[0].options.signal.aborted, true);
  assert.match(app.status.textContent, /could not be loaded/);
  app.requests[0].finish(matches);
  await waitForRequest();
  assert.equal(app.panel.hidden, true);
});

test("empty title searches and failures give visible, polite guidance without moving focus", async () => {
  const app = fixture();
  assert.equal(app.status.getAttribute("role"), "status");
  assert.equal(app.status.getAttribute("aria-atomic"), "true");
  assert.notEqual(app.status.className, "a11y");

  app.type("nothing matches");
  app.tick();
  app.requests[0].finish([]);
  await waitForRequest();
  assert.equal(app.panel.hidden, true);
  assert.equal(app.status.textContent, "No matching page titles. Use Search page text to search within pages.");
  assert.equal(app.focused, app.input);

  app.type("another title");
  app.tick();
  app.requests[1].fail();
  await waitForRequest();
  assert.equal(app.panel.hidden, true);
  assert.equal(app.status.textContent, "Title matches could not be loaded. Use Search page text to search within pages.");
  assert.equal(app.focused, app.input);
});

test("Escape and new input invalidate pending title searches", async () => {
  const app = fixture();
  app.type("journal");
  app.tick();
  app.key(app.input, "Escape");
  assert.equal(app.requests[0].options.signal.aborted, true);
  app.requests[0].finish([matches[0]]);
  await waitForRequest();
  assert.equal(app.panel.hidden, true);

  app.type("journal");
  app.tick();
  app.type("bible");
  app.tick();
  app.requests[2].finish([matches[1]]);
  await waitForRequest();
  app.requests[1].finish([matches[0]]);
  await waitForRequest();
  assert.deepEqual(app.panel.querySelectorAll("a").map(link => link.textContent), ["Bible study"]);
});

test("input composition starts a title lookup after the text is committed", () => {
  const app = fixture();
  app.composing("compositionstart");
  app.type("に", { isComposing: true });
  app.tick();
  assert.equal(app.requests.length, 0);
  app.type("日本", { isComposing: true });
  app.composing("compositionend");
  app.tick();
  assert.equal(app.requests.length, 1);
  assert.equal(new URL(app.requests[0].url, "http://localhost").searchParams.get("q"), "日本");
});

test("the same page in title and text results has distinct visible labels without changing the destination", async () => {
  const id = matches[0].id;
  const href = "/doku.php?" + new URLSearchParams({ id, s: "family" });
  const quick = { title: id, href, textContent: "note_2026-12-05_130000_aabbccdd" };
  const full = { ...quick };
  const sparse = { title: "project:start", href: "/doku.php?id=project:start", textContent: "start" };
  quick.closest = selector => selector === ".search_quickhits" ? {} : null;
  full.closest = () => null;
  const app = fixture({ searchResults: [quick, full, sparse] });
  assert.equal(app.fullTextQuery.labels[0].textContent, "Search within pages");
  assert.equal(app.fullTextQuery.labels[0].htmlFor, app.fullTextQuery.id);
  assert.equal(app.requests[0].url, "/_archivewiki/page-titles");
  assert.deepEqual(app.requests[0].options.body.getAll("page[]"), [id, sparse.title]);
  app.requests[0].finish([matches[0]]);
  await waitForRequest();
  assert.equal(quick.textContent, "Family recipe — title match");
  assert.equal(full.textContent, "Family recipe — page text match");
  assert.equal(full.href, href);
  assert.equal(sparse.textContent, "start");
});

test("full-text search disambiguates distinct pages that share a heading", async () => {
  const one = { title: "journal:notes", href: "/doku.php?id=journal:notes", textContent: "notes" };
  const two = { title: "reference:notes", href: "/doku.php?id=reference:notes", textContent: "notes" };
  const app = fixture({ searchResults: [one, two] });
  app.requests[0].finish([{id: one.title, title: "Notes"}, {id: two.title, title: "Notes"}]);
  await waitForRequest();
  assert.equal(one.textContent, "Notes — journal / notes");
  assert.equal(two.textContent, "Notes — reference / notes");
});
