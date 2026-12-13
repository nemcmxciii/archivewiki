(function (origin) {
  let render;
  let queued;
  window.archivewikiRenderFileActivity = (...update) => {
    if (render) render(...update);
    else queued = update;
  };

  function install() {
    if (location.origin !== origin && !document.body.classList.contains("aw-dos-startup")) return;
    const host = document.createElement("div");
    host.id = "archivewiki-file-activity";
    host.style.cssText = "position:fixed;inset-inline-end:.75rem;inset-block-end:.75rem;z-index:2147483646;max-inline-size:calc(100% - 1.5rem);";
    const root = host.attachShadow({ mode: "open" });
    root.innerHTML = `
      <style>
        .announcement {
          position: absolute;
          inline-size: 1px;
          block-size: 1px;
          clip-path: inset(50%);
          overflow: hidden;
          white-space: nowrap;
        }
        details {
          box-sizing: border-box;
          max-inline-size: min(28rem, 100%);
          margin: 0;
          border: 1px solid var(--aw-terminal-line, #58955c);
          color: var(--aw-terminal-text, #b2edac);
          background: var(--aw-terminal-surface, #17281b);
          font: .875rem/1.45 var(--aw-terminal-font, monospace);
          box-shadow: 0 2px 10px #0009;
        }
        summary {
          padding: .6rem .8rem;
          font-weight: bold;
          cursor: pointer;
        }
        ul {
          max-block-size: min(45vh, 23rem);
          overflow: auto;
          list-style: none;
          margin: 0;
          padding: 0;
        }
        li, .empty {
          border-block-start: 1px solid var(--aw-terminal-line, #58955c);
          padding: .55rem .8rem;
          overflow-wrap: anywhere;
        }
        p { margin: 0; }
        li[data-failed] p { color: var(--aw-terminal-error, #f1c08e); }
        button {
          margin: .4rem .4rem 0 0;
          min-block-size: 2.25rem;
          padding: .3rem .45rem;
          border: 1px solid var(--aw-terminal-line, #58955c);
          border-radius: 0;
          background: var(--aw-terminal-field, #0d1810);
          color: inherit;
          font: inherit;
          cursor: pointer;
        }
        :is(summary, button):focus-visible {
          outline: 2px solid var(--aw-terminal-focus, #cef7c8);
          outline-offset: -2px;
        }
        @media print { :host { display: none; } }
      </style>
      <div class="announcement" role="status" aria-atomic="true"></div>
      <details hidden>
        <summary>File activity</summary>
        <ul role="list" aria-label="File operations" hidden></ul>
        <p class="empty" hidden>No file activity.</p>
      </details>`;
    const panel = root.querySelector("details");
    const summary = root.querySelector("summary");
    const list = root.querySelector("ul");
    const empty = root.querySelector(".empty");
    const live = root.querySelector("[role=status]");
    const rows = new Map();
    const suspended = new Set();
    let previousFocus;
    const post = message => window.ipc?.postMessage(message);
    function button(text, command, descriptionId) {
      const action = document.createElement("button");
      action.type = "button";
      action.textContent = text;
      action.setAttribute("aria-describedby", descriptionId);
      action.addEventListener("click", () => post(command));
      return action;
    }
    render = (activities, announcement, restoring) => {
      const ids = new Set(activities.map(activity => activity.id));
      const focused = root.activeElement;
      let removedFocusIndex = -1;
      const previousRows = Array.from(list.children);
      for (const [id, item] of rows) {
        if (ids.has(id)) continue;
        if (item.row.contains(focused)) removedFocusIndex = previousRows.indexOf(item.row);
        item.row.remove();
        rows.delete(id);
      }
      for (let index = 0; index < activities.length; index++) {
        const activity = activities[index];
        let item = rows.get(activity.id);
        if (!item) {
          const row = document.createElement("li");
          row.dataset.activityId = activity.id;
          const message = document.createElement("p");
          message.id = `file-activity-message-${activity.id}`;
          // Keep the visible and spoken names unique, even for identical operations.
          const reveal = button(`Show in Finder (item ${activity.id})`, `file-activity:reveal:${activity.id}`, message.id);
          const dismiss = button(`Dismiss (item ${activity.id})`, `file-activity:dismiss:${activity.id}`, message.id);
          row.append(message, reveal, dismiss);
          item = { row, message, reveal, dismiss };
          rows.set(activity.id, item);
          list.insertBefore(row, list.children[index] ?? null);
        }
        const message = `Item ${activity.id}: ${activity.message}`;
        if (item.message.textContent !== message) item.message.textContent = message;
        item.row.toggleAttribute("data-failed", activity.failed);
        item.dismiss.hidden = activity.active;
        item.reveal.hidden = !activity.can_reveal;
        if (focused === item.reveal && item.reveal.hidden) {
          (item.dismiss.hidden ? summary : item.dismiss).focus();
        } else if (focused === item.dismiss && item.dismiss.hidden) {
          (item.reveal.hidden ? summary : item.reveal).focus();
        }
      }
      if (panel.hidden && activities.length) {
        panel.hidden = false;
        panel.open = true;
      }
      list.hidden = activities.length === 0;
      empty.hidden = activities.length !== 0;
      if (removedFocusIndex >= 0) {
        // Focus the equivalent nearby action after dismissal, or the summary if
        // no completed operation remains. Don't send users back to the page top.
        const remaining = activities.map(activity => rows.get(activity.id));
        const start = Math.min(removedFocusIndex, remaining.length - 1);
        const candidates = start < 0 ? [] : [
          ...remaining.slice(start),
          ...remaining.slice(0, start).reverse()
        ];
        const next = candidates.find(item => !item.dismiss.hidden);
        (next ? next.dismiss : summary).focus();
      }
      if (restoring) {
        const active = document.activeElement;
        if (active && active !== document.body && active !== host && !suspended.size) {
          previousFocus = active;
          panel.open = true;
          summary.focus({ preventScroll: true });
        }
        for (const element of document.body.children) {
          if (element === host || element.inert) continue;
          element.inert = true;
          suspended.add(element);
        }
        if (document.activeElement === document.body) summary.focus({ preventScroll: true });
      } else {
        for (const element of suspended) element.inert = false;
        suspended.clear();
        if (previousFocus?.isConnected && root.activeElement === summary) previousFocus.focus({ preventScroll: true });
        previousFocus = null;
      }
      if (announcement) live.textContent = announcement;
    };
    document.body.append(host);
    function avoidCoveringFocus(event) {
      if (panel.hidden || !panel.open || event.target === host || !event.target?.getBoundingClientRect) return;
      const target = event.target.getBoundingClientRect();
      const overlay = panel.getBoundingClientRect();
      if (target.width > 0 && target.height > 0 &&
          target.left < overlay.right && target.right > overlay.left &&
          target.top < overlay.bottom && target.bottom > overlay.top) {
        panel.open = false;
      }
    }
    document.addEventListener("focusin", avoidCoveringFocus);
    if (queued) render(...queued);
    post("file-activity:ready");
    window.addEventListener("pageshow", event => {
      if (event.persisted) post("file-activity:ready");
    });
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", install, { once: true });
  else install();
})
