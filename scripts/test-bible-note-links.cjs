const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const location = new URL('http://archivewiki.test/doku.php?id=bible:notes:start');
const legacyNote = '/doku.php?id=bible:notes:entry:new';
const source = readFileSync(path.join(__dirname, '../src/bible-study.js'), 'utf8');
const end = source.lastIndexOf('})();');
const window = {};
vm.runInNewContext(
  `${source.slice(0, end)}window.existingNoteLinks = existingNoteLinks;\n${source.slice(end)}`,
  { window, location, URL, URLSearchParams, document: { readyState: 'loading', addEventListener() {} } },
);

function link(text, { href = legacyNote, paragraph, listedNote = false } = {}) {
  return {
    textContent: text,
    href,
    events: {},
    closest(selector) {
      if (selector === '.plgn__pglist' && listedNote) return {};
      if (selector === 'p' && paragraph) return { textContent: paragraph };
      return null;
    },
    addEventListener(event, listener) { this.events[event] = listener; },
  };
}

function rewrite(anchors, current = null) {
  window.existingNoteLinks({ querySelectorAll: () => anchors }, current);
}

function destination(anchor) {
  const { searchParams } = new URL(anchor.href, location);
  return { id: searchParams.get('id'), action: searchParams.get('do') };
}

test('study index redirects only bare creation shortcuts and preserves links to a saved legacy note', () => {
  const oldAction = link('create a study note');
  const newAction = link('Create a topic note');
  const saved = [
    link('An earlier study'),
    link('Create a study note', { listedNote: true }),
    link('Create a study note', { href: `${legacyNote}&do=edit` }),
    link('Create a study note', { href: `${legacyNote}&rev=123456` }),
    link('Create a study note', { href: `${legacyNote}#reflection` }),
    link('Create a study note', { href: `https://example.test${legacyNote}` }),
  ];
  const originalUrls = saved.map(anchor => anchor.href);
  rewrite([oldAction, newAction, ...saved]);
  for (const action of [oldAction, newAction]) {
    assert.equal(action.textContent, 'Create a topic note');
    assert.equal(destination(action).action, 'edit');
    assert.match(destination(action).id, /^bible:notes:entry:topic_[a-z0-9]+_[a-z0-9]+$/);
    assert.equal(typeof action.events.click, 'function');
  }
  assert.deepEqual(saved.map(anchor => anchor.href), originalUrls);
});

test('chapter footer opens its chapter note while other wiki links retain their destination', () => {
  const footer = link('Create a study note', { paragraph: 'For study: Create a study note or record a passage.' });
  const custom = link('Create a study note', { paragraph: 'Read my earlier work: Create a study note' });
  const topic = link('Create a topic note', { paragraph: 'For study: Create a topic note' });
  rewrite([footer, custom, topic], { book: { id: 'john' }, chapter: 3, firstVerse: null, lastVerse: null });
  assert.equal(footer.textContent, 'Study this chapter');
  assert.deepEqual(destination(footer), { id: 'bible:notes:entry:passage_john_c3', action: 'draft' });
  assert.equal(custom.href, legacyNote);
  assert.equal(topic.href, legacyNote);
});
