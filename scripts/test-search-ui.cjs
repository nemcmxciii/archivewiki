const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const source = fs.readFileSync(path.join(__dirname, "../src/search-ui.js"), "utf8");

function fixture() {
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
      hasAttribute(key) { return key in attributes; },
      removeAttribute(key) { delete attributes[key]; },
      append(...children) { this.children.push(...children); },
      replaceChildren(...children) { this.children = children; },
      before() {},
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

  const document = {
    head: element("head"),
    activeElement: input,
    getElementById: id => nodes.find(node => node.id === id),
    addEventListener() {},
    createElement(tag) {
      if (tag !== "template") return element(tag);
      return {
        set innerHTML(html) {
          this.content = {
            querySelectorAll: () => JSON.parse(html).map(({ href, title }) => ({
              getAttribute: () => href,
              textContent: title
            }))
          };
        }
      };
    }
  };

  vm.runInNewContext(`${source}\nlabelArchiveSearch();`, {
    document,
    URL,
    URLSearchParams,
    AbortController,
    location: new URL("http://localhost:47631/doku.php?id=start"),
    setTimeout(callback) {
      scheduled.set(++timerId, callback);
      return timerId;
    },
    clearTimeout(id) { scheduled.delete(id); },
    // Resolve even after abort to prove that a late response cannot reopen the panel.
    fetch(url, options) {
      return new Promise(resolve => requests.push({
        url,
        options,
        finish: links => resolve({ ok: true, text: async () => JSON.stringify(links) })
      }));
    }
  });
  const panel = document.getElementById("aw-archive-search-results");
  return {
    input, panel, button, requests,
    get focused() { return document.activeElement; },
    type(value, event = {}) {
      input.value = value;
      listeners.get("input:input")(event);
    },
    composing(type) { listeners.get(`input:${type}`)(); },
    focusOut(relatedTarget) { listeners.get("form:focusout")({ relatedTarget }); },
    key(target, key) { listeners.get("form:keydown")({ key, target, preventDefault() {} }); },
    tick() {
      const callbacks = [...scheduled.values()];
      scheduled.clear();
      callbacks.forEach(callback => callback());
    }
  };
}

const waitForRequest = () => new Promise(resolve => setImmediate(resolve));
const matches = [
  { href: "/doku.php?id=journal:start", title: "Journal" },
  { href: "/doku.php?id=bible:start", title: "Bible study" }
];

test("title suggestions link to wiki pages and leave page-text search available", async () => {
  const app = fixture();
  assert.equal(app.button.textContent, "Search page text");
  app.type("C++ & Family");
  app.tick();
  assert.equal(app.requests[0].url, "/lib/exe/ajax.php");
  assert.equal(app.requests[0].options.body.get("q"), encodeURIComponent("C++ & Family"));
  app.requests[0].finish([...matches, { href: "https://example.com", title: "External" }]);
  await waitForRequest();
  assert.equal(app.panel.hidden, false);
  const links = app.panel.querySelectorAll("a");
  assert.deepEqual(links.map(link => link.textContent), ["Journal", "Bible study"]);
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
  assert.equal(app.requests[0].options.body.get("q"), encodeURIComponent("日本"));
});
