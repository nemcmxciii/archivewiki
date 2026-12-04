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
vm.runInNewContext(source.replace('window.archivewikiBibleReading = install;',
  'window.readingTest = { physicalLines, fingerprint };'), { window, Node, TextEncoder });

const { physicalLines, fingerprint } = window.readingTest;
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
