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

  function prepareDraftRecovery() {
    var form = document.getElementById("dw__editform");
    if (!form || !form.querySelector('button[name="do[recover]"]')) return;
    // Let readers encounter the recovery heading and comparison before the form actions.
    for (var button of form.querySelectorAll('button[name="do[recover]"], button[name="do[draftdel]"], button[name="do[show]"]')) {
      button.removeAttribute("tabindex");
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
        if (status.textContent === "Draft saved") status.textContent = "Saving draft…";
        timer = setTimeout(saveUntilCurrent, 300);
      } else if (!saving && status.textContent === "Saving draft…") {
        status.textContent = "Draft saved";
      }
    }

    async function saveBeforeLeaving() {
      do {
        if (!await saveUntilCurrent()) return false;
        var fields = formFields(["id", "sectok"]);
        fields.set("release", "1");
        // A fresh anonymous session needs the old editing lock released to recover the draft right away.
        try { await requestDraft(fields); } catch (_) {}
        // A keystroke may arrive while the release request is in flight.
      } while (editor.value !== savedText);
      return true;
    }

    proceed = function (action) {
      if (leaving) { action(false); return; }
      leaving = true;
      saveBeforeLeaving().then(function (saved) {
        leaving = false;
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
      if (replaying || (!saving && editor.value === savedText)) return;
      var submittedForm = event.target;
      var submitter = event.submitter || (clickedSubmitter && clickedSubmitter.form === submittedForm ? clickedSubmitter : null);
      var isSave = submittedForm === form && submitter && submitter.name === "do[save]";
      var isCancel = submittedForm === form && submitter && submitter.name === "do[cancel]";
      event.preventDefault();
      event.stopImmediatePropagation();

      function submit() {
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
    fetch(draftUrl + "?details=1").then(function (response) {
      if (response.ok) return response.json();
    }).then(function (details) {
      if (!Array.isArray(details?.drafts) || !details.drafts.length) return;
      var section = document.createElement("section");
      var heading = document.createElement("h2");
      heading.textContent = "Resume a draft";
      heading.id = "archivewiki-resume-draft";
      section.setAttribute("aria-labelledby", heading.id);
      section.appendChild(heading);
      var list = document.createElement("ul");
      var timeFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });
      for (var draft of details.drafts) {
        var item = document.createElement("li");
        var title = document.createElement("strong");
        title.textContent = draft.title;
        item.appendChild(title);
        if (draft.editedAt > 0) {
          var time = document.createElement("time");
          var editedAt = new Date(draft.editedAt * 1000);
          time.dateTime = editedAt.toISOString();
          time.textContent = timeFormat.format(editedAt);
          item.append(document.createTextNode(" · Last saved "), time);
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
        var resume = document.createElement("button");
        resume.type = "submit";
        resume.textContent = "Continue draft";
        resume.setAttribute("aria-label", "Continue draft for " + draft.title);
        var compare = document.createElement("a");
        compare.href = "/doku.php?" + new URLSearchParams({ id: draft.id, do: "draft" });
        compare.textContent = "Compare or discard";
        compare.setAttribute("aria-label", "Compare or discard " + draft.title);
        form.append(resume, document.createTextNode(" "), compare);
        item.appendChild(form);
        list.appendChild(item);
      }
      section.appendChild(list);
      var firstHeading = page.querySelector("h1");
      if (firstHeading) firstHeading.insertAdjacentElement("afterend", section);
      else page.prepend(section);
    }).catch(function () {});
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", initialize, { once: true });
  else initialize();
})();
