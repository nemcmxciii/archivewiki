const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const source = readFileSync(path.join(__dirname, '../src/bible-translation-notes.js'), 'utf8');

function element({ id = '', classes = [], href = '', textContent = '' } = {}) {
  const tokens = new Set(classes);
  const attributes = new Map([['href', href]]);
  return {
    id, attributes, textContent,
    classList: { add: token => tokens.add(token), contains: token => tokens.has(token) },
    getAttribute: name => attributes.get(name),
    setAttribute: (name, value) => attributes.set(name, value),
    matches: selector => selector === 'a.fn_bot' && tokens.has('fn_bot'),
    closest() { return this; },
    focus() { this.focused = true; },
    scrollIntoView() { this.scrolled = true; },
  };
}

test('translation notes label both directions and focus the unchanged fragment destinations', () => {
  const reference = element({ id: 'fnt__1', classes: ['fn_top'], href: '#fn__1', textContent: '1)' });
  const backlink = element({ id: 'fn__1', classes: ['fn_bot'], href: '#fnt__1', textContent: '1)' });
  const notes = Object.assign(element(), {
    headings: [],
    prepend(heading) { this.headings.unshift(heading); },
    contains: child => child === backlink,
  });
  const page = {
    querySelector: () => notes,
    querySelectorAll: () => [reference],
    addEventListener(type, callback) { this[type] = callback; },
  };
  const window = {};
  const location = { hash: '' };
  const document = {
    createElement: element,
    getElementById: id => id === backlink.id ? backlink : null,
  };
  vm.runInNewContext(source, { window, document, location, requestAnimationFrame: callback => callback() });
  const enhance = window.archivewikiBibleTranslationNotes;

  assert.equal(enhance({ querySelector: () => null }), null);
  assert.equal(enhance(page), notes);
  assert.equal(enhance(page), notes);
  assert.equal(notes.headings.length, 1);
  assert.equal(notes.headings[0].textContent, 'Translation notes');
  assert.equal(notes.attributes.get('aria-labelledby'), notes.headings[0].id);
  assert.equal(reference.getAttribute('aria-label'), '1) Read translation note');
  assert.equal(backlink.getAttribute('aria-label'), '1) Return to the passage from translation note');
  assert.equal(reference.getAttribute('href'), '#fn__1');
  assert.equal(backlink.getAttribute('href'), '#fnt__1');

  location.hash = '#fn__1';
  page.click({ target: reference, button: 0, metaKey: true });
  assert.equal(backlink.focused, undefined);
  page.click({ target: reference, button: 0 });
  assert.equal(backlink.focused, true);
  assert.equal(backlink.scrolled, true);

  location.hash = '#fnt__1';
  page.click({ target: backlink, button: 0 });
  assert.equal(reference.focused, true);
  assert.equal(reference.scrolled, true);
});
