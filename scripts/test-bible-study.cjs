const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const root = path.join(__dirname, '..');
const source = file => readFileSync(path.join(root, 'src', file), 'utf8');
const references = source('bible-references.js').replace('__ARCHIVEWIKI_BIBLE_CATALOG__', source('bible-catalog.json'));
const study = source('bible-study.js').replace('__ARCHIVEWIKI_BIBLE_STYLES__', '""');
const template = source('starter/bible/notes/entry/_template.txt');

function openNote({ date = '0', text = template, action = 'draft' } = {}) {
  const listeners = [];
  const writes = [];
  const messages = [];
  const fields = { id: { value: 'bible:notes:entry:passage_john_c3_v16_18' }, date: { value: date } };
  const editor = { value: text, form: { elements: { namedItem: name => fields[name] }, prepend() {} }, addEventListener() {} };
  const document = {
    readyState: 'loading',
    querySelector: () => editor,
    createElement: () => ({ setAttribute() {} }),
    getElementById: () => null,
    addEventListener(type, listener) {
      if (type === 'DOMContentLoaded') listeners.push(listener);
    },
  };
  const window = { ipc: { postMessage: message => messages.push(message) } };
  vm.runInNewContext(`${references}\n${study}\n${source('drafts.js')}`, {
    window, document, URLSearchParams, AbortController,
    location: { pathname: '/doku.php', search: `?do=${action}` },
    setTimeout: () => 1,
    clearTimeout() {},
    async fetch(_, { body }) {
      if (body.has('wikitext')) writes.push(body.get('wikitext'));
      return { ok: true, json: async () => ({ saved: true }) };
    },
  });
  listeners.forEach(listener => listener());
  return {
    editor, writes, messages,
    async leave(ticket) {
      window.archivewikiCheckDraft(ticket);
      await new Promise(resolve => setImmediate(resolve));
    },
  };
}

test('the passage template stays out of drafts until the reader writes', async () => {
  const note = openNote();
  assert.match(note.editor.value, /Passage: \[\[bible:john:3#verse_16_18\|John 3:16–18\]\]/);
  assert.match(note.editor.value, /===== Observations =====/);
  await note.leave(1);
  assert.deepEqual(note.writes, []);
  assert.deepEqual(note.messages, ['draft:1:saved']);

  note.editor.value += '\nAn observation entered by the reader.\n';
  await note.leave(2);
  assert.deepEqual(note.writes, [note.editor.value]);
  assert.deepEqual(note.messages, ['draft:1:saved', 'draft:2:saved']);
});

test('opening a saved passage note does not add scaffolding to its contents', () => {
  const text = '====== My own note ======\n\nMy notes and chapter links.\n';
  for (const action of ['draft', 'edit']) {
    assert.equal(openNote({ date: '1796297989', text, action }).editor.value, text);
  }
});

function openChapter({ url = 'http://localhost/doku.php?id=bible:john:3', remote } = {}) {
  const nodes = [];
  const address = new URL(url);
  const location = {
    get href() { return address.href; },
    set href(value) { address.href = new URL(value, address).href; },
    get hash() { return address.hash; },
    set hash(value) { address.hash = value; },
    get pathname() { return address.pathname; },
    get search() { return address.search; },
    get searchParams() { return address.searchParams; },
  };
  const events = {};
  let focused;
  function element(tagName, textContent = '') {
    const attrs = {};
    const children = [];
    const classes = new Set();
    const listeners = {};
    const node = {
      tagName, textContent, attrs, children, classes, listeners, value: '',
      classList: { add: name => classes.add(name), remove: name => classes.delete(name) },
      setAttribute(name, value) { attrs[name] = value; },
      removeAttribute(name) { delete attrs[name]; },
      addEventListener(name, callback) { listeners[name] = callback; },
      append(...elements) { children.push(...elements); },
      remove() { this.removed = true; },
      after() {},
      before(element) { this.preceding = element; },
      focus() { focused = this; },
      scrollIntoView() {},
    };
    nodes.push(node);
    return node;
  }
  function chapter(verseLabels) {
    const markers = verseLabels.map(label => element('STRONG', label));
    const elements = [element('HR'), ...markers, element('HR')];
    const heading = element('h1');
    return {
      querySelector: () => heading,
      querySelectorAll: selector => selector === 'a[href]' ? [] : elements,
    };
  }
  const page = chapter(['15', '16', '17–18', '20']);
  const chapterText = element('section');
  chapterText.id = 'aw-bible-text';
  const translationNotes = element('section');
  translationNotes.id = 'aw-bible-translation-notes';
  const document = {
    readyState: 'complete',
    head: element('head'),
    querySelector: () => page,
    getElementById: () => null,
    createElement(tag) {
      if (tag !== 'template') return element(tag);
      return {
        set innerHTML(text) {
          const page = chapter(JSON.parse(text));
          this.content = { querySelector: () => page, getElementById: () => null };
        },
      };
    },
  };
  const history = {
    pushState(_, __, next) { location.href = next; },
    replaceState(_, __, next) { location.href = next; },
  };
  vm.runInNewContext(`${references}\n${study}`, {
    window: {
      addEventListener: (name, callback) => { events[name] = callback; },
      archivewikiBibleReading: () => chapterText,
      archivewikiBibleTranslationNotes: () => translationNotes,
    },
    document, location, history, URL, URLSearchParams, AbortController,
    setTimeout, clearTimeout, requestAnimationFrame: callback => callback(),
    fetch: remote,
  });
  const find = predicate => nodes.find(node => !node.removed && predicate(node));
  const input = find(node => node.id === 'aw-bible-passage');
  return {
    location, input, chapterText, translationNotes,
    submitLabel: () => find(node => node.tagName === 'button').textContent,
    headerStudy: () => find(node => node.tagName === 'a' && node.className !== 'aw-bible-inline-study' && node.textContent.startsWith('Study John')),
    selection: () => find(node => node.className === 'aw-bible-selection'),
    marker: label => find(node => node.tagName === 'STRONG' && node.textContent === label),
    status: () => find(node => node.id === 'aw-bible-passage-status').textContent,
    focus: () => focused,
    help: () => find(node => node.id === 'aw-bible-passage-help').textContent,
    jump(hash) { location.hash = hash; events.hashchange(); },
    activateSection(label, modifiers = {}) {
      const anchor = find(node => node.tagName === 'a' && node.textContent === label);
      if (!modifiers.metaKey && !modifiers.ctrlKey && !modifiers.defaultPrevented &&
          !modifiers.shiftKey && !modifiers.altKey) {
        location.hash = anchor.href;
        events.hashchange();
      }
      anchor.listeners.click({ button: 0, ...modifiers });
    },
    traverse(url) { location.href = url; events.popstate(); },
    type(value) { input.value = value; input.listeners.input(); },
    submit() { return find(node => node.tagName === 'form').listeners.submit({ preventDefault() {} }); },
  };
}

test('selection gives focus to the full passage label and survives an anchored reload', async () => {
  const reader = openChapter();
  reader.type('16–18');
  await reader.submit();
  const selected = reader.selection();
  assert.equal(reader.focus(), selected);
  assert.equal(reader.marker('16').preceding, selected);
  assert.equal(selected.attrs['aria-labelledby'], selected.children[0].id);
  assert.equal(selected.children[0].textContent, 'Selected passage John 3:16–18');
  assert.equal(selected.tabIndex, -1);
  assert.equal(selected.children[1].tagName, 'a');
  assert.equal(selected.children[1].textContent, 'Write a study note for John 3:16–18');
  assert.equal(reader.headerStudy().textContent, 'Study John 3:16–18');
  assert.equal(selected.children[1].href, reader.headerStudy().href);
  assert.equal(selected.children[1].attrs['aria-label'], undefined);
  assert.match(selected.children[1].href, /passage_john_c3_v16_18/);
  assert.equal(reader.location.hash, '#verse_16_18');
  assert.equal(reader.location.searchParams.get('aw-passage'), '16_18');
  assert.match(reader.help(), /John 3:16/);
  assert.match(reader.input.attrs['aria-describedby'], /aw-bible-passage-help/);

  for (const target of ['#fn__3', '#aw-bible-section-1']) {
    reader.jump(target);
    assert.equal(reader.selection(), selected);
    const reopened = openChapter({ url: reader.location.href });
    assert.equal(reopened.location.hash, target);
    assert.equal(reopened.input.value, 'John 3:16–18');
    assert.equal(reopened.selection().children[1].textContent, 'Write a study note for John 3:16–18');
    assert.equal(reopened.focus(), undefined);
  }
});

test('query-only Back and Forward restore or clear the current passage', async () => {
  const selectedUrl = 'http://localhost/doku.php?id=bible:john:3&aw-passage=16_18';
  const reader = openChapter({ url: selectedUrl });
  assert.equal(reader.input.value, 'John 3:16–18');
  reader.type('John 3');
  await reader.submit();
  const chapterUrl = reader.location.href;
  assert.equal(reader.selection(), undefined);
  assert.equal(reader.location.hash, '');
  reader.traverse(selectedUrl);
  assert.equal(reader.input.value, 'John 3:16–18');
  assert.ok(reader.selection());
  reader.traverse(chapterUrl);
  assert.equal(reader.selection(), undefined);
});

test('an invalid destination verse keeps the reader in place and offers the chapter’s available numbers', async () => {
  const reader = openChapter({ remote: async url => {
    assert.match(url, /bible%3Ajude%3A1$/);
    return { ok: true, text: async () => '["1", "2–3", "5"]' };
  } });
  reader.type('Jude 4');
  await reader.submit();
  assert.equal(reader.location.searchParams.get('id'), 'bible:john:3');
  assert.equal(reader.input.value, 'Jude 4');
  assert.equal(reader.input.attrs['aria-invalid'], 'true');
  assert.equal(reader.focus(), reader.input);
  assert.match(reader.status(), /Jude 1, choose from verses 1–3, 5/);

  reader.type('Jude 3–5');
  await reader.submit();
  assert.equal(reader.location.searchParams.get('id'), 'bible:jude:1');
  assert.equal(reader.location.hash, '#verse_3_5');
});

test('typing again or following a section link cancels pending navigation', async () => {
  let finish;
  let signal;
  const reader = openChapter({ remote: (_, options) => {
    signal = options.signal;
    return new Promise(resolve => { finish = resolve; });
  } });
  reader.type('Jude 5');
  const checking = reader.submit();
  reader.type('16');
  assert.equal(signal.aborted, true);
  finish({ ok: true, text: async () => '["5"]' });
  await checking;
  assert.equal(reader.location.searchParams.get('id'), 'bible:john:3');
  assert.equal(reader.status(), '');
  assert.equal(reader.input.value, '16');

  reader.type('Jude 5');
  const nextCheck = reader.submit();
  reader.jump('#aw-bible-text');
  assert.equal(signal.aborted, true);
  finish({ ok: true, text: async () => '["5"]' });
  await nextCheck;
  assert.equal(reader.location.hash, '#aw-bible-text');
  assert.equal(reader.status(), '');
});

test('chapter and translation-note links explicitly move focus without losing a selected passage', async () => {
  const reader = openChapter();
  assert.equal(reader.submitLabel(), 'Open passage');
  reader.type('16–18');
  await reader.submit();
  const selected = reader.selection();
  reader.activateSection('Chapter text', { metaKey: true });
  assert.equal(reader.focus(), selected);
  reader.activateSection('Chapter text');
  assert.equal(reader.focus(), reader.chapterText);
  assert.equal(reader.location.hash, '#aw-bible-text');
  assert.equal(reader.selection(), selected);
  assert.equal(reader.location.searchParams.get('aw-passage'), '16_18');
  reader.activateSection('Translation notes');
  assert.equal(reader.focus(), reader.translationNotes);
  assert.equal(reader.location.hash, '#aw-bible-translation-notes');
  assert.equal(reader.selection(), selected);
  assert.equal(reader.location.searchParams.get('aw-passage'), '16_18');
});
