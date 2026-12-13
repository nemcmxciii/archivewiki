const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const source = file => readFileSync(path.join(__dirname, '../src', file), 'utf8');
const references = source('bible-references.js').replace('__ARCHIVEWIKI_BIBLE_CATALOG__', source('bible-catalog.json'));
const script = source('module-workflow.js').replace('__ARCHIVEWIKI_MODULE_WORKFLOW_CSS__', JSON.stringify(source('module-workflow.css')));

// Model the default DokuWiki view's page, generated navigation, and read marker.
// No local private wiki data or network is needed for these regressions.
function view({ id, action = 'show', read = true, login = false, address, links = [], markers = [], existingNavigation = false }) {
  const location = new URL(address || `http://archivewiki.test/doku.php?id=${encodeURIComponent(id)}`);
  const created = [];
  const styleNodes = [];
  const markerNodes = markers.map(label => ({
    textContent: label,
    current: 'page',
    removeAttribute(name) { assert.equal(name, 'aria-current'); this.current = null; },
    replaceWith(node) { this.replaced = node; },
  }));
  const genealogyNav = {
    querySelectorAll(selector) {
      if (selector === 'span[aria-current="page"]') return markerNodes;
      if (selector === 'a[href]') return links.map(href => ({ href }));
      throw new Error(`Unexpected navigation selector ${selector}`);
    },
  };
  let inserted;
  const heading = { after(node) { inserted = node; } };
  const page = {
    querySelector(selector) {
      if (selector === 'h1') return heading;
      if (selector === '.aw-module-navigation') return existingNavigation || inserted;
      throw new Error(`Unexpected page selector ${selector}`);
    },
    querySelectorAll(selector) {
      if (selector === 'nav.awg-genealogy-nav[aria-label="Genealogy"]') return markers.length ? [genealogyNav] : [];
      if (selector === 'a[href]') return links.map(href => ({ href }));
      throw new Error(`Unexpected page selector ${selector}`);
    },
    prepend(node) { inserted = node; },
  };
  const document = {
    readyState: 'complete',
    head: { append(node) { styleNodes.push(node); } },
    querySelector(selector) {
      if (selector === '#dokuwiki__content .page') return page;
      if (selector === '#dokuwiki__content .docInfo time') return read ? {} : null;
      throw new Error(`Unexpected document selector ${selector}`);
    },
    getElementById(id) {
      if (id === 'dw__login') return login ? {} : null;
      return styleNodes.find(node => node.id === id) || null;
    },
    createElement(tagName) {
      const attrs = {};
      const node = { tagName, attrs, children: [], setAttribute(name, value) { attrs[name] = value; }, append(child) { this.children.push(child); } };
      created.push(node);
      return node;
    },
  };
  const window = { JSINFO: { id, ACT: action } };
  vm.runInNewContext(`${references}\n${script}`, { window, document, location, URL, URLSearchParams });
  return { inserted, markerNodes, styleNodes, created };
}

function actions(nav) {
  return nav.children.map(a => {
    const target = new URL(a.href, 'http://archivewiki.test');
    return [a.textContent, target.searchParams.get('id'), target.hash];
  });
}

test('each saved portfolio record returns to the appropriate profile section', () => {
  for (const [record, expectedLabel, fragment] of [
    ['employment:job_0042', 'Return to Experience', '#experience'],
    ['credentials:credential_0042', 'Return to Education & credentials', '#education_credentials'],
    ['residential:residence_0042', 'Return to Residential history', '#residential_history'],
  ]) {
    const result = view({ id: `portfolio:${record}` });
    assert.equal(result.inserted.tagName, 'nav');
    assert.equal(result.inserted.attrs['aria-label'], 'Portfolio record navigation');
    assert.deepEqual(actions(result.inserted), [[expectedLabel, 'portfolio:profile', fragment]]);
    assert.equal(result.styleNodes.length, 1);
  }
});

test('study notes provide an index return and a missing exact reference shortcut', () => {
  const id = 'bible:notes:entry:passage_john_c3_v16_18';
  const expected = [
    ['Return to Study notes', 'bible:notes:start', ''],
    ['Open John 3:16–18', 'bible:john:3', '#verse_16_18'],
  ];
  const note = view({ id });
  assert.equal(note.inserted.attrs['aria-label'], 'Study note navigation');
  assert.deepEqual(actions(note.inserted), expected);
  // A chapter link doesn't replace the exact verse range; a normal note's
  // builtin backlink does. It must not be duplicated under a different label.
  assert.deepEqual(actions(view({ id, links: ['/doku.php?id=bible:john:3'] }).inserted), expected);
  assert.deepEqual(actions(view({ id, links: ['/doku.php?id=bible:john:3#verse_16_18'] }).inserted), [expected[0]]);
});

test('topics and auxiliary Bible note pages return to the index; invalid IDs do not construct passage links', () => {
  const toBible = ['Open WEB Study Bible', 'bible:start', ''];
  const toIndex = ['Return to Study notes', 'bible:notes:start', ''];
  for (const name of ['topic_123_example', 'passage_missing_c1', 'passage_john_c999', 'passage_john_c3_v18_16', 'old_note']) {
    assert.deepEqual(actions(view({ id: `bible:notes:entry:${name}` }).inserted), [toIndex, toBible]);
  }
  for (const name of ['topics', 'structured', 'setup']) {
    assert.deepEqual(actions(view({ id: `bible:notes:${name}` }).inserted), [toIndex]);
  }
});

test('Genealogy detail pages regain index links without duplicating the existing plugin navigation', () => {
  for (const [id, label, target] of [
    ['genealogy:sample_person', 'People', 'genealogy:start'],
    ['genealogy:families:sample_family', 'Family Group Sheets', 'genealogy:families:start'],
  ]) {
    const result = view({ id, markers: [label] });
    assert.equal(result.inserted, undefined);
    const replacement = result.markerNodes[0].replaced;
    assert.equal(replacement.textContent, label);
    assert.equal(new URL(replacement.href, 'http://archivewiki.test').searchParams.get('id'), target);
    const customized = view({ id, markers: [label], links: [`/doku.php?id=${target}`] });
    assert.equal(customized.markerNodes[0].replaced, undefined);
    assert.equal(customized.markerNodes[0].current, null);
  }
  for (const id of ['genealogy:start', 'genealogy:families:start']) {
    const result = view({ id, markers: ['People'] });
    assert.equal(result.markerNodes[0].current, 'page');
    assert.equal(result.markerNodes[0].replaced, undefined);
  }
});

test('only existing readable current view pages are enhanced, and user-authored links are preserved', () => {
  const id = 'portfolio:employment:job_0123';
  for (const overrides of [
    { action: 'edit' }, { action: 'draft' }, { action: 'preview' }, { action: 'denied' },
    { read: false }, { login: true }, { address: 'http://archivewiki.test/other.php' },
    { address: 'http://archivewiki.test/doku.php?id=portfolio:employment:job_0123&do=edit' },
    { address: 'http://archivewiki.test/doku.php?id=portfolio:employment:job_0123&rev=1234' },
    { address: 'http://archivewiki.test/doku.php?id=portfolio:employment:job_0123&at=1234' },
    { id: 'portfolio:profile' }, { id: 'portfolio:employment:entry_template' },
    { id: 'bible:notes:start' }, { id: 'personal:page' },
    { existingNavigation: true }, { links: ['/doku.php?id=portfolio:profile'] },
  ]) {
    const { created } = view({ id, ...overrides });
    assert.deepEqual(created, [], JSON.stringify(overrides));
  }
  for (const href of [
    'https://elsewhere.test/doku.php?id=portfolio:profile',
    '/doku.php?id=portfolio:profile&do=edit',
    '/doku.php?id=portfolio:profile&id=other',
    '/doku.php?id=portfolio:profile&do=show&do=edit',
    '/doku.php?id=portfolio:profile&rev=1234',
    '/doku.php?id=portfolio:profile#residential_history',
  ]) {
    assert.ok(view({ id, links: [href] }).inserted, href);
  }
});
