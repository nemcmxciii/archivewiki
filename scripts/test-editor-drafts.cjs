const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const script = readFileSync(path.join(__dirname, '../src/drafts.js'), 'utf8');
const settled = () => new Promise(resolve => setImmediate(resolve));
const saved = { ok: true, json: async () => ({ saved: true }) };

function openEditor(fetch) {
  const messages = [];
  const editorEvents = {};
  const pageEvents = {};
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
    createElement: () => ({ setAttribute() {} }),
    getElementById: () => null,
    addEventListener: (type, listener) => { pageEvents[type] = listener; },
  };
  const window = { ipc: { postMessage: message => messages.push(message) } };
  vm.runInNewContext(script, {
    window, document, fetch, URLSearchParams, AbortController,
    location: { pathname: '/doku.php' },
    setTimeout: () => 1,
    clearTimeout() {},
  });
  return { editor, form, editorEvents, pageEvents, window, messages };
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
