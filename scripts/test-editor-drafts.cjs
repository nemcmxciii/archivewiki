const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const script = readFileSync(path.join(__dirname, '../src/drafts.js'), 'utf8');
const editorUi = readFileSync(path.join(__dirname, '../src/editor-ui.js'), 'utf8');
const settled = () => new Promise(resolve => setImmediate(resolve));
const saved = { ok: true, json: async () => ({ saved: true }) };

function openEditor(fetch) {
  const messages = [];
  const editorEvents = {};
  const pageEvents = {};
  const statusNodes = [];
  const timers = new Map();
  let timerId = 0;
  const fields = { id: { value: 'journal:test' } };
  const form = { elements: { namedItem: name => fields[name] }, prepend() {} };
  const editor = {
    value: 'Published text',
    form,
    addEventListener: (type, listener) => { editorEvents[type] = listener; },
  };
  const document = {
    readyState: 'complete',
    querySelector: () => editor,
    createElement() {
      let text = '';
      const changes = [];
      const node = {
        changes, setAttribute() {},
        get textContent() { return text; },
        set textContent(value) { text = value; changes.push(value); },
      };
      statusNodes.push(node);
      return node;
    },
    getElementById: () => null,
    addEventListener: (type, listener) => { pageEvents[type] = listener; },
  };
  const window = { ipc: { postMessage: message => messages.push(message) } };
  vm.runInNewContext(script, {
    window, document, fetch, URLSearchParams, AbortController,
    location: { pathname: '/doku.php' },
    setTimeout(callback, delay) {
      const id = ++timerId;
      timers.set(id, { callback, delay });
      return id;
    },
    clearTimeout(id) { timers.delete(id); },
  });
  return {
    editor, form, editorEvents, pageEvents, window, messages, statusNodes,
    startAutosave() {
      const [id, timer] = [...timers].find(([, entry]) => entry.delay === 300);
      timers.delete(id);
      timer.callback();
    },
  };
}

for (const latestWriteSucceeds of [true, false]) {
  test(`leaving checks for text typed during lock release (${latestWriteSucceeds ? 'saves it' : 'blocks on failure'})`, async () => {
    const writes = [];
    let finishRelease;
    const page = openEditor((_, { body }) => {
      if (body.get('release')) {
        if (!finishRelease) return new Promise(resolve => { finishRelease = resolve; });
        return Promise.resolve({ ok: true });
      }
      writes.push(body.get('wikitext'));
      return Promise.resolve(writes.length === 1 || latestWriteSucceeds ? saved : { ok: false });
    });
    page.editor.value = 'First edit';
    page.window.archivewikiCheckDraft(1);
    await settled();
    assert.deepEqual(writes, ['First edit']);
    assert.deepEqual(page.messages, []);

    page.editor.value = 'First edit and one more thought';
    page.editorEvents.input();
    finishRelease({ ok: true });
    await settled();
    assert.deepEqual(writes, ['First edit', 'First edit and one more thought']);
    assert.deepEqual(page.messages, [latestWriteSucceeds ? 'draft:1:saved' : 'draft:1:blocked']);
  });
}

for (const action of ['save', 'cancel']) {
  test(`older WebKit can replay ${action} with its original button`, async () => {
    const page = openEditor(() => { throw new Error('Save and Cancel use the page form'); });
    let buttonClicks = 0;
    let intercepted = false;
    const button = {
      type: 'submit', name: `do[${action}]`, form: page.form,
      click: () => { buttonClicks++; },
    };
    page.editor.value = 'Unpublished text';
    page.pageEvents.click({ button: 0, target: { closest: selector => selector === 'button, input' ? button : null } });
    page.pageEvents.submit({
      target: page.form,
      preventDefault: () => { intercepted = true; },
      stopImmediatePropagation() {},
    });
    await settled();
    assert.equal(intercepted, true);
    assert.equal(buttonClicks, 1);
  });
}

test('draft progress stays visible while announcements report meaningful changes', async () => {
  const responses = [saved, saved, { ok: false }, saved];
  const page = openEditor(async () => responses.shift());
  const [status, announcement] = page.statusNodes;
  for (const text of ['First thought', 'Second thought', 'Third thought', 'Fourth thought']) {
    page.editor.value = text;
    page.editorEvents.input();
    page.startAutosave();
    assert.equal(status.textContent, 'Saving draft…');
    await settled();
  }
  assert.equal(status.textContent, 'Draft saved');
  assert.equal(announcement.changes[0], 'Draft saved');
  assert.match(announcement.changes[1], /Draft could not be saved/);
  assert.equal(announcement.changes[2], 'Draft saved');
  assert.equal(announcement.changes.length, 3);
});

test('draft recovery focuses its context and keeps the actions in natural tab order', () => {
  for (const state of ['comparison', 'conflict', 'already-focused']) {
    const buttons = ['recover', 'draftdel', 'show'].map((action, index) => ({
      action, tabindex: index + 1,
      removeAttribute(name) { delete this[name]; },
    }));
    const added = [];
    const heading = {
      focus() { document.activeElement = this; },
      insertAdjacentElement(position, element) { added.push([position, element]); },
    };
    const warning = { focus() { document.activeElement = this; } };
    const body = {};
    const currentFocus = state === 'already-focused' ? buttons[0] : body;
    const form = {
      id: 'dw__editform',
      closest: selector => selector === '.page' ? { querySelector: tag => tag === 'h1' ? heading : null } : null,
      querySelector: selector => selector === 'button[name="do[recover]"]' ? buttons[0] : null,
      querySelectorAll: () => buttons,
      setAttribute(name, value) { this[name] = value; },
      focus() { document.activeElement = this; },
    };
    const document = {
      readyState: 'complete', body, activeElement: currentFocus,
      querySelector: selector => selector === '#dokuwiki__content > .pad > .error' && state === 'conflict' ? warning : null,
      getElementById: id => id === 'dw__editform' ? form : null,
      createElement: tag => ({
        tag,
        appendChild(child) { this.child = child; },
        addEventListener(name, handler) { this[name] = handler; },
      }),
    };
    vm.runInNewContext(script, {
      window: { JSINFO: { id: 'journal:test' } },
      document, URLSearchParams, location: { pathname: '/doku.php', search: '?do=draft' },
    });
    const expectedFocus = state === 'comparison' ? heading : state === 'conflict' ? warning : currentFocus;
    assert.equal(document.activeElement, expectedFocus);
    if (state !== 'already-focused') assert.equal(expectedFocus.tabIndex, -1);
    assert.deepEqual(buttons.map(button => button.tabindex), [undefined, undefined, undefined]);
    assert.equal(form['aria-label'], 'Draft actions');
    assert.equal(form.tabIndex, -1);
    assert.equal(added[0][0], 'afterend');
    const link = added[0][1].child;
    assert.equal(link.href, '#dw__editform');
    assert.equal(link.textContent, 'Go to draft actions');
    link.click({ preventDefault() {} });
    assert.equal(document.activeElement, form);
  }
});

test('preview focuses its heading and provides a direct return to the editor', () => {
  const order = [];
  const created = [];
  const heading = { matches: () => true };
  const preview = { before: action => { assert.equal(action.children[0].textContent, 'Return to editing'); } };
  const box = {
    getAttribute: () => 'application',
    removeAttribute() {},
    querySelector: () => null,
    parentElement: {
      querySelector: selector => selector === ':scope > #scroll__here' ? { nextElementSibling: heading } : preview,
    },
  };
  const editor = { id: 'wiki__text', form: { closest: () => box }, before() {} };
  const document = {
    readyState: 'complete',
    activeElement: editor,
    getElementById: () => null,
    querySelector: () => editor,
    createElement(tag) {
      const node = {
        tag, children: [], attrs: {},
        append(child) { this.children.push(child); },
        setAttribute(name, value) { this.attrs[name] = value; },
        addEventListener(type, listener) { this[type] = listener; },
      };
      created.push(node);
      return node;
    },
  };
  for (const [target, name] of [[heading, 'preview'], [editor, 'editor']]) {
    target.focus = () => { order.push(name); document.activeElement = target; };
    target.scrollIntoView = () => {};
  }
  vm.runInNewContext(editorUi, {
    window: { JSINFO: { ACT: 'preview' } }, document, setTimeout: callback => callback(),
  });
  assert.equal(heading.tabIndex, -1);
  const button = created.find(node => node.tag === 'button');
  assert.equal(button.attrs['aria-controls'], 'wiki__text');
  assert.deepEqual(order, ['preview']);
  button.click();
  assert.deepEqual(order, ['preview', 'editor']);
});

test('preview returns focus to the active visual editor, not its hidden source field', () => {
  const code = editorUi.slice(editorUi.indexOf('function preparePreview('), editorUi.indexOf('function installEditorUi('));
  for (const visual of [true, false]) {
    const focused = [];
    const heading = { matches: () => true, focus() { focused.push('preview'); }, scrollIntoView() {} };
    const editor = { id: 'wiki__text', focus() { focused.push('wiki'); }, scrollIntoView() {} };
    const body = { id: 'aw-quick-note-body' };
    let resume;
    const preview = { before() {} };
    const box = { parentElement: {
      querySelector: selector => selector === ':scope > #scroll__here' ? { nextElementSibling: heading } : preview,
    } };
    const document = {
      readyState: 'complete', activeElement: editor,
      getElementById: id => id === body.id ? body : null,
      createElement(tag) {
        const node = { attrs: {}, append() {}, setAttribute(name, value) { this.attrs[name] = value; },
          addEventListener(name, listener) { this[name] = listener; } };
        if (tag === 'button') resume = node;
        return node;
      },
    };
    vm.runInNewContext(code + '\npreparePreview(editor, box);', {
      window: { JSINFO: { ACT: 'preview' }, archivewikiFocusVisualEditor() {
        if (visual) focused.push('visual');
        return visual;
      } }, editor, box, document, setTimeout: callback => callback(),
    });
    assert.equal(resume.attrs['aria-controls'], 'wiki__text aw-quick-note-body');
    resume.click();
    assert.deepEqual(focused, ['preview', visual ? 'visual' : 'wiki']);
  }
});

test('new-page title seed applies once to a blank matching editor and preserves exact title', () => {
  const code = editorUi.slice(editorUi.indexOf('function applyPendingPageTitle('), editorUi.indexOf('function preparePreview('));
  function fixture({value = '', title = 'My Family Trip: 2026', action = 'edit', currentId = 'my_family_trip_2026', query = 'token', pendingToken = 'token', draft = false, readOnly = false} = {}) {
    let pending = JSON.stringify({ id: 'my_family_trip_2026', title, token: pendingToken });
    let removed = 0;
    const events = [];
    const editor = { value, readOnly, dispatchEvent(event) { events.push(event.type); }, setSelectionRange(start, end) { this.selection = [start, end]; } };
    const context = {
      window: { location: { search: '?aw_title_seed=' + query }, JSINFO: { ACT: action, id: currentId },
        sessionStorage: { getItem() { return pending; }, removeItem() { removed++; pending = null; } } },
      document: { getElementById() { return draft ? { textContent: 'Draft available' } : null; } },
      URLSearchParams, Event, editor,
    };
    vm.createContext(context);
    vm.runInContext(code + '\napplyPendingPageTitle(editor);', context);
    vm.runInContext('applyPendingPageTitle(editor);', context);
    return { editor, removed, events };
  }
  const seeded = fixture();
  assert.equal(seeded.editor.value, '====== My Family Trip: 2026 ======\n\n');
  assert.deepEqual(seeded.events, ['input', 'change']);
  assert.equal(seeded.removed, 1);
  assert.deepEqual(seeded.editor.selection, [seeded.editor.value.length, seeded.editor.value.length]);
  for (const options of [
    { value: 'A saved page' }, { value: 'Template content' }, { action: 'preview' }, { currentId: 'another_page' },
    { title: 'Invalid\nsecond heading' }, { draft: true }, { readOnly: true }, { query: 'wrong-token' },
  ]) {
    const unchanged = fixture(options);
    assert.equal(unchanged.editor.value, options.value || '');
    assert.deepEqual(unchanged.events, []);
  }
});

test('discard action requires explicit confirmation and defaults focus to Keep', () => {
  const promptCode = script.slice(script.indexOf('function discardPrompt('), script.indexOf('function prepareDraftRecovery('));
  const doc = { activeElement: null };
  function element(tag) {
    return { tag, style: {}, children: [], attrs: {},
      append(...children) { this.children.push(...children); },
      after(panel) { this.panel = panel; },
      setAttribute(name, value) { this.attrs[name] = value; },
      addEventListener(name, callback) { this[name] = callback; },
      focus() { doc.activeElement = this; },
    };
  }
  doc.createElement = element;
  doc.createTextNode = text => ({ text });
  const button = element('button');
  const calls = [];
  const context = { document: doc, button, calls };
  vm.runInNewContext(promptCode + '\nthis.confirmation = discardPrompt(button, "Discard your draft?", "Keep draft", "Delete draft", () => calls.push("delete"));', context);
  const [message, keep, , discard] = button.panel.children;
  assert.equal(button.panel.hidden, true);
  context.confirmation.show();
  assert.equal(doc.activeElement, keep);
  assert.equal(keep.attrs['aria-describedby'], message.id);
  assert.deepEqual(calls, []);
  keep.click();
  assert.equal(button.panel.hidden, true);
  assert.equal(doc.activeElement, button);
  context.confirmation.show();
  button.panel.keydown({ key: 'Escape', preventDefault() {}, stopPropagation() {} });
  assert.equal(button.panel.hidden, true);
  assert.deepEqual(calls, []);
  context.confirmation.show();
  discard.click();
  assert.deepEqual(calls, ['delete']);
});

test('invalid visual fields block navigation even when the serialized draft is unchanged', async () => {
  const requests = [];
  const calls = [];
  let valid = false;
  const page = openEditor(async (_, { body }) => { requests.push(body.toString()); return saved; });
  page.window.archivewikiVisualDraftReady = (feedback, saving) => { calls.push([feedback, saving]); return valid; };
  page.window.archivewikiCheckDraft(1);
  await settled();
  assert.deepEqual(page.messages, ['draft:1:blocked']);
  assert.equal(calls[0][0], true);
  assert.deepEqual(requests, []);
  valid = true;
  page.window.archivewikiCheckDraft(2);
  await settled();
  assert.deepEqual(page.messages, ['draft:1:blocked', 'draft:2:saved']);
  assert.match(requests[0], /release=1/);
});

test('invalid visual input appearing during lock release prevents navigation', async () => {
  let finishRelease;
  let valid = true;
  const page = openEditor((_, { body }) => body.has('release')
    ? new Promise(resolve => { finishRelease = resolve; })
    : Promise.resolve(saved));
  page.window.archivewikiVisualDraftReady = () => valid;
  page.window.archivewikiCheckDraft(1);
  await settled();
  assert.equal(typeof finishRelease, 'function');
  valid = false;
  finishRelease({ ok: true });
  await settled();
  assert.deepEqual(page.messages, ['draft:1:blocked']);
});

test('invalid visual fields stop Save before canceling the pending body autosave', async () => {
  const writes = [];
  const page = openEditor(async (_, { body }) => { writes.push(body.get('wikitext')); return saved; });
  page.editor.value = 'New valid writing';
  page.editorEvents.input();
  const calls = [];
  page.window.archivewikiVisualDraftReady = (feedback, saving) => { calls.push([feedback, saving]); return false; };
  let prevented = false;
  const save = { name: 'do[save]', form: page.form };
  page.pageEvents.submit({ target: page.form, submitter: save,
    preventDefault() { prevented = true; }, stopImmediatePropagation() {} });
  assert.equal(prevented, true);
  assert.deepEqual(calls, [[true, true]]);
  page.startAutosave();
  await settled();
  assert.deepEqual(writes, ['New valid writing']);
});
