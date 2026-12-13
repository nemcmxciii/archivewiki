(function () {
  window.archivewikiBibleTranslationNotes = function (page) {
    const notes = page.querySelector('div.footnotes');
    if (!notes) return null;
    if (notes.classList.contains('aw-bible-translation-notes')) return notes;
    notes.classList.add('aw-bible-translation-notes');
    if (!notes.id) notes.id = 'aw-bible-translation-notes';
    notes.tabIndex = -1;

    const heading = document.createElement('h2');
    heading.id = `${notes.id}-heading`;
    heading.className = 'aw-bible-notes-heading';
    heading.textContent = 'Translation notes';
    notes.prepend(heading);
    notes.setAttribute('role', 'region');
    notes.setAttribute('aria-labelledby', heading.id);

    const targets = new Map();
    for (const reference of page.querySelectorAll('a.fn_top[id][href]')) {
      const number = reference.id.match(/^fnt__([1-9][0-9]*)$/)?.[1];
      if (!number || reference.getAttribute('href') !== `#fn__${number}`) continue;
      const backlink = document.getElementById(`fn__${number}`);
      if (!backlink?.matches('a.fn_bot') || !notes.contains(backlink) || backlink.getAttribute('href') !== `#${reference.id}`) continue;
      reference.classList.add('aw-bible-note-reference');
      reference.setAttribute('aria-label', `${reference.textContent.trim()} Read translation note`);
      backlink.classList.add('aw-bible-note-return');
      backlink.setAttribute('aria-label', `${backlink.textContent.trim()} Return to the passage from translation note`);
      targets.set(reference, backlink);
      targets.set(backlink, reference);
    }

    page.addEventListener('click', event => {
      if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
      const target = targets.get(event.target.closest?.('a'));
      if (!target) return;
      // Let the browser update the fragment and history before moving focus to the linked reference.
      requestAnimationFrame(() => {
        if (location.hash !== `#${target.id}`) return;
        target.focus({ preventScroll: true });
        target.scrollIntoView({ block: 'nearest' });
      });
    });
    return notes;
  };
})();
