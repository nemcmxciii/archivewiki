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
