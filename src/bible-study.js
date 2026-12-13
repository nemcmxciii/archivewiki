(function () {
  const references = window.archivewikiBibleReferences;
  const notes = 'bible:notes:start';
  const passageParam = 'aw-passage';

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
      element.classList.add('aw-bible-verse');
      for (let verse = first; verse <= last; verse++) {
        if (!markers.has(verse)) markers.set(verse, element);
      }
    }
    return markers;
  }

  function rangeFromLocation(current, value) {
    const range = value?.match(/^([1-9][0-9]{0,2})(?:_([1-9][0-9]{0,2}))?$/);
    if (!range) return null;
    return { ...current, firstVerse: Number(range[1]), lastVerse: Number(range[2] || range[1]) };
  }

  function hasRange(markers, reference) {
    return markers.has(reference.firstVerse) && markers.has(reference.lastVerse);
  }

  function missingVerseMessage(markers, reference) {
    const chapter = references.format({ ...reference, firstVerse: null });
    const available = references.formatVerseRanges(markers.keys());
    if (!available) return `No numbered verses were found in ${chapter}. Try opening the chapter without a verse number.`;
    return `That verse or range is unavailable. In ${chapter}, choose from verses ${available}.`;
  }

  async function loadVerseMarkers(destination, signal) {
    const response = await fetch(pageUrl(destination), { signal, mode: 'same-origin', cache: 'no-store' });
    if (!response.ok) throw new Error('The chapter did not load.');
    // Read the rendered verses without loading the destination's scripts or media.
    const template = document.createElement('template');
    template.innerHTML = await response.text();
    const page = template.content.querySelector('#dokuwiki__content .page');
    if (!page || template.content.getElementById('dw__login')) throw new Error('The chapter is unavailable.');
    return verseMarkers(page);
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

  function sectionLink(label, target) {
    const anchor = link(label, `#${target.id}`, 'aw-bible-skip');
    anchor.addEventListener('click', event => {
      if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
      // Preserve normal fragment navigation/history, then explicitly place keyboard
      // and assistive focus at the requested reading region in WebKit.
      requestAnimationFrame(() => {
        if (location.hash !== `#${target.id}`) return;
        target.focus({ preventScroll: true });
        target.scrollIntoView({ block: 'start' });
      });
    });
    return anchor;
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
    input.setAttribute('aria-describedby', 'aw-bible-passage-help aw-bible-passage-status');
    const help = document.createElement('p');
    help.id = 'aw-bible-passage-help';
    help.textContent = current?.chapter
      ? 'Try John 3:16 or enter a range in this chapter, such as 16–18.'
      : 'Try John 3:16–18, Psalm 23, or Jude 5.';
    const submit = document.createElement('button');
    submit.type = 'submit';
    submit.textContent = 'Open passage';
    controls.append(input, submit);
    const status = document.createElement('p');
    status.id = 'aw-bible-passage-status';
    status.setAttribute('role', 'status');
    status.setAttribute('aria-atomic', 'true');
    form.append(label, help, controls, status);
    const actions = document.createElement('div');
    actions.className = 'aw-bible-actions';
    const notesLink = link('Study notes', pageUrl(notes));
    const study = current?.chapter ? link('Study this chapter', studyNoteUrl(current)) : null;
    if (study) actions.append(study);
    actions.append(notesLink);
    if (chapterText) actions.append(sectionLink('Chapter text', chapterText));
    if (translationNotes) actions.append(sectionLink('Translation notes', translationNotes));
    tools.append(form, actions);
    const title = page.querySelector('h1');
    if (title) title.after(tools);
    else page.prepend(tools);

    let selection;
    let displayedRange;
    let observedLocation;
    let pendingNavigation;

    function clearFeedback() {
      status.textContent = '';
      input.removeAttribute('aria-invalid');
    }

    function showError(message) {
      status.textContent = message;
      input.setAttribute('aria-invalid', 'true');
      input.focus();
    }

    function cancelNavigation() {
      pendingNavigation?.abort();
      pendingNavigation = null;
    }

    function select(reference, focus) {
      const first = reference.firstVerse;
      const last = reference.lastVerse;
      if (!study) return;
      displayedRange = fragment(reference);
      selection?.remove();
      for (const marker of new Set(markers.values())) marker.classList.remove('aw-bible-selected');
      study.href = studyNoteUrl(reference);
      input.value = first || focus ? references.format(reference) : '';
      study.textContent = first ? `Study ${input.value}` : 'Study this chapter';
      if (first) {
        for (let verse = first; verse <= last; verse++) markers.get(verse)?.classList.add('aw-bible-selected');
        const marker = markers.get(first);
        const summary = document.createElement('strong');
        summary.id = 'aw-bible-selection-label';
        summary.textContent = `Selected passage ${input.value}`;
        selection = document.createElement('span');
        selection.className = 'aw-bible-selection';
        selection.tabIndex = -1;
        selection.setAttribute('role', 'group');
        selection.setAttribute('aria-labelledby', summary.id);
        // Distinct visible names avoid ambiguous voice commands when both the
        // study-toolbar action and inline action are in the same document.
        selection.append(summary, link(`Write a study note for ${input.value}`, study.href, 'aw-bible-inline-study'));
        marker.before(selection);
        if (!focus) return;
        selection.focus({ preventScroll: true });
        selection.scrollIntoView({ block: 'center' });
      } else if (focus) input.focus();
    }

    function rememberPassage(reference, navigate) {
      const url = new URL(location.href);
      const hash = fragment(reference);
      if (hash) url.searchParams.set(passageParam, hash.slice('#verse_'.length));
      else url.searchParams.delete(passageParam);
      if (navigate) url.hash = hash;
      if (url.href === location.href) return;
      // Keep the selection in the query so that in-page note and heading links can change the scroll target.
      if (navigate) history.pushState(null, '', url);
      else history.replaceState(history.state, '', url);
      observedLocation = location.href;
    }

    function applyLocation() {
      if (!current?.chapter) return;
      if (!location.hash.startsWith('#verse_')) {
        const stored = new URLSearchParams(location.search).get(passageParam);
        const reference = rangeFromLocation(current, stored);
        const restored = reference && reference.firstVerse <= reference.lastVerse && hasRange(markers, reference)
          ? reference : current;
        if (fragment(restored) !== displayedRange) {
          clearFeedback();
          select(restored, false);
        }
        return;
      }

      clearFeedback();
      const reference = rangeFromLocation(current, location.hash.slice('#verse_'.length));
      if (!reference) {
        select(current, false);
        showError('This verse link is unavailable. Enter a verse number to jump to the passage.');
        return;
      }
      if (reference.firstVerse <= reference.lastVerse && hasRange(markers, reference)) {
        select(reference, true);
        rememberPassage(reference, false);
        return;
      }

      select(current, false);
      input.value = references.format(reference);
      showError(reference.firstVerse > reference.lastVerse
        ? 'Enter the first verse before the last verse in the range.'
        : missingVerseMessage(markers, reference));
    }

    input.addEventListener('input', () => {
      cancelNavigation();
      clearFeedback();
    });
    form.addEventListener('submit', async event => {
      event.preventDefault();
      cancelNavigation();
      clearFeedback();
      const value = input.value.trim();
      const local = current?.chapter && value.match(/^([1-9][0-9]{0,2})(?:\s*[-–—]\s*([1-9][0-9]{0,2}))?$/);
      const reference = local
        ? { ...current, firstVerse: Number(local[1]), lastVerse: Number(local[2] || local[1]) }
        : references.parse(value);
      if (!reference) {
        showError('Enter a book and chapter, with an optional verse or range. Try John 3:16–18.');
        return;
      }
      if (reference.firstVerse > reference.lastVerse) {
        showError('Enter the first verse before the last verse in the range.');
        return;
      }
      const destination = chapterId(reference);
      if (current && destination === chapterId(current)) {
        if (reference.firstVerse && !hasRange(markers, reference)) {
          showError(missingVerseMessage(markers, reference));
          return;
        }
        select(reference, true);
        rememberPassage(reference, true);
        return;
      }
      if (!reference.firstVerse) {
        location.href = pageUrl(destination);
        return;
      }

      const request = new AbortController();
      pendingNavigation = request;
      const timeout = setTimeout(() => request.abort(), 8000);
      status.textContent = `Checking ${references.format(reference)}…`;
      try {
        const destinationMarkers = await loadVerseMarkers(destination, request.signal);
        if (pendingNavigation !== request) return;
        if (hasRange(destinationMarkers, reference)) location.href = pageUrl(destination) + fragment(reference);
        else showError(missingVerseMessage(destinationMarkers, reference));
      } catch {
        if (pendingNavigation === request) {
          showError('The chapter could not be checked. Try again, or open it without a verse number.');
        }
      } finally {
        clearTimeout(timeout);
        if (pendingNavigation === request) pendingNavigation = null;
      }
    });
    function syncLocation() {
      if (location.href === observedLocation) return;
      if (pendingNavigation) clearFeedback();
      cancelNavigation();
      applyLocation();
      observedLocation = location.href;
    }
    window.addEventListener('hashchange', syncLocation);
    window.addEventListener('popstate', syncLocation);
    syncLocation();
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
