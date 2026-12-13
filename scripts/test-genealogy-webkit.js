// JavaScript assertions for the synthetic WKWebView fixture; no actual wiki is used.
(function () {
  function assert(ok, why) { if(!ok) throw new Error(why); }
  function key(input, key) { const e = new KeyboardEvent('keydown',{key,bubbles:true,cancelable:true}); input.dispatchEvent(e); return e; }
  function type(input, value) { input.focus(); input.value=value; input.dispatchEvent(new Event('input',{bubbles:true})); }
  function select(input, query) {
    type(input,query);
    assert(input.getAttribute('aria-expanded')==='true', 'suggestions expanded');
    const list = document.getElementById(input.getAttribute('aria-controls'));
    assert(list && list.children.length > 0 && list.getAttribute('role')==='listbox', 'listbox options');
    key(input,'ArrowUp');
    const active = document.getElementById(input.getAttribute('aria-activedescendant'));
    assert(active && active.getAttribute('aria-selected')==='true', 'arrow key aria selected');
    assert(document.activeElement===input, 'DOM focus remains on input');
    assert(key(input,'Enter').defaultPrevented, 'selection does not submit form');
    assert(input.readOnly && input.getAttribute('aria-expanded')==='false' && !input.hasAttribute('aria-activedescendant'), 'selection closes list and links readonly name');
    assert(document.activeElement===input, 'select keeps input focus');
  }
  const form = document.querySelector('.awg-family-form');
  const parent = form.querySelector('.awg-family-member');
  const input = parent.querySelector('.awg-person-input');
  const hidden = parent.querySelector('.awg-person-id');
  const clear = parent.querySelector('.awg-person-clear');
  const update = parent.querySelector('.awg-person-profile-update input');
  select(input,'Alice');
  assert(hidden.value==='genealogy:alice' && !clear.hidden, 'linked id and clear action');
  update.click();
  assert(!input.readOnly && update.checked, 'opt in unlocks name');
  type(input,'Alice revised');
  assert(hidden.value==='genealogy:alice' && input.getAttribute('aria-expanded')==='false', 'name correction does not implicitly relink');
  clear.click();
  assert(document.activeElement===input && input.value==='' && hidden.value==='' && clear.hidden && !input.readOnly && !update.checked && update.value==='1', 'clear resets state and returns focus');
  type(input, 'No such fixture person');
  assert(input.getAttribute('aria-expanded')==='false' && parent.querySelector('.awg-person-message').textContent.includes('No available matches'), 'empty search is explained without a fake list option');
  type(input, 'Alice');
  key(input, 'ArrowDown');
  assert(input.hasAttribute('aria-activedescendant'), 'down arrow selects a candidate');
  key(input, 'Escape');
  assert(!input.hasAttribute('aria-activedescendant') && input.getAttribute('aria-expanded')==='false' && document.activeElement===input, 'escape closes popup without losing focus');
  key(input, 'ArrowDown');
  assert(input.getAttribute('aria-expanded')==='true', 'down arrow can reopen suggestions');
  key(input, 'Tab');
  assert(input.getAttribute('aria-expanded')==='false' && hidden.value==='', 'tab dismisses popup without accidentally linking');
  type(input, '');
  const add = form.querySelector('.awg-add-child');
  add.click();
  let children = form.querySelectorAll('.awg-child-row');
  assert(children.length===2, 'new child row');
  const childInput = children[1].querySelector('.awg-person-input');
  assert(document.activeElement===childInput && children[1].querySelector('legend').textContent==='Child 2', 'new row focus and numbered group');
  assert(childInput.getAttribute('aria-controls')!==children[0].querySelector('input[role=combobox]').getAttribute('aria-controls'), 'cloned combobox ID unique');
  assert(children[1].querySelector('.awg-person-profile-update input').value==='1', 'new row preserves opt-in checkbox value');
  children[1].querySelector('.awg-remove-child').click();
  children = form.querySelectorAll('.awg-child-row');
  assert(children.length===1 && document.activeElement===children[0].querySelector('.awg-person-input'), 'remove restores nearest row focus');
  select(children[0].querySelector('.awg-person-input'),'First Child');
  children[0].querySelector('.awg-remove-child').click();
  const only = children[0];
  assert(!only.querySelector('.awg-person-id').value && !only.querySelector('.awg-person-input').value && !only.querySelector('.awg-person-input').readOnly && only.querySelector('.awg-person-profile-update input').value==='1' && only.querySelector('.awg-person-clear').hidden && document.activeElement===only.querySelector('.awg-person-input'), 'sole row clear is complete and focus is preserved');
  const title = form.querySelector('[name=title]');
  form.dispatchEvent(new Event('submit',{bubbles:true,cancelable:true}));
  assert(title.getAttribute('aria-invalid')==='true' && document.activeElement===title && document.getElementById(title.getAttribute('aria-describedby'))===form.querySelector('.awg-family-result'),'invalid title receives focus and linked error explanation');
  type(title,'Test family');
  assert(!title.hasAttribute('aria-invalid') && !title.hasAttribute('aria-describedby') && !form.querySelector('.awg-family-result').textContent,'correction clears invalid state and explanation');
  const save=form.querySelector('button[type=submit]'), original=save.textContent;
  let pending, posts=0; jQuery.post=()=>{posts++; pending=jQuery.Deferred(); return pending;};
  form.dispatchEvent(new Event('submit',{bubbles:true,cancelable:true}));
  assert(save.getAttribute('aria-disabled')==='true' && save.textContent===original,'save command remains stable');
  form.dispatchEvent(new Event('submit',{bubbles:true,cancelable:true}));
  assert(posts===1, 'repeat submission is prevented while saving');
  pending.reject({status:500});
  assert(!save.hasAttribute('aria-disabled') && document.activeElement===form.querySelector('.awg-family-result') && title.value==='Test family','failure retains input and focuses status');
  const person = document.querySelector('.awg-newperson');
  const name = person.querySelector('[name=name]');
  person.dispatchEvent(new Event('submit', {bubbles: true, cancelable: true}));
  assert(name.getAttribute('aria-invalid')==='true' && document.activeElement===name, 'missing person name is focused');
  type(name, 'Test New Person');
  const create=person.querySelector('button[type=submit]'), createName=create.textContent;
  person.dispatchEvent(new Event('submit',{bubbles:true,cancelable:true}));
  assert(create.getAttribute('aria-disabled')==='true' && create.textContent===createName, 'create command remains stable');
  pending.reject({status:500});
  assert(document.activeElement===person.querySelector('.awg-newperson-result') && name.value==='Test New Person', 'failed create retains input and focuses status');
  return 'PASS: combobox, focus, add/remove child, profile links, invalid/error feedback';
})()
