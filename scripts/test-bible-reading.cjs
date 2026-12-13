const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const root = path.join(__dirname, '../src');
const catalog = readFileSync(path.join(root, 'bible-layout.json'), 'utf8');
const source = readFileSync(path.join(root, 'bible-reading.js'), 'utf8').replace('__ARCHIVEWIKI_BIBLE_LAYOUT__', catalog);
const window = {};
const Node = { ELEMENT_NODE: 1, TEXT_NODE: 3 };
const document = {
  createElement: tag => ({
    tag,
    attrs: {},
    listeners: {},
    children: [],
    append(...nodes) { this.children.push(...nodes); },
    get firstChild() { return this.children[0]; },
    setAttribute(name, value) { this.attrs[name] = value; },
    addEventListener(name, callback) { this.listeners[name] = callback; },
  }),
};
const books = readFileSync(path.join(root, 'bible-catalog.json'), 'utf8');
const references = readFileSync(path.join(root, 'bible-references.js'), 'utf8')
  .replace('__ARCHIVEWIKI_BIBLE_CATALOG__', books);
vm.runInNewContext(references, { window });
const instrumented = source.replace('window.archivewikiBibleReading = install;',
  'window.readingTest = { physicalLines, fingerprint, chapterLinks, chapterOutline };');
const location = { hash: '' };
vm.runInNewContext(instrumented, { window, Node, TextEncoder, document, URLSearchParams, location, requestAnimationFrame: callback => callback() });

const { physicalLines, fingerprint, chapterLinks, chapterOutline } = window.readingTest;
const text = data => ({ nodeType: Node.TEXT_NODE, data });
const element = (tag, children, className = '') => ({
  nodeType: Node.ELEMENT_NODE,
  childNodes: children,
  matches: selector => selector === tag || selector === `${tag}.${className}`,
});

test('physical lines retain verse numbers and inline note nodes, while the text hash ignores note labels', () => {
  const marker = element('strong', [text('16')]);
  const note = element('sup', [element('a', [text('1)')], 'fn_top')]);
  const chapter = element('p', [text('\n'), marker, text(' First line'), note, text('\nSecond line\n')]);
  const lines = physicalLines([chapter]);
  assert.deepEqual(Array.from(lines, line => line.text), ['16 First line', 'Second line']);
  assert.equal(lines[0].parts.includes(marker), true);
  assert.equal(lines[0].parts.includes(note), true);
  assert.equal(fingerprint(['hello']), '4f9f2cab');
  assert.equal(fingerprint(['A line…']), fingerprint(['A line...']));
});

test('the reader preserves manually added breaks by declining to reorganize the paragraph', () => {
  const chapter = element('p', [text('First line'), element('br', []), text('Second line')]);
  assert.equal(physicalLines([chapter]), null);
});

test('selected layouts retain separate prose, poetry, and acrostics from the publisher', () => {
  const layout = JSON.parse(catalog);
  assert.match(layout['psalms:23'][1], /^d1212/);
  assert.match(layout['psalms:119'][1], /a[12]+a/);
  assert.match(layout['mark:1'][1], /^pp12/);
  assert.match(layout['john:3'][1], /^p+$/);
});

test('adjacent chapter links identify the destination and stop at the book boundaries', () => {
  const links = chapterLinks('bible:john:3');
  assert.equal(links.attrs['aria-label'], 'Adjacent chapters');
  assert.deepEqual(links.children.map(link => [link.rel, link.textContent, link.href]), [
    ['prev', 'Previous chapter – John 2', '/doku.php?id=bible%3Ajohn%3A2'],
    ['next', 'Next chapter – John 4', '/doku.php?id=bible%3Ajohn%3A4'],
  ]);
  assert.deepEqual(chapterLinks('bible:john:1').children.map(link => link.rel), ['next']);
  assert.deepEqual(chapterLinks('bible:john:21').children.map(link => link.rel), ['prev']);
  assert.equal(chapterLinks('bible:jude:1'), null);
});

test('the disclosure links to focusable headings without replacing the selected passage in the URL', () => {
  const headings = ['ALEPH', ' BETH  '].map(textContent => ({
    textContent,
    focus() { this.focused = true; },
    scrollIntoView() { this.scrolled = true; },
  }));
  const outline = chapterOutline({ querySelectorAll: () => headings });
  assert.equal(outline.tag, 'details');
  assert.equal(outline.children[0].textContent, 'Chapter outline');
  const pageUrl = 'http://localhost/doku.php?id=bible%3Apsalms%3A119&passage=9-16';
  const links = outline.children[1].children.map(item => item.firstChild);
  assert.deepEqual(links.map(link => link.textContent), ['ALEPH', 'BETH']);
  for (let index = 0; index < headings.length; index++) {
    const heading = headings[index];
    const target = new URL(links[index].href, pageUrl);
    assert.equal(target.hash, `#${heading.id}`);
    assert.equal(heading.tabIndex, -1);
    assert.equal(target.searchParams.get('passage'), '9-16');
    location.hash = target.hash;
    links[index].listeners.click({ button: 0, metaKey: true });
    assert.equal(heading.focused, undefined);
    links[index].listeners.click({ button: 0 });
    assert.equal(heading.focused, true);
    assert.equal(heading.scrolled, true);
  }
  assert.equal(chapterOutline({ querySelectorAll: () => [headings[0]] }), null);
});
