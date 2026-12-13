const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

// Exercise the actual startup keyboard/selection script. Rust tests separately
// verify the generated choices, URL allow-list and profile resolution.
const rust = fs.readFileSync(path.join(__dirname, '../src/main.rs'), 'utf8');
const startup = rust.match(/const STARTUP_HTML: &str = r##"([\s\S]*?)"##;/)[1];
const script = startup.match(/<script>\s*([\s\S]*?)<\/script>/)[1]
  .replace('__STARTUP_TOKEN__', JSON.stringify('synthetic-startup-token'));

function fixture() {
  const documentEvents = new Map();
  const menuEvents = new Map();
  const windowEvents = new Map();
  const messages = [];
  const descriptions = ['Return to the page you were using', 'Open the research wiki', 'Resume unfinished setup'];
  const body = {};
  const help = { textContent: '' };
  const document = {
    body,
    activeElement: body,
    querySelector: () => menu,
    getElementById: id => id === 'aw-startup-help' ? help : { textContent: descriptions[Number(id)] },
    addEventListener: (name, handler) => documentEvents.set(name, handler),
  };
  const links = descriptions.map((_, i) => ({
    selected: i === 0,
    getAttribute: name => name === 'aria-describedby' ? String(i) : null,
    removeAttribute: function () { this.selected = false; },
    setAttribute: function () { this.selected = true; },
    focus: function () {
      document.activeElement = this;
      menuEvents.get('focusin')({ target: this });
    },
  }));
  const menu = {
    querySelectorAll: selector => selector === 'a' ? links : links.filter(link => link.selected),
    querySelector: () => links.find(link => link.selected),
    addEventListener: (name, handler) => menuEvents.set(name, handler),
  };
  const window = {
    ipc: { postMessage: value => messages.push(value) },
    addEventListener: (name, handler) => windowEvents.set(name, handler),
  };
  vm.runInNewContext(script, { document, window });
  const key = (key, modifiers = {}) => {
    let prevented = false;
    documentEvents.get('keydown')({ key, target: document.activeElement,
      preventDefault: () => { prevented = true; }, ...modifiers });
    return prevented;
  };
  return { document, help, descriptions, links, key, messages, windowEvents };
}

test('startup actions use keyboard movement and update the associated explanation', () => {
  const f = fixture();
  assert.equal(f.help.textContent, f.descriptions[0]);
  assert.equal(f.document.activeElement, f.document.body);
  assert.equal(f.key('ArrowDown'), true);
  assert.equal(f.document.activeElement, f.links[0]);
  assert.equal(f.key('ArrowDown'), true);
  assert.equal(f.document.activeElement, f.links[1]);
  assert.equal(f.help.textContent, f.descriptions[1]);
  assert.equal(f.key('End'), true);
  assert.equal(f.document.activeElement, f.links[2]);
  assert.deepEqual(f.links.map(link => link.selected), [false, false, true]);
  assert.equal(f.key('Home'), true);
  assert.equal(f.document.activeElement, f.links[0]);
});

test('native keyboard shortcuts and ordinary link activation are not intercepted', () => {
  const f = fixture();
  f.links[1].focus();
  for (const [key, modifiers] of [['ArrowDown', { metaKey: true }], ['Tab', {}], ['Enter', {}]]) {
    assert.equal(f.key(key, modifiers), false);
    assert.equal(f.document.activeElement, f.links[1]);
  }
});

test('the genuine menu announces readiness on initial load and restored history', () => {
  const f = fixture();
  assert.deepEqual(f.messages, ['startup-ready:synthetic-startup-token']);
  f.windowEvents.get('pageshow')();
  assert.deepEqual(f.messages, ['startup-ready:synthetic-startup-token', 'startup-ready:synthetic-startup-token']);
});
