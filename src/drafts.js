(function () {
  if (!location.pathname.endsWith("/doku.php")) return;

  var draftUrl = "/_archivewiki/drafts";
  var proceed = function (action) { action(true); };
  window.archivewikiAfterDraftSaved = function (action) { proceed(action); };
  window.archivewikiCheckDraft = function (ticket) {
    proceed(function (saved) {
      window.ipc.postMessage("draft:" + ticket + ":" + (saved ? "saved" : "blocked"));
    });
  };

  function discardPrompt(button, question, keepLabel, discardLabel, confirm) {
    // Inline confirmation works in WKWebView without requiring a JavaScript
    // modal delegate. Focus the non-destructive choice first.
    var panel = document.createElement("div");
    panel.className = "aw-draft-discard-confirmation";
    panel.style.cssText = "clear:both;margin-block:.65rem;padding:.6rem;border:1px solid var(--aw-terminal-line);";
    panel.setAttribute("role", "group");
    panel.hidden = true;
    var message = document.createElement("p");
    message.id = "archivewiki-draft-discard-question";
    message.textContent = question;
    panel.setAttribute("aria-labelledby", message.id);
    var keep = document.createElement("button");
    keep.type = "button";
    keep.textContent = keepLabel;
    keep.setAttribute("aria-describedby", message.id);
    var discard = document.createElement("button");
    discard.type = "button";
    discard.textContent = discardLabel;
    discard.setAttribute("aria-describedby", message.id);
    function close() {
      panel.hidden = true;
      button.focus();
    }
    keep.addEventListener("click", close);
    discard.addEventListener("click", function () { close(); confirm(); });
    panel.addEventListener("keydown", function (event) {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      close();
    });
    panel.append(message, keep, document.createTextNode(" "), discard);
    button.after(panel);
    return { show: function () { panel.hidden = false; keep.focus(); } };
  }

  function prepareDraftRecovery() {
    var form = document.getElementById("dw__editform");
    if (!form || !form.querySelector('button[name="do[recover]"]')) return;
    // Let readers encounter the recovery heading and comparison before the form actions.
    for (var button of form.querySelectorAll('button[name="do[recover]"], button[name="do[draftdel]"], button[name="do[show]"]')) {
      button.removeAttribute("tabindex");
    }
    var remove = form.querySelector('button[name="do[draftdel]"]');
    if (remove) {
      var confirmed = false;
      var prompt = discardPrompt(remove,
        "Delete this unsaved draft? Your saved page will stay as it is, but the draft cannot be recovered from this screen.",
        "Keep draft", "Delete draft permanently", function () {
          confirmed = true;
          try { remove.click(); } finally { confirmed = false; }
        });
      function checkDelete(event) {
        if (confirmed) return;
        event.preventDefault();
        event.stopImmediatePropagation();
        prompt.show();
      }
      remove.addEventListener("click", checkDelete, true);
      form.addEventListener("submit", function (event) {
        if (event.submitter === remove) checkDelete(event);
      }, true);
    }
    var heading = form.closest(".page")?.querySelector("h1");
    if (!heading) return;

    var shortcut = document.createElement("p");
    var link = document.createElement("a");
    link.href = "#" + form.id;
    link.textContent = "Go to draft actions";
    link.addEventListener("click", function (event) {
      event.preventDefault();
      form.focus();
    });
    shortcut.appendChild(link);
    heading.insertAdjacentElement("afterend", shortcut);
    form.setAttribute("aria-label", "Draft actions");
    form.tabIndex = -1;

    if (document.activeElement === document.body) {
      var warning = document.querySelector("#dokuwiki__content > .pad > .error");
      var start = warning || heading;
      start.tabIndex = -1;
      start.focus();
    }
  }

  function initialize() {
    var editor = document.querySelector("#dw__editform #wiki__text:not([readonly])");
    if (!editor) {
      prepareDraftRecovery();
      var id = (window.JSINFO && window.JSINFO.id) || new URLSearchParams(location.search).get("id") || "start";
      var action = new URLSearchParams(location.search).get("do");
      if (id === "start" && (!action || action === "show")) showDrafts();
      return;
    }

    var form = editor.form;
    var status = document.createElement("p");
    status.className = "aw-draft-status";
    status.setAttribute("aria-hidden", "true");
    var announcement = document.createElement("p");
    announcement.className = "a11y";
    announcement.setAttribute("role", "status");
    announcement.setAttribute("aria-atomic", "true");
    var oldStatus = document.getElementById("draft__status");
    var hasDraft = !!oldStatus?.textContent.trim() || window.textChanged === true;
    if (oldStatus) {
      if (oldStatus.textContent.trim()) status.textContent = announcement.textContent = "Draft saved";
      oldStatus.hidden = true;
      oldStatus.insertAdjacentElement("afterend", announcement);
      oldStatus.insertAdjacentElement("afterend", status);
    } else form.prepend(status, announcement);

    function reportOutcome(message) {
      status.textContent = message;
      // Avoid announcing routine autosaves between keystrokes.
      if (announcement.textContent !== message) announcement.textContent = message;
    }

    var savedText = editor.value;
    var timer;
    var saving;
    var leaving = false;
    var replaying = false;
    var clickedSubmitter;
    var cancelButton = form.querySelector && form.querySelector('button[name="do[cancel]"]');
    var cancelConfirmed = false;
    var cancelPrompt = null;
    if (cancelButton) {
      cancelButton.textContent = "Cancel editing";
      cancelButton.removeAttribute("aria-label");
      cancelButton.removeAttribute("aria-labelledby");
      cancelPrompt = discardPrompt(cancelButton,
        "Cancel editing and discard your unsaved draft? Any saved page will stay as it is.",
        "Keep editing", "Discard draft and cancel", function () {
          cancelConfirmed = true;
          try { cancelButton.click(); } finally { cancelConfirmed = false; }
        });
    }

    // This editor saves on change. Keep DokuWiki's normal locking and its server-side Save/Cancel cleanup.
    window.keepDraft = true;
    if (window.jQuery) window.jQuery(function () {
      if (window.dw_locktimer) window.dw_locktimer.draft = false;
    });

    function requestDraft(fields) {
      var request = new AbortController();
      var timeout = setTimeout(function () { request.abort(); }, 5000);
      return fetch(draftUrl, { method: "POST", body: fields, signal: request.signal })
        .finally(function () { clearTimeout(timeout); });
    }

    function formFields(names) {
      var fields = new URLSearchParams();
      for (var name of names) {
        var field = form.elements.namedItem(name);
        if (field) fields.set(name, field.value);
      }
      return fields;
    }

    function saveUntilCurrent() {
      clearTimeout(timer);
      if (saving) return saving;
      if (editor.value === savedText) return Promise.resolve(true);
      var text = editor.value;
      var fields = formFields(["id", "sectok", "prefix", "suffix", "date"]);
      fields.set("wikitext", text);
      status.textContent = "Saving draft…";
      saving = requestDraft(fields)
        .then(function (response) {
          if (!response.ok) throw new Error("Draft could not be saved");
          return response.json();
        })
        .then(function (result) {
          if (result.saved !== true) throw new Error("Draft could not be saved");
          hasDraft = true;
          savedText = text;
          if (editor.value === savedText) reportOutcome("Draft saved");
          return true;
        })
        .catch(function () {
          reportOutcome("Draft could not be saved. Keep this page open and choose Save to save the page, or copy your text first.");
          return false;
        })
        .finally(function () {
          saving = undefined;
        })
        .then(function (ok) { return ok && (editor.value === savedText || saveUntilCurrent()); });
      return saving;
    }

    function schedule() {
      clearTimeout(timer);
      if (leaving) return;
      if (editor.value !== savedText) {
        hasDraft = true;
        if (status.textContent === "Draft saved") status.textContent = "Saving draft…";
        timer = setTimeout(saveUntilCurrent, 300);
      } else if (!saving && status.textContent === "Saving draft…") {
        status.textContent = "Draft saved";
      }
    }

    function visualDraftReady(showFeedback, forSave) {
      // The visual editor may have an invalid field that cannot yet be written
      // to DokuWiki text. Never report such input as safely persisted.
      if (typeof window.archivewikiVisualDraftReady !== "function") return true;
      try { return window.archivewikiVisualDraftReady(showFeedback, forSave) === true; }
      catch (_) {
        reportOutcome("The visual editor could not prepare all your writing. Keep this page open and copy your text before leaving.");
        return false;
      }
    }

    async function saveBeforeLeaving() {
      do {
        if (!visualDraftReady(true) || !await saveUntilCurrent() || !visualDraftReady(true)) return false;
        var fields = formFields(["id", "sectok"]);
        fields.set("release", "1");
        // A fresh anonymous session needs the old editing lock released to recover the draft right away.
        try { await requestDraft(fields); } catch (_) {}
        // A keystroke may arrive while the release request is in flight,
        // including an invalid value excluded from the serialized wiki text.
        if (!visualDraftReady(true)) return false;
      } while (editor.value !== savedText);
      return true;
    }

    proceed = function (action) {
      if (leaving) { action(false); return; }
      leaving = true;
      saveBeforeLeaving().then(function (saved) {
        leaving = false;
        if (!saved) schedule();
        action(saved);
      });
    };

    editor.addEventListener("input", schedule);
    editor.addEventListener("change", schedule);
    var toolbar = document.getElementById("tool__bar");
    if (toolbar) toolbar.addEventListener("click", function () { setTimeout(schedule, 0); });

    function afterCheck(action) {
      proceed(function (saved) {
        if (!saved) return;
        replaying = true;
        try { action(); } finally { replaying = false; }
      });
    }

    document.addEventListener("click", function (event) {
      if (replaying || event.button !== 0 || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
      var button = event.target.closest && event.target.closest("button, input");
      if (button && button.type === "submit" && button.form) {
        clickedSubmitter = button;
        setTimeout(function () { if (clickedSubmitter === button) clickedSubmitter = undefined; }, 0);
      }
      var link = event.target.closest && event.target.closest("a[href]");
      if (!link || (link.target && link.target !== "_self") || link.hasAttribute("download") || link.getAttribute("href").startsWith("#")) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      afterCheck(function () { link.click(); });
    }, true);

    document.addEventListener("submit", function (event) {
      if (replaying) return;
      var submittedForm = event.target;
      var submitter = event.submitter || (clickedSubmitter && clickedSubmitter.form === submittedForm ? clickedSubmitter : null);
      var isSave = submittedForm === form && submitter && submitter.name === "do[save]";
      var isCancel = submittedForm === form && submitter && submitter.name === "do[cancel]";
      if (isCancel && cancelPrompt && !cancelConfirmed &&
          (!visualDraftReady(false) || hasDraft || saving || editor.value !== savedText)) {
        event.preventDefault();
        event.stopImmediatePropagation();
        cancelPrompt.show();
        return;
      }
      if (!isCancel && !visualDraftReady(true, isSave)) {
        event.preventDefault();
        event.stopImmediatePropagation();
        return;
      }
      if (!saving && editor.value === savedText) return;
      event.preventDefault();
      event.stopImmediatePropagation();

      function submit() {
        if (!isCancel && !visualDraftReady(true, isSave)) {
          schedule();
          return;
        }
        replaying = true;
        try {
          if (typeof submittedForm.requestSubmit === "function") {
            if (submitter) submittedForm.requestSubmit(submitter);
            else submittedForm.requestSubmit();
          } else if (submitter) {
            submitter.click();
          } else {
            var submitButton = document.createElement("button");
            submitButton.type = "submit";
            submitButton.hidden = true;
            submittedForm.appendChild(submitButton);
            try { submitButton.click(); } finally { submitButton.remove(); }
          }
        } finally { replaying = false; }
      }

      // Save and Cancel already handle drafts on the server. Avoid recreating one after those actions.
      if (isSave || isCancel) {
        if (leaving) return;
        leaving = true;
        clearTimeout(timer);
        Promise.resolve(saving).then(function () {
          leaving = false;
          submit();
        });
      } else {
        afterCheck(submit);
      }
    }, true);
  }

  function showDrafts() {
    var page = document.querySelector("#dokuwiki__content .page");
    if (!page) return;
    var section, heading, status, retry;
    var loading = false;

    function ensureSection() {
      if (section) return;
      section = document.createElement("section");
      heading = document.createElement("h2");
      heading.textContent = "Resume a draft";
      heading.id = "archivewiki-resume-draft";
      heading.tabIndex = -1;
      section.setAttribute("aria-labelledby", heading.id);
      status = document.createElement("p");
      status.id = "archivewiki-draft-list-status";
      status.setAttribute("role", "status");
      status.setAttribute("aria-atomic", "true");
      retry = document.createElement("button");
      retry.type = "button";
      retry.textContent = "Try loading drafts again";
      retry.setAttribute("aria-describedby", status.id);
      retry.addEventListener("click", function () { loadDrafts(true); });
      section.append(heading, status, retry);
      var firstHeading = page.querySelector("h1");
      if (firstHeading) firstHeading.insertAdjacentElement("afterend", section);
      else page.prepend(section);
    }

    function renderDrafts(details, focus) {
      var drafts = details.drafts;
      if (!drafts.length) {
        // Do not clutter the normal Home page when there are no drafts. After
        // an explicit retry, preserve context and report the empty result.
        if (section) {
          section.replaceChildren(heading, status);
          status.textContent = "No drafts are waiting to be resumed.";
          if (focus) heading.focus();
        }
        return;
      }
      ensureSection();
      status.textContent = "";
      var guidance = document.createElement("p");
      guidance.textContent = "Continue a draft to return to your writing. Review options lets you compare it with the saved page or delete it after confirmation.";
      var list = document.createElement("ol");
      list.setAttribute("role", "list");
      var timeFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });
      for (var [index, draft] of drafts.entries()) {
        var item = document.createElement("li");
        var title = document.createElement("h3");
        var titleText = draft.title.trim() || "Untitled draft";
        title.textContent = titleText;
        item.appendChild(title);
        if (Number.isFinite(draft.editedAt) && draft.editedAt > 0) {
          var editedAt = new Date(draft.editedAt * 1000);
          if (Number.isFinite(editedAt.getTime())) {
            var time = document.createElement("time");
            time.dateTime = editedAt.toISOString();
            time.textContent = timeFormat.format(editedAt);
            var savedAt = document.createElement("p");
            savedAt.append(document.createTextNode("Last saved "), time);
            item.appendChild(savedAt);
          }
        }
        if (draft.excerpt) {
          var excerpt = document.createElement("p");
          excerpt.textContent = draft.excerpt;
          item.appendChild(excerpt);
        }
        var form = document.createElement("form");
        form.method = "POST";
        form.action = "/doku.php";
        for (var [name, value] of Object.entries({
          id: draft.id, sectok: details.sectok, aw_continue_draft: "1",
        })) {
          var field = document.createElement("input");
          field.type = "hidden";
          field.name = name;
          field.value = value;
          form.appendChild(field);
        }
        // Unique visible numbering makes repeated actions selectable by voice;
        // the accessible name starts with that exact label and adds context.
        var number = drafts.length > 1 ? " " + (index + 1) : "";
        var resume = document.createElement("button");
        resume.type = "submit";
        resume.textContent = "Continue draft" + number;
        resume.setAttribute("aria-label", resume.textContent + ": " + titleText);
        var compare = document.createElement("a");
        compare.href = "/doku.php?" + new URLSearchParams({ id: draft.id, do: "draft" });
        compare.textContent = "Review options for draft" + number;
        compare.setAttribute("aria-label", compare.textContent + ": " + titleText);
        form.append(resume, document.createTextNode(" "), compare);
        item.appendChild(form);
        list.appendChild(item);
      }
      section.replaceChildren(heading, guidance, list);
      if (focus) heading.focus();
    }

    async function loadDrafts(focus) {
      if (loading) return;
      loading = true;
      if (focus) {
        retry.setAttribute("aria-disabled", "true");
        status.textContent = "Checking for drafts…";
      }
      var request = new AbortController();
      var timeout = setTimeout(function () { request.abort(); }, 8000);
      try {
        var response = await fetch(draftUrl + "?details=1", { signal: request.signal });
        if (!response.ok) throw new Error("Draft list unavailable");
        var details = await response.json();
        if (!Array.isArray(details?.drafts) || typeof details.sectok !== "string" ||
            details.drafts.some(function (draft) { return typeof draft?.id !== "string" || !draft.id || typeof draft.title !== "string"; })) {
          throw new Error("Draft list unavailable");
        }
        renderDrafts(details, focus);
      } catch (_) {
        ensureSection();
        status.textContent = "Drafts could not be loaded. Try again; this check has not deleted any drafts.";
      } finally {
        clearTimeout(timeout);
        loading = false;
        retry?.removeAttribute("aria-disabled");
      }
    }
    loadDrafts(false);
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", initialize, { once: true });
  else initialize();
})();
