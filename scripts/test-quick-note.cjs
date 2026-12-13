const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const script = readFileSync(path.join(__dirname, '../src/quick-note.js'), 'utf8');
const install = '  if (document.readyState === "loading")';
const model = script.slice(0, script.lastIndexOf(install)) + '  return { formatNote, readNote, readBody, noteEditingContext, normalizeStudyTags, showBody, linkPages, rememberPreviewView, takePreviewView, writingWorkflow };\n})();';
const { formatNote, readNote, readBody, noteEditingContext, normalizeStudyTags, showBody, linkPages, rememberPreviewView, takePreviewView, writingWorkflow } = vm.runInNewContext(model, {
  Node: { ELEMENT_NODE: 1, TEXT_NODE: 3 },
  document: { createElement: tag => domElement(tag) },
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
  assert.equal(context('research_notes', {}, 'preview').defaultTitle, 'research notes');
  assert.equal(context('research_notes', { suffix: 'next section' }, 'preview'), null);
  assert.equal(context('research_notes', { rev: '1796310000' }, 'preview'), null);
});

test('a visual preview restores its editor view only once for the matching page', () => {
  const values = new Map();
  const storage = { getItem: key => values.get(key) || null, setItem: (key, value) => values.set(key, value), removeItem: key => values.delete(key) };
  const id = 'journal:note_2026-12-04_114200_01ab23cd';
  rememberPreviewView(storage, id, true);
  assert.equal(values.size, 1);
  assert.deepEqual(JSON.parse([...values.values()][0]), { id, visual: true });
  assert.equal(takePreviewView(storage, id, 'preview'), true);
  assert.equal(takePreviewView(storage, id, 'preview'), false);
  rememberPreviewView(storage, id, false);
  assert.equal(takePreviewView(storage, id, 'preview'), false);
  rememberPreviewView(storage, id, true);
  assert.equal(takePreviewView(storage, 'journal:another', 'preview'), false);
  assert.equal(takePreviewView(storage, id, 'preview'), false);
  rememberPreviewView(storage, id, true);
  assert.equal(takePreviewView(storage, id, 'edit'), false);
  assert.equal(takePreviewView(storage, id, 'preview'), false);
  assert.doesNotThrow(() => rememberPreviewView(null, id, true));
  assert.equal(takePreviewView(null, id, 'preview'), false);
});

test('visual writing guidance explains draft, preview, save and Quick Note filing', () => {
  const note = writingWorkflow({ isQuickNote: true });
  assert.match(note, /empty title.*date and time/i);
  assert.match(note, /Journal.*file a saved note/);
  assert.match(note, /Drafts.*without changing the saved page/);
  assert.match(note, /Preview.*Save/);
  const page = writingWorkflow({ isQuickNote: false });
  assert.doesNotMatch(page, /Journal|empty title/);
  assert.match(page, /Drafts.*Preview.*Save/);
});

function domElement(tag) {
  return {
    nodeType: 1, tagName: tag.toUpperCase(), childNodes: [], style: {}, dataset: {},
    append(...children) { this.childNodes.push(...children.map(child => typeof child === 'string' ? text(child) : child)); },
    replaceChildren() { this.childNodes = []; },
  };
}

const studyTemplate = readFileSync(path.join(__dirname, '../src/starter/bible/notes/entry/_template.txt'), 'utf8').trimEnd() + '\n';
const studyNote = source => readNote(source, 'passage john c3 v16 18', 'Study Note', true);
const studySource = model => formatNote(model, 'Study Note');

test('the built-in topic and passage study templates retain all guided headings, tag and permanent verse link', () => {
  const passage = studyTemplate.replace('====== Study Note ======', '====== John 3:16–18 ======\n\nPassage: [[bible:john:3#verse_16_18|John 3:16–18]]');
  const topic = studyNote(studyTemplate);
  assert.equal(topic.title, 'Study Note');
  assert.equal(topic.studyTags, '');
  assert.equal(topic.studyTagAt, 0);
  const recovered = studyNote(passage);
  assert.equal(recovered.title, 'John 3:16–18');
  assert.equal(recovered.studyTagAt, 1);
  assert.equal(recovered.blocks[0].runs[1].link, 'bible:john:3#verse_16_18');
  assert.equal(studySource(topic), studyTemplate);
  assert.equal(studySource(recovered), passage);
  recovered.studyTags = 'faith grace';
  recovered.blocks.splice(2, 0, { type: 'paragraph', runs: [{ text: 'A new observation.', bold: false }] });
  const updated = studySource(recovered);
  assert.match(updated, /\{\{tag>bible-study faith grace\}\}/);
  assert.match(updated, /Passage: \[\[bible:john:3#verse_16_18\|John 3:16–18\]\]/);
  assert.match(updated, /===== Observations =====\n\nA new observation\./);
  assert.equal(studySource(studyNote(updated)), updated);
});

test('study topic tags validate safe names, preserve position and leave advanced markup to the wiki editor', () => {
  assert.equal(normalizeStudyTags(' faith\tprayer-and-hope   любовь '), 'faith prayer-and-hope любовь');
  assert.equal(normalizeStudyTags(''), '');
  assert.equal(normalizeStudyTags('faith}} {{other>bad'), null);
  assert.equal(normalizeStudyTags('one,two'), null);
  assert.equal(normalizeStudyTags('___'), null);
  assert.throws(() => studySource({ ...studyNote(studyTemplate), studyTags: 'faith}} {{malicious>text' }), /Invalid study tags/);
  assert.equal(studyNote(studyTemplate.replace('{{tag>bible-study}}', '{{tag>bible-study faith_hope}}')).studyTags, 'faith_hope');
  assert.equal(studyNote(studyTemplate.replace('{{tag>bible-study}}', '{{tag>bible-study other}}}')), null);
  assert.equal(studyNote(studyTemplate + '\n{{another_plugin>opaque}}\n'), null);
  assert.equal(studyNote('====== Study Note ======\n\n[[bible:john:3#not_a_verse|Other anchor]]\n'), null);
  assert.equal(studyNote('====== Study Note ======\n\n[[https://example.com#verse_16|External anchor]]\n'), null);
  assert.equal(read(studyTemplate), null);
  const chapterNote = studyNote(studyTemplate.replace('====== Study Note ======', '====== Topic ======\n\nPassage: [[bible:john:3|John 3]]'));
  assert.equal(chapterNote.blocks[0].runs[1].link, 'bible:john:3');
  const fields = { id: 'bible:notes:entry:passage_john_c3_v16_18', rev: '0', prefix: '.', suffix: '' };
  assert.equal(noteEditingContext({ elements: { namedItem: name => ({ value: fields[name] }) } }, 'edit').isStudyNote, true);
});

test('empty study headings create writable paragraphs without changing the untouched source', () => {
  const recovered = studyNote(studyTemplate);
  const body = domElement('div');
  const first = showBody(body, recovered.blocks, true);
  assert.equal(first, body.childNodes[1]);
  assert.deepEqual(body.childNodes.map(child => child.tagName), ['H2', 'P', 'H2', 'P', 'H2', 'P', 'H2', 'P']);
  assert.equal(studySource({ ...recovered, blocks: readBody(body) }), studyTemplate);
  first.replaceChildren();
  first.append('An observation from a keyboard.');
  const edited = studySource({ ...recovered, blocks: readBody(body) });
  assert.match(edited, /===== Observations =====\n\nAn observation from a keyboard\./);
  assert.match(edited, /\{\{tag>bible-study\}\}/);
});

test('title serialization preserves literal punctuation but never creates multiple lines or stores control characters', () => {
  const title = 'A = comparison [[literal brackets]] & <text>';
  const source = write({ title, blocks: [], tagged: false });
  assert.equal(source, '====== ' + title + ' ======\n');
  assert.equal(read(source).title, title);
  for (const invalidTitle of ['first\nsecond', 'first\tsecond', 'first\u0000second', 'first\u2028second', 'first\u0085second']) {
    assert.throws(() => write({ title: invalidTitle, blocks: [], tagged: false }), /one line/);
  }
  assert.equal(read('====== first\u2028second ======\n'), null);
});

test('page-picker results have unique visible names for case and Unicode-equivalent titles', () => {
  const matches = linkPages([
    { id: 'a:notes', title: 'Résumé' },
    { id: 'b:notes', title: 'RE\u0301SUME\u0301' },
    { id: 'a:notes', title: 'Résumé' },
    { id: 'current:note', title: 'Current' },
    { id: 'https://example.com', title: 'Not a wiki page' },
    { id: 'c:guide', title: 'Unique guide' },
  ], 'current:note');
  assert.deepEqual(Array.from(matches, page => [page.id, page.label]), [
    ['a:notes', 'Résumé — a / notes'],
    ['b:notes', 'RE\u0301SUME\u0301 — b / notes'],
    ['c:guide', 'Unique guide'],
  ]);
});
