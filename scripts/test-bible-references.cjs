const assert = require('node:assert/strict');
const { readFileSync, readdirSync } = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const src = path.join(__dirname, '../src');
const catalog = readFileSync(path.join(src, 'bible-catalog.json'), 'utf8');
const resolver = readFileSync(path.join(src, 'bible-references.js'), 'utf8');
const window = {};
vm.runInNewContext(resolver.replace('__ARCHIVEWIKI_BIBLE_CATALOG__', catalog), { window });
const bible = window.archivewikiBibleReferences;

function assertReference(input, id, chapter, firstVerse = null, lastVerse = firstVerse) {
  const ref = bible.parse(input);
  assert.ok(ref, `Expected ${input} to resolve`);
  assert.equal(ref.book, bible.book(id));
  assert.deepEqual([ref.chapter, ref.firstVerse, ref.lastVerse], [chapter, firstVerse, lastVerse]);
  return ref;
}

test('parses chapter, verse, and same-chapter ranges with common book names', () => {
  assertReference('John', 'john', null);
  assertReference('joHn 21', 'john', 21);
  assertReference('Jn. 3:16', 'john', 3, 16);
  assertReference('  John3:16 – 17  ', 'john', 3, 16, 17);
  assertReference('John 3.16-17', 'john', 3, 16, 17);
  assertReference('Ps 119:176', 'psalms', 119, 176);
  assertReference('Song of Songs 2:1', 'song_of_solomon', 2, 1);
});

test('numbered books and alternate editions resolve to distinct chapters', () => {
  assertReference('First John 3:1', '1_john', 3, 1);
  assertReference('I Jn 3:1', '1_john', 3, 1);
  assertReference('1Jn3:1', '1_john', 3, 1);
  assertReference('2nd Corinthians 1:3', '2_corinthians', 1, 3);
  assertReference('III Macc 2:4', '3_maccabees', 2, 4);
  assertReference('Esth 4', 'esther', 4);
  assertReference('Esther (Greek edition) 4', 'esther_greek', 4);
  assertReference('Dan 6', 'daniel', 6);
  const greek = assertReference('Greek Daniel 6:3–4', 'daniel_greek', 6, 3, 4);
  assert.equal(bible.format(greek), 'Daniel (Greek edition) 6:3–4');
  assertReference('Tob 1:2', 'tobit', 1, 2);
  assertReference('Ecclesiasticus 2:7', 'sirach', 2, 7);
  const psalm = assertReference('Psalm 151:2-3', 'psalm_151', 1, 2, 3);
  assert.equal(bible.format(psalm), 'Psalm 151:2–3');
});

test('one-chapter books accept verse shorthand and retain existing chapter references', () => {
  assertReference('Jude 5', 'jude', 1, 5);
  assertReference('2 John 8', '2_john', 1, 8);
  assertReference('Philemon 6', 'philemon', 1, 6);
  assertReference('II Jn. 8–10', '2_john', 1, 8, 10);
  assertReference('Jude 1–5', 'jude', 1, 1, 5);
  assertReference('Jude 1', 'jude', 1);
  assertReference('Jude 1:1', 'jude', 1, 1);
  assert.equal(bible.format(bible.parse('Jude 5')), 'Jude 1:5');
});

test('checks chapter availability and rejects malformed or ambiguous inputs', () => {
  for (const input of [null, '', 'Jud 3', '3:16', 'John 0', 'John 22', 'John 3:0', 'John 3:0-1', 'John 3:17-16',
    'John 3:16-4:1', 'John 3:16,17', 'John 3-4', 'Jude 2:1', 'Jude 0', 'Jude 5–1', 'Genesis 500:1', 'unknown 3:16']) {
    assert.equal(bible.parse(input), null, String(input));
  }
  assert.equal(bible.book('__proto__'), null);
});

test('formats verse ranges from visible markers while preserving gaps', () => {
  const markers = new Map([[8, {}], [3, {}], [5, {}], [7, {}], [1, {}], [2, {}]]);
  assert.equal(bible.formatVerseRanges(markers.keys()), '1–3, 5, 7–8');
  assert.equal(bible.formatVerseRanges([1, 4, 4]), '1, 4');
  assert.equal(bible.formatVerseRanges([]), '');
});

test('every catalog entry maps to its bundled pages and round-trips in display form', () => {
  const sections = { old: 0, new: 0, deuterocanon: 0 };
  for (const book of bible.books) {
    sections[book.section]++;
    const folder = path.join(src, 'starter/bible', book.id);
    const chapterFiles = readdirSync(folder).filter(file => /^\d+\.txt$/.test(file))
      .map(file => Number(file.split('.')[0])).sort((a, b) => a - b);
    assert.deepEqual(Array.from(book.chapters), chapterFiles, book.title);
    assert.equal(bible.parse(book.title).book, book);
    const display = bible.format({ book, chapter: book.chapters[0], firstVerse: 1, lastVerse: 2 });
    assertReference(display, book.id, book.chapters[0], 1, 2);
  }
  assert.deepEqual(sections, { old: 39, new: 27, deuterocanon: 15 });
});
