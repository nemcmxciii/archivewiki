const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const source = fs.readFileSync(path.join(__dirname, "../src/file-activity.js"), "utf8");

function fixture() {
  const posted = [];
  const listeners = {};
  const document = { readyState: "complete", activeElement: null, listeners, addEventListener(type, listener) { listeners[type] = listener; } };
  const root = { activeElement: null };
  function element(tagName, inShadow = true) {
    return {
      tagName, children: [], attributes: {}, dataset: {}, style: {}, hidden: false,
      inert: false, open: false, isConnected: true, textContent: "",
      classList: { contains() { return false; } },
      append(...children) { for (const child of children) this.insertBefore(child, null); },
      insertBefore(child, before) {
        child.parent = this;
        const index = this.children.indexOf(before);
        this.children.splice(index < 0 ? this.children.length : index, 0, child);
      },
      remove() {
        const index = this.parent.children.indexOf(this);
        this.parent.children.splice(index, 1);
        if (this.contains(root.activeElement)) root.activeElement = null;
      },
      contains(node) { return node === this || this.children.some(child => child.contains(node)); },
      setAttribute(name, value) { this.attributes[name] = value; },
      toggleAttribute(name, value) { this.attributes[name] = value; },
      addEventListener(type, listener) { this[type] = listener; },
      focus() {
        if (this.hidden) throw Error("attempted to focus a hidden element");
        if (inShadow) {
          root.activeElement = this;
          document.activeElement = host;
        } else {
          root.activeElement = null;
          document.activeElement = this;
        }
      },
      getBoundingClientRect() { return {left: 0, top: 0, right: 10, bottom: 10, width: 10, height: 10}; }
    };
  }
  const panel = element("details"), summary = element("summary"), list = element("ul");
  const empty = element("p"), live = element("div");
  panel.hidden = true;
  root.querySelector = selector => ({ details: panel, summary, ul: list, ".empty": empty, "[role=status]": live }[selector]);
  const host = element("host", false);
  host.attachShadow = () => root;
  const page = element("main", false);
  const field = element("input", false);
  page.append(field);
  document.body = element("body", false);
  document.body.append(page);
  document.activeElement = document.body;
  document.createElement = tag => tag === "div" ? host : element(tag);
  const window = { ipc: { postMessage(message) { posted.push(message); } }, addEventListener() {} };
  vm.runInNewContext(source + '("http://localhost")', { document, window, location: { origin: "http://localhost" } });
  return { render: window.archivewikiRenderFileActivity, root, document, panel, list, empty, live, field, page, summary, posted };
}
const saved = id => ({id, message: "Backup saved.", active: false, failed: false, can_reveal: true});

test("file operations expose stable unique visible names and the result description", () => {
  const f = fixture();
  assert.match(f.root.innerHTML, /<ul role="list" aria-label="File operations"/);
  f.render([saved("2"), saved("1")], "Backup saved.", false);
  const [[first], [second]] = f.list.children.map(row => [row.children]);
  assert.equal(first[0].textContent, "Item 2: Backup saved.");
  assert.equal(first[1].textContent, "Show in Finder (item 2)");
  assert.equal(second[1].textContent, "Show in Finder (item 1)");
  assert.equal(first[1].attributes["aria-describedby"], first[0].id);
  assert.equal(first[2].attributes["aria-describedby"], first[0].id);
  second[1].click();
  assert.equal(f.posted.at(-1), "file-activity:reveal:1");
  assert.equal(f.live.textContent, "Backup saved.");
});
test("dismissal advances focus, and when empty returns focus to the summary", () => {
  const f = fixture();
  f.render([saved("3"), saved("2"), saved("1")], "", false);
  f.list.children[1].children[2].focus();
  f.render([saved("3"), saved("1")], "", false);
  assert.equal(f.root.activeElement, f.list.children[1].children[2]);
  f.render([saved("3")], "", false);
  assert.equal(f.root.activeElement, f.list.children[0].children[2]);
  f.render([], "", false);
  assert.equal(f.root.activeElement, f.summary);
  assert.equal(f.empty.hidden, false);
});
test("an unavailable focused reveal action moves focus to an available action", () => {
  const f = fixture();
  f.render([saved("1")], "", false);
  f.list.children[0].children[1].focus();
  f.render([{...saved("1"), can_reveal: false}], "", false);
  assert.equal(f.root.activeElement, f.list.children[0].children[2]);
  f.render([{...saved("1"), active: true, can_reveal: false}], "", false);
  assert.equal(f.root.activeElement, f.summary);
});
test("restoring suspends other controls and restores the previous focus", () => {
  const f = fixture();
  f.field.focus();
  f.render([{...saved("1"), active: true, can_reveal: false}], "Restoring", true);
  assert.equal(f.page.inert, true);
  assert.equal(f.root.activeElement, f.summary);
  f.render([saved("1")], "Restored", false);
  assert.equal(f.page.inert, false);
  assert.equal(f.document.activeElement, f.field);
});
test("keyboard focus behind an expanded floating file activity collapses the panel", () => {
  const f = fixture();
  f.render([saved("1")], "", false);
  assert.equal(f.panel.open, true);
  f.field.focus();
  f.document.listeners.focusin({ target: f.field });
  assert.equal(f.panel.open, false);
  assert.equal(f.document.activeElement, f.field);
});
