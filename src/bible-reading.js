(function () {
  const layout = __ARCHIVEWIKI_BIBLE_LAYOUT__;

  function normalized(text) {
    return text.replace(/\s+/g, ' ').trim();
  }

  function fingerprint(lines) {
    let hash = 2166136261;
    // DokuWiki can typeset three periods as one ellipsis while rendering.
    for (const byte of new TextEncoder().encode(lines.join('\n').replaceAll('…', '...'))) {
      hash = Math.imul(hash ^ byte, 16777619);
    }
    return (hash >>> 0).toString(16).padStart(8, '0');
  }

  function rowText(part) {
    if (typeof part === 'string') return part;
    if (part.nodeType === Node.TEXT_NODE) return part.data;
    if (part.nodeType !== Node.ELEMENT_NODE || part.matches('a.fn_top')) return '';
    return Array.from(part.childNodes, rowText).join('');
  }

  function physicalLines(paragraphs) {
    const result = [];
    for (const paragraph of paragraphs) {
      let parts = [];
      const endLine = () => {
        const text = normalized(parts.map(rowText).join(''));
        if (text) result.push({ parts, text });
        else if (parts.some(part => typeof part !== 'string')) return false;
        parts = [];
        return true;
      };
      for (const child of paragraph.childNodes) {
        if (child.nodeType !== Node.TEXT_NODE) {
          if (child.nodeType === Node.ELEMENT_NODE && child.matches('br')) return null;
          parts.push(child);
          continue;
        }
        const lines = child.data.split(/\r?\n/);
        for (let i = 0; i < lines.length; i++) {
          if (i && !endLine()) return null;
          parts.push(lines[i]);
        }
      }
      if (!endLine()) return null;
    }
    return result;
  }

  function renderRows(lines, codes) {
    const content = document.createDocumentFragment();
    let group = null;
    let groupType = '';
    let index = 0;
    for (const code of codes) {
      if (code === '|') { group = null; continue; }
      const parts = lines[index++].parts;
      const poetry = code >= '1' && code <= '4';
      const list = code === 'l';
      const type = poetry ? 'poetry' : list ? 'list' : '';
      if (!type) group = null;
      if (type && (!group || groupType !== type)) {
        group = document.createElement(list ? 'ul' : 'div');
        group.className = list ? 'aw-bible-list' : 'aw-bible-stanza';
        groupType = type;
        content.append(group);
      }
      const heading = code === 'a' || code === 's';
      const row = document.createElement(heading ? 'h2' : list ? 'li' : 'p');
      row.className = poetry ? 'aw-bible-line' : heading ? 'aw-bible-section' :
        code === 'd' ? 'aw-bible-superscription' : 'aw-bible-paragraph';
      if (poetry) row.dataset.indent = code;
      row.append(...parts);
      (group || content).append(row);
    }
    return content;
  }

  function chapterLinks(id) {
    const [, bookId, chapter] = id.split(':');
    const references = window.archivewikiBibleReferences;
    const book = references?.book(bookId);
    const index = book?.chapters.indexOf(Number(chapter)) ?? -1;
    if (index === -1) return null;

    const nav = document.createElement('nav');
    nav.className = 'aw-bible-chapter-links';
    nav.setAttribute('aria-label', 'Adjacent chapters');
    for (const [offset, label, relation] of [[-1, 'Previous', 'prev'], [1, 'Next', 'next']]) {
      const adjacent = book.chapters[index + offset];
      if (adjacent === undefined) continue;
      const link = document.createElement('a');
      const title = references.format({ book, chapter: adjacent, firstVerse: null });
      link.textContent = `${label} chapter – ${title}`;
      link.rel = relation;
      link.href = `/doku.php?${new URLSearchParams({ id: `bible:${book.id}:${adjacent}` })}`;
      nav.append(link);
    }
    return nav.firstChild ? nav : null;
  }

  function chapterOutline(text) {
    const headings = text.querySelectorAll('.aw-bible-section');
    if (headings.length < 2) return null;

    const outline = document.createElement('details');
    outline.className = 'aw-bible-outline';
    const summary = document.createElement('summary');
    summary.textContent = 'Chapter outline';
    const sections = document.createElement('ul');
    headings.forEach((heading, index) => {
      heading.id = `aw-bible-section-${index + 1}`;
      heading.tabIndex = -1;
      const link = document.createElement('a');
      link.textContent = normalized(heading.textContent);
      link.href = `#${heading.id}`;
      link.addEventListener('click', event => {
        if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
        requestAnimationFrame(() => {
          if (location.hash !== `#${heading.id}`) return;
          heading.focus({ preventScroll: true });
          heading.scrollIntoView({ block: 'start' });
        });
      });
      const item = document.createElement('li');
      item.append(link);
      sections.append(item);
    });
    outline.append(summary, sections);
    return outline;
  }

  function install(page, id) {
    const [first, last] = page.querySelectorAll('hr');
    if (!first || !last || first.parentNode !== last.parentNode) return null;
    const nodes = [];
    for (let node = first.nextSibling; node && node !== last; node = node.nextSibling) nodes.push(node);
    const paragraphs = nodes.filter(node => node.nodeType === Node.ELEMENT_NODE);
    if (!paragraphs.length) return null;

    const text = document.createElement('section');
    text.id = 'aw-bible-text';
    text.className = 'aw-bible-text';
    text.setAttribute('aria-label', 'Chapter text');
    text.tabIndex = -1;

    const metadata = layout[id.replace(/^bible:/, '')];
    if (metadata && paragraphs.every(node => node.tagName === 'P' && !node.attributes.length) &&
        nodes.every(node => node.nodeType === Node.ELEMENT_NODE || (node.nodeType === Node.TEXT_NODE && !node.data.trim()))) {
      const [expected, codes] = metadata;
      const lines = physicalLines(paragraphs);
      if (lines && /^[p1234dasl|]+$/.test(codes) && lines.length === codes.replaceAll('|', '').length &&
          fingerprint(lines.map(line => line.text)) === expected) {
        text.append(renderRows(lines, codes));
        for (const node of nodes) node.remove();
      }
    }

    // A customized chapter retains its own layout and inline elements.
    if (!text.firstChild) text.append(...nodes);
    const navigation = [chapterLinks(id), chapterOutline(text)].filter(Boolean);
    if (navigation.length) first.before(...navigation);
    first.after(text);
    return text;
  }

  window.archivewikiBibleReading = install;
})();
