(function () {
  // Return paths use the current archive's ordinary view URLs. They never
  // fetch record content independently, bypass DokuWiki access checks, or
  // rewrite the saved wiki text (including user-customized pages).
  const destinations = {
    employment: { label: 'Return to Experience', hash: '#experience' },
    credentials: { label: 'Return to Education & credentials', hash: '#education_credentials' },
    residential: { label: 'Return to Residential history', hash: '#residential_history' },
  };

  function url(id, hash = '') {
    return `/doku.php?${new URLSearchParams({ id })}${hash}`;
  }

  function anchor(label, href) {
    const a = document.createElement('a');
    a.href = href;
    a.textContent = label;
    return a;
  }

  function sameView(anchor, target, allowTop = true) {
    try {
      const existing = new URL(anchor.href, location.href);
      const wanted = new URL(target, location.href);
      const action = existing.searchParams.get('do');
      if (existing.origin !== wanted.origin || existing.pathname !== wanted.pathname ||
          existing.searchParams.getAll('id').length !== 1 ||
          existing.searchParams.get('id') !== wanted.searchParams.get('id') ||
          existing.searchParams.getAll('do').length > 1 || (action && action !== 'show') || existing.searchParams.has('rev') ||
          existing.searchParams.has('at')) return false;
      return existing.hash === wanted.hash || (allowTop && !existing.hash);
    } catch { return false; }
  }

  function repairGenealogyNavigation(page, id) {
    if (!id.startsWith('genealogy:') || id === 'genealogy:start' || id === 'genealogy:families:start') return;
    // Older and current bundled Genealogy plugins label the whole section as
    // current on individual records. The index is actually a distinct page;
    // convert that non-interactive label into its original navigation link.
    // Leave the existing nav, styles and other actions in their original order.
    const indexes = new Map([['People', 'genealogy:start'], ['Family Group Sheets', 'genealogy:families:start']]);
    for (const navigation of page.querySelectorAll('nav.awg-genealogy-nav[aria-label="Genealogy"]')) {
      for (const marker of navigation.querySelectorAll('span[aria-current="page"]')) {
        const label = marker.textContent.trim();
        const destination = indexes.get(label);
        if (!destination) continue;
        const target = url(destination);
        if ([...navigation.querySelectorAll('a[href]')].some(a => sameView(a, target))) {
          // A customized plugin may already provide the return link. Don't add
          // a duplicate, but ensure the static label no longer claims current-page.
          marker.removeAttribute('aria-current');
        } else {
          marker.replaceWith(anchor(label, target));
        }
      }
    }
  }

  function passageFromNote(id) {
    const references = window.archivewikiBibleReferences;
    const match = id.match(/^bible:notes:entry:passage_([a-z0-9_]+)_c([1-9][0-9]{0,2})(?:_v([1-9][0-9]{0,2})(?:_([1-9][0-9]{0,2}))?)?$/);
    if (!match || !references) return null;
    const book = references.book(match[1]);
    const chapter = Number(match[2]);
    const firstVerse = match[3] ? Number(match[3]) : null;
    const lastVerse = firstVerse === null ? null : Number(match[4] || match[3]);
    if (!book || !book.chapters.includes(chapter) || lastVerse < firstVerse) return null;
    const fragment = firstVerse === null ? '' : `#verse_${firstVerse}${lastVerse === firstVerse ? '' : `_${lastVerse}`}`;
    return { label: `Open ${references.format({ book, chapter, firstVerse, lastVerse })}`,
      target: url(`bible:${book.id}:${chapter}`, fragment) };
  }

  function addNavigation(page, label, actions) {
    if (page.querySelector('.aw-module-navigation')) return;
    const existing = [...page.querySelectorAll('a[href]')];
    const needed = actions.filter(action => !existing.some(a => sameView(a, action.target, action.allowTop)));
    if (!needed.length) return;
    const nav = document.createElement('nav');
    nav.className = 'aw-module-navigation';
    nav.setAttribute('aria-label', label);
    for (const action of needed) nav.append(anchor(action.label, action.target));
    const heading = page.querySelector('h1');
    if (heading) heading.after(nav);
    else page.prepend(nav);
    if (!document.getElementById('aw-module-navigation-styles')) {
      const style = document.createElement('style');
      style.id = 'aw-module-navigation-styles';
      style.textContent = __ARCHIVEWIKI_MODULE_WORKFLOW_CSS__;
      document.head.append(style);
    }
  }

  function initialize() {
    // JSINFO.ACT is the resolved server action, not just the URL's do parameter.
    // The default template emits docInfo/time only for a readable existing page.
    // Skip previews, edits, revision views, missing pages, login and denied views.
    if (!location.pathname.endsWith('/doku.php') || window.JSINFO?.ACT !== 'show' ||
        document.getElementById('dw__login')) return;
    const query = new URLSearchParams(location.search);
    if ((query.has('do') && query.get('do') !== 'show') || query.has('rev') || query.has('at')) return;
    const id = window.JSINFO.id;
    if (typeof id !== 'string') return;
    const page = document.querySelector('#dokuwiki__content .page');
    if (!page || !document.querySelector('#dokuwiki__content .docInfo time')) return;

    repairGenealogyNavigation(page, id);

    const portfolioRecord = id.match(/^portfolio:(employment|credentials|residential):([^:]+)$/);
    if (portfolioRecord && !['start', 'entry_template', '_template'].includes(portfolioRecord[2])) {
      const destination = destinations[portfolioRecord[1]];
      addNavigation(page, 'Portfolio record navigation', [{ label: destination.label, target: url('portfolio:profile', destination.hash) }]);
      return;
    }
    const studyNote = /^bible:notes:entry:[^:]+$/.test(id);
    if (!studyNote && !['bible:notes:topics', 'bible:notes:structured', 'bible:notes:setup'].includes(id)) return;
    const actions = [{ label: 'Return to Study notes', target: url('bible:notes:start') }];
    if (studyNote) {
      const passage = passageFromNote(id);
      // Standard passage notes already contain a backlink. Only furnish a
      // missing exact passage link; a chapter-top link is not a verse-range link.
      actions.push(passage ? { ...passage, allowTop: false } : { label: 'Open WEB Study Bible', target: url('bible:start') });
    }
    addNavigation(page, 'Study note navigation', actions);
  }

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', initialize, { once: true });
  else initialize();
})();
