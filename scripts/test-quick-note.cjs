const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const script = readFileSync(path.join(__dirname, '../src/quick-note.js'), 'utf8');
const install = '  if (document.readyState === "loading")';
const model = script.slice(0, script.lastIndexOf(install)) + '  return { formatNote, readNote, readBody, noteEditingContext };\n})();';
const { formatNote, readNote, readBody, noteEditingContext } = vm.runInNewContext(model, {
  Node: { ELEMENT_NODE: 1, TEXT_NODE: 3 },
});
const defaultTitle = 'Quick note · 2026-12-04 at 11:42';
const legacyTitle = 'note 2026-12-04 114200 01ab23cd';
const text = data => ({ nodeType: 3, data });
const element = (tagName, ...childNodes) => ({ nodeType: 1, tagName, style: {}, childNodes });
const read = source => readNote(source, legacyTitle, defaultTitle);
const write = model => formatNote(model, defaultTitle);

test('visual note data round-trips through DokuWiki heading, bold, and bullet markup', () => {
  const body = element('DIV',
    element('P', text('A '), element('B', text('bold detail'))),
    element('H2', text('Next steps')),
    element('UL', element('LI', text('Open the archive')), element('LI', text('File the receipt')))
  );
  const source = write({ title: 'Archive inventory', blocks: readBody(body), tagged: true });
  assert.equal(source, '====== Archive inventory ======\n\nA **bold detail**\n\n===== Next steps =====\n\n  * Open the archive\n  * File the receipt\n\n{{tag>journal}}\n');
  const recovered = read(source);
  assert.equal(recovered.title, 'Archive inventory');
  assert.deepEqual(Array.from(recovered.blocks, block => block.type), ['paragraph', 'heading', 'item', 'item']);
  assert.equal(recovered.blocks[0].runs.find(run => run.bold).text, 'bold detail');
  assert.equal(write(recovered), source);
});

test('plain text that looks like wiki or Markdown syntax is preserved as text', () => {
  const paragraphs = ['[[Draft]] &copy; **stars**', '# Not a heading', '1. Not a list', '<nowiki>text</nowiki>'];
  const body = element('DIV', ...paragraphs.map(line => element('P', text(line))));
  const source = write({ title: '', blocks: readBody(body), tagged: false });
  const recovered = read(source);
  assert.equal(recovered.title, '');
  assert.equal(source.split('\n')[0], '====== ' + defaultTitle + ' ======');
  assert.deepEqual(Array.from(recovered.blocks, block => block.runs.map(run => run.text).join('')), paragraphs);
  assert.ok(source.includes('<nowiki>'));
  assert.equal(write(recovered), source);
});

test('existing unsupported formatting stays in the wiki editor and the stock tag is retained', () => {
  for (const source of [
    '====== Name ======\n\n//Italic text//',
    '====== Name ======\n\n# Markdown heading',
    '====== Name ======\n\n{{some_plugin>opaque data}}',
    '====== Name ======\n\n  * Parent\n    * Child',
    '====== Name ======\n\n[[example|Named link]]',
    '====== Name ======\n\n[[:example|{{image.png}}]]',
    '====== Name ======\n\n[[:https://example.com|External link]]',
  ]) assert.equal(read(source), null);
  const stock = read('====== ' + legacyTitle + ' ======\n\n{{tag>journal}}\n');
  assert.equal(stock.title, '');
  assert.equal(stock.tagged, true);
  assert.equal(stock.blocks.length, 0);
});

test('absolute internal page links round-trip through editing, including in lists and bold text', () => {
  const source = '====== Saved note ======\n\n**Check [[:reference:guide|Reference guide]] today.**\n\n  * [[:start|Home]]\n';
  const recovered = read(source);
  assert.equal(recovered.blocks[0].runs[1].link, 'reference:guide');
  assert.equal(recovered.blocks[0].runs[1].text, 'Reference guide');
  assert.equal(recovered.blocks[1].runs[0].link, 'start');
  assert.equal(write(recovered), source);

  const link = Object.assign(element('SPAN'), { dataset: {awNoteLink: 'reference:guide'}, textContent: 'Reference guide' });
  const body = element('DIV', element('P', text('Check '), link, text(' today.')));
  assert.equal(write({ title: 'Saved note', blocks: readBody(body), tagged: false }),
    '====== Saved note ======\n\nCheck [[:reference:guide|Reference guide]] today.\n');
});

test('the visual editor preserves namespaced links rewritten by Move', () => {
  const source = '====== Saved note ======\n\nSee [[portfolio:guide|Guide]] for details.\n';
  const recovered = read(source);
  assert.equal(recovered.blocks[0].runs[1].unprefixed, true);
  assert.equal(write(recovered), source);
  const link = Object.assign(element('SPAN'), {
    dataset: { awNoteLink: 'portfolio:guide', awNoteLinkUnprefixed: 'true' },
    textContent: 'Guide',
  });
  const body = element('DIV', element('P', text('See '), link, text(' for details.')));
  assert.equal(write({ title: 'Saved note', blocks: readBody(body), tagged: false }), source);
});

test('published and filed notes remain eligible, with partial and historical editing staying in the wiki editor', () => {
  function context(id, changes = {}, action = 'edit') {
    const fields = { id, date: '1796310000', rev: '0', prefix: '.', suffix: '', ...changes };
    return noteEditingContext({ elements: { namedItem: name => ({ value: fields[name] }) } }, action);
  }

  for (const section of ['journal', 'reference', 'portfolio', 'genealogy']) {
    const note = context(section + ':note_2026-12-04_114200_01ab23cd');
    assert.equal(note.isQuickNote, true);
    assert.equal(note.defaultTitle, defaultTitle);
  }
  assert.equal(context('research_notes').defaultTitle, 'research notes');
  assert.equal(context('research_notes', { prefix: 'previous section.' }), null);
  assert.equal(context('research_notes', { suffix: 'next section' }), null);
  assert.equal(context('research_notes', { rev: '1796310000' }), null);
  assert.equal(context('research_notes', {}, 'draft'), null);
});
