(function () {
  const references = window.archivewikiBibleReferences;
  const notes = 'bible:notes:start';

  function chapterId(reference) {
    return `bible:${reference.book.id}:${reference.chapter ?? 'start'}`;
  }

  function fragment(reference) {
    if (!reference.firstVerse) return '';
    const last = reference.lastVerse === reference.firstVerse ? '' : `_${reference.lastVerse}`;
    return `#verse_${reference.firstVerse}${last}`;
  }

  function pageUrl(id, action) {
    const query = new URLSearchParams({ id });
    if (action) query.set('do', action);
    return `/doku.php?${query}`;
  }

  function studyNoteUrl(reference) {
    const verses = fragment(reference).replace('#verse_', '_v');
    const id = `bible:notes:entry:passage_${reference.book.id}_c${reference.chapter}${verses}`;
    // DokuWiki offers recovery when a draft exists and opens the normal editor otherwise.
    return pageUrl(id, 'draft');
  }

  function verseMarkers(page) {
    const markers = new Map();
    let separatorCount = 0;
    for (const element of page.querySelectorAll('hr, p strong, li strong')) {
      if (element.tagName === 'HR') separatorCount++;
      if (separatorCount > 1) break;
      if (separatorCount !== 1 || element.tagName !== 'STRONG') continue;
      const match = element.textContent.trim().match(/^([1-9][0-9]*)(?:[-–]([1-9][0-9]*))?$/);
      if (!match) continue;
      const first = Number(match[1]);
      const last = Number(match[2] || match[1]);
      if (last > 999 || last < first) continue;
      if (!element.id) element.id = `verse_${first}`;
      element.tabIndex = -1;
      element.classList.add('aw-bible-verse');
      for (let verse = first; verse <= last; verse++) {
        if (!markers.has(verse)) markers.set(verse, element);
      }
    }
    return markers;
  }

  function addStudyNoteReference() {
    const editor = document.querySelector('#dw__editform textarea#wiki__text:not([readonly])');
    if (!editor) return;
    const id = editor.form.elements.namedItem('id')?.value || '';
    const match = id.match(/^bible:notes:entry:passage_([a-z0-9_]+)_c([1-9][0-9]*)(?:_v([1-9][0-9]*)(?:_([1-9][0-9]*))?)?$/);
    // Edit dates identify existing pages. Recovered drafts and previews have their own form actions.
    const date = editor.form.elements.namedItem('date');
    if (!match || !date || Number(date.value) !== 0) return;
    const book = references.book(match[1]);
    if (!book || !book.chapters.includes(Number(match[2]))) return;
    const reference = {
      book, chapter: Number(match[2]),
      firstVerse: match[3] ? Number(match[3]) : null,
      lastVerse: match[3] ? Number(match[4] || match[3]) : null,
    };
    const title = references.format(reference);
    const backlink = `[[${chapterId(reference)}${fragment(reference)}|${title}]]`;
    if (editor.value.includes(backlink)) return;
    const heading = editor.value.match(/^====== [^\n]+ ======[ \t]*\n/);
    const defaultHeading = '====== Study Note ======';
    const firstLine = heading && heading[0].trim() !== defaultHeading
      ? heading[0].trimEnd()
      : `====== ${title} ======`;
    const body = heading ? editor.value.slice(heading[0].length).replace(/^\n+/, '') : editor.value;
    editor.value = `${firstLine}\n\nPassage: ${backlink}\n\n${body}`;
  }

  function link(label, href, className) {
    const element = document.createElement('a');
    if (className) element.className = className;
    element.textContent = label;
    element.href = href;
    return element;
  }

  function existingNoteLinks(page, current) {
    const chapter = current?.chapter;
    for (const anchor of page.querySelectorAll('a[href]')) {
      const label = anchor.textContent.trim().replace(/\s+/g, ' ').toLowerCase();
      const isCreateNote = label === 'create a study note' || (!chapter && label === 'create a topic note');
      if (!isCreateNote || anchor.closest('.plgn__pglist')) continue;
      if (chapter && !anchor.closest('p')?.textContent.trimStart().startsWith('For study:')) continue;
      const destination = new URL(anchor.href, location.href);
      if (destination.origin !== location.origin || destination.pathname !== location.pathname || destination.hash ||
          destination.searchParams.get('id') !== 'bible:notes:entry:new' || [...destination.searchParams].length !== 1) continue;
      if (chapter) {
        anchor.href = studyNoteUrl(current);
        anchor.textContent = 'Study this chapter';
      } else {
        const topicUrl = () => pageUrl(`bible:notes:entry:topic_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 8)}`, 'edit');
        anchor.href = topicUrl();
        anchor.textContent = 'Create a topic note';
        anchor.addEventListener('click', () => { anchor.href = topicUrl(); });
      }
    }
  }

  function installPassageTools(page, current, chapterText, translationNotes) {
    const markers = current?.chapter ? verseMarkers(page) : new Map();
    const tools = document.createElement('section');
    tools.className = 'aw-bible-study';
    tools.setAttribute('aria-label', 'Bible study tools');
    const form = document.createElement('form');
    const label = document.createElement('label');
    label.htmlFor = 'aw-bible-passage';
    label.textContent = 'Go to passage';
    const controls = document.createElement('div');
    controls.className = 'aw-bible-controls';
    const input = document.createElement('input');
    input.id = label.htmlFor;
    input.autocomplete = 'off';
    input.setAttribute('aria-describedby', 'aw-bible-passage-status');
    input.placeholder = current?.chapter ? 'John 3:16 or 16–18' : 'John 3:16 or Psalm 23';
    const submit = document.createElement('button');
    submit.type = 'submit';
    submit.textContent = 'Go';
    controls.append(input, submit);
    const status = document.createElement('p');
    status.id = 'aw-bible-passage-status';
    status.setAttribute('role', 'status');
    status.setAttribute('aria-atomic', 'true');
    form.append(label, controls, status);
    const actions = document.createElement('div');
    actions.className = 'aw-bible-actions';
    const notesLink = link('Study notes', pageUrl(notes));
    const study = current?.chapter ? link('Study this chapter', studyNoteUrl(current)) : null;
    if (study) actions.append(study);
    actions.append(notesLink);
    if (chapterText) actions.append(link('Chapter text', `#${chapterText.id}`, 'aw-bible-skip'));
    if (translationNotes) actions.append(link('Translation notes', `#${translationNotes.id}`, 'aw-bible-skip'));
    tools.append(form, actions);
    const title = page.querySelector('h1');
    if (title) title.after(tools);
    else page.prepend(tools);

    let selectedLink;
    function select(reference, focus) {
      const first = reference.firstVerse;
      const last = reference.lastVerse;
      if (first && (!markers.has(first) || !markers.has(last))) {
        status.textContent = 'One of those verse numbers is missing from this WEB chapter. Try a different verse.';
        return false;
      }
      status.textContent = '';
      input.removeAttribute('aria-invalid');
      if (!study) return true;
      if (selectedLink) selectedLink.remove();
      for (const marker of new Set(markers.values())) marker.classList.remove('aw-bible-selected');
      study.href = studyNoteUrl(reference);
      study.textContent = first ? `Study ${references.format(reference)}` : 'Study this chapter';
      if (first) {
        for (let verse = first; verse <= last; verse++) markers.get(verse)?.classList.add('aw-bible-selected');
        const marker = markers.get(first);
        selectedLink = link('Study this passage', study.href, 'aw-bible-inline-study');
        selectedLink.setAttribute('aria-label', `Study ${references.format(reference)}`);
        const endMarker = markers.get(last);
        const block = endMarker.closest('.aw-bible-stanza, .aw-bible-list') || endMarker.closest('p');
        if (block) block.after(selectedLink);
        if (focus) {
          marker.focus({ preventScroll: true });
          marker.scrollIntoView({ block: 'center' });
        }
      } else if (focus) input.focus();
      return true;
    }

    function applyFragment() {
      if (!current?.chapter) return;
      if (/^#fnt?__[1-9][0-9]*$/.test(location.hash) ||
          [chapterText, translationNotes].some(target => target && location.hash === `#${target.id}`)) return;
      select(current, false);
      const hash = location.hash.match(/^#verse_([1-9][0-9]{0,2})(?:_([1-9][0-9]{0,2}))?$/);
      if (!hash) {
        input.value = '';
        if (location.hash.startsWith('#verse_')) {
          status.textContent = 'This verse link is unavailable. Enter a verse number to jump to the passage.';
        }
        return;
      }
      const reference = { ...current, firstVerse: Number(hash[1]), lastVerse: Number(hash[2] || hash[1]) };
      input.value = references.format(reference);
      if (reference.firstVerse > reference.lastVerse) {
        status.textContent = 'Enter the first verse before the last verse in the range.';
        input.setAttribute('aria-invalid', 'true');
      } else if (!select(reference, true)) {
        input.setAttribute('aria-invalid', 'true');
      }
    }

    form.addEventListener('submit', event => {
      event.preventDefault();
      const value = input.value.trim();
      const local = current?.chapter && value.match(/^([1-9][0-9]{0,2})(?:\s*[-–—]\s*([1-9][0-9]{0,2}))?$/);
      const reference = local
        ? { ...current, firstVerse: Number(local[1]), lastVerse: Number(local[2] || local[1]) }
        : references.parse(value);
      if (!reference || (reference.firstVerse && reference.firstVerse > reference.lastVerse)) {
        status.textContent = 'Enter an available book and chapter, followed by a verse or range if you want. Try John 3:16–18.';
        input.setAttribute('aria-invalid', 'true');
        return;
      }
      const destination = chapterId(reference);
      if (current && destination === chapterId(current)) {
        if (!select(reference, true)) {
          input.setAttribute('aria-invalid', 'true');
          return;
        }
        input.value = references.format(reference);
        const hash = fragment(reference);
        if (location.hash !== hash) history.pushState(null, '', pageUrl(destination) + hash);
      } else {
        location.href = pageUrl(destination) + fragment(reference);
      }
    });
    window.addEventListener('hashchange', applyFragment);
    applyFragment();
  }

  function initialize() {
    if (!references || !location.pathname.endsWith('/doku.php')) return;
    const query = new URLSearchParams(location.search);
    const action = query.get('do');
    if (action === 'edit' || action === 'draft') {
      addStudyNoteReference();
      return;
    }
    if (action && action !== 'show') return;
    const id = window.JSINFO?.id || query.get('id');
    const match = id?.match(/^bible:([^:]+):(start|[1-9][0-9]*)$/);
    const book = match && references.book(match[1]);
    if (id !== 'bible:start' && id !== notes && !book) return;
    const page = document.querySelector('#dokuwiki__content .page');
    if (!page?.querySelector('h1') || document.getElementById('dw__login')) return;
    const current = book ? { book, chapter: Number(match[2]) || null, firstVerse: null, lastVerse: null } : null;
    const style = document.createElement('style');
    style.textContent = __ARCHIVEWIKI_BIBLE_STYLES__;
    document.head.append(style);
    existingNoteLinks(page, current);
    if (id !== notes) {
      const chapterText = current?.chapter ? window.archivewikiBibleReading?.(page, id) : null;
      const translationNotes = current?.chapter ? window.archivewikiBibleTranslationNotes?.(page) : null;
      installPassageTools(page, current, chapterText, translationNotes);
    }
  }

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', initialize, { once: true });
  else initialize();
})();
