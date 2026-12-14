#[cfg(not(target_os = "macos"))]
compile_error!("ArchiveWiki targets macOS only.");

mod snapshot;
mod preservation;
mod starter;
mod deuterocanon;
mod archive;
mod file_activity;

use anyhow::{anyhow, bail, Context, Result};
use archive::{extract_archive, inspect_archive, install_staged_restore, validate_backup_zip};
use file_activity::{filename, FileActivities};
use muda::{
    accelerator::{Accelerator, Code, Modifiers},
    CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
};
use objc2::{runtime::NSObjectProtocol, ClassType, MainThreadOnly};
use objc2_app_kit::NSApplication;
use objc2_web_kit::WKWebView;
use std::{
    cell::RefCell,
    ffi::CString,
    fs,
    net::{SocketAddr, TcpListener, TcpStream},
    os::unix::{ffi::OsStrExt, fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt}, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    rc::Rc,
    sync::Mutex,
    thread,
    time::{Duration, Instant, SystemTime},
};
use tao::{
    dpi::LogicalSize,
    event::{Event, StartCause, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::WindowBuilder,
};
use std::sync::atomic::{AtomicBool, Ordering};
use global_hotkey::{
    hotkey::{Code as HkCode, HotKey, Modifiers as HkMods},
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
};
use std::sync::Arc;

static WIKI_IO_LOCK: Mutex<()> = Mutex::new(());
use wry::{NewWindowResponse, WebView, WebViewBuilder, WebViewExtMacOS};

/// True while the app is locked (window hidden, waiting for the user to authenticate).
static LOCKED: AtomicBool = AtomicBool::new(false);

const APP_NAME: &str = "ArchiveWiki";
/// Fixed preferred port keeps the webview origin (cookies, localStorage) stable across launches.
const PREFERRED_PORT: u16 = 47631;
const ROUTER_PHP: &str = include_str!("router.php");
const OFFLINE_DEFAULTS: &str = include_str!("local.php.seed");

// Wiki branding (replaces DokuWiki's own header logo / favicon). Installed once, never overwrites your own files.
const LOGO_PNG: &[u8] = include_bytes!("../assets/branding/logo.png");
const FAVICON_ICO: &[u8] = include_bytes!("../assets/branding/favicon.ico");
const TOUCH_ICON_PNG: &[u8] = include_bytes!("../assets/branding/apple-touch-icon.png");
// logo.png is a wide DOS-style mark and bitmap wordmark. DokuWiki draws it at 64px high, keeping its title
// text only for screen readers.
const BRANDING_VERSION: u32 = 25;
const LOGO_DARK_PNG: &[u8] = include_bytes!("../assets/branding/logo_dark.png");
const PREVIOUS_LOGO_SHA256: &[&str] = &[
    "0018e3aeef489f5bae0c499ea872c7a448c0988f9e5d66c1a26dadbdb1cf8f10",
    "ff4eb460c0590fb2173e31385e1c8097bda18b73e3bdd230336fea58c3ec80f2",
    "93371ae6904d2e39f0ad2fce4de8423357c76d9c5ca78fbdc43b8a38207c008c",
    // ArchiveWiki's earlier compass-and-book logo, still present in some existing wikis.
    "5730083132450efd4b9102aaa71301febe61027a7c6c9ea468d9ce31780e7679",
];
const PREVIOUS_DARK_LOGO_SHA256: &[&str] = &[
    "8ef8d6adf76fd33325c04851050cdbd65cf6b00ec3c390acff1d85e73499ae82",
    "26ac9cf53e000f64d83e198c23247345a914777f5d49265cc4fb9aed273c533d",
    "5c6dc1667df88962e86902d0f794a685b94f3d44a0d3117d80a7e20b8b8e809e",
];
const PREVIOUS_FAVICON_SHA256: &[&str] = &[
    "414653248f6af6c683196f7217572493e986e8c75f4662a6a8627fa4acd32501",
    "f884732993774d6efde4ebcab8c8abd5421324de97dffb98d1d860a345fcfd9f",
    "28b753903631319e446f505e53fda59bc4a4a609f46133fb55943465a2a67acd",
];
const PREVIOUS_TOUCH_ICON_SHA256: &[&str] = &[
    "f598916804dea3beff5585be31af3da1e5bb2fb3e58ca32c68856083b58270cb",
    "2791f63a6357a211c8be8415aa6d0e0a3c7ce34a334b8b2a8e37fe0d41a38ed8",
    "21c8586cbd8b658481730b91ccb4b6ce9e4680f4b2bfd15abaa0997f1adf6eb6",
];
const TERMINAL_PALETTE_CSS: &str = include_str!("terminal-palette.css");
const THEME_CSS: &str = concat!(include_str!("terminal-palette.css"), include_str!("theme.css"));
const GUIDED_SETUP: &str = include_str!("setup.js");
// Exact shipped styles are retained for migration so customized rules can stay in userstyle.css.
const LEGACY_THEME_CSS: &str = include_str!("theme-legacy.css");
const THEME_SNAPSHOT_SEPARATOR: &str = "/* ArchiveWiki migration snapshot separator */\n";
const SETUP_CSS: &str = r#"
@media screen {
  html, body {
    background: var(--aw-terminal-background);
    color: var(--aw-terminal-text);
    font-family: var(--aw-terminal-font);
  }
  body { overflow-wrap: anywhere; }
  input, select, textarea, button {
    max-width: 100%;
    border: 1px solid var(--aw-terminal-line);
    border-radius: 0;
    color: var(--aw-terminal-text);
    background: var(--aw-terminal-field);
    font: inherit;
    accent-color: var(--aw-terminal-accent);
  }
  input:focus-visible, select:focus-visible, textarea:focus-visible, button:focus-visible {
    outline: 2px solid var(--aw-terminal-focus);
    outline-offset: 2px;
  }
  fieldset { min-width: 0; border: 1px solid var(--aw-terminal-line); }
  a, code { color: var(--aw-terminal-link); }
  .error, .err { color: var(--aw-terminal-error) !important; }
}
@media screen and (max-width: 48rem) {
  body > div[style*="float"], body > h1 {
    box-sizing: border-box;
    float: none !important;
    width: 100% !important;
  }
  body > div[style*="float"] a { max-width: 100%; }
}
"#;
const LEGACY_THEME_CSS_V3: &str = r#"/* ArchiveWiki theme v3: system font, and dark mode that follows macOS (or View > Appearance) */
body, #dokuwiki__site, input, button, select, textarea {
  font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Helvetica Neue", Helvetica, Arial, sans-serif;
}

@media screen and (prefers-color-scheme: dark) {
  html:not([data-aw-theme="light"]) { background: #fff; filter: invert(.92) hue-rotate(180deg); }
  html:not([data-aw-theme="light"]) img,
  html:not([data-aw-theme="light"]) video,
  html:not([data-aw-theme="light"]) canvas,
  html:not([data-aw-theme="light"]) iframe { filter: invert(1) hue-rotate(180deg); }
  html:not([data-aw-theme="light"]) #dokuwiki__header .logo img { content: url("/lib/exe/fetch.php?media=wiki:logo_dark.png"); }
}
@media screen {
  html[data-aw-theme="dark"] { background: #fff; filter: invert(.92) hue-rotate(180deg); }
  html[data-aw-theme="dark"] img,
  html[data-aw-theme="dark"] video,
  html[data-aw-theme="dark"] canvas,
  html[data-aw-theme="dark"] iframe { filter: invert(1) hue-rotate(180deg); }
  html[data-aw-theme="dark"] #dokuwiki__header .logo img { content: url("/lib/exe/fetch.php?media=wiki:logo_dark.png"); }
}
"#;
const BRANDING_CSS: &str = "\n/* ArchiveWiki branding v2: the logo image includes the wordmark */\n#dokuwiki__header .logo img { height: 64px; width: auto; }\n#dokuwiki__header .logo span { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }\n";
const TERMINAL_BRANDING_CSS: &str = "\n/* ArchiveWiki branding v2: the logo image includes the wordmark */\n#dokuwiki__header .logo span { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }\n";
const APP_UI_SCRIPT: &str = concat!(r##"
(function () {
  function installToolbar() {
    if (!document.body || document.getElementById("archivewiki-navigation-toolbar")) return;

    var host = document.createElement("div");
    host.id = "archivewiki-navigation-toolbar";
    host.setAttribute("role", "group");
    host.setAttribute("aria-label", "ArchiveWiki navigation");
    host.style.cssText = "position:sticky;top:0;z-index:2147483647;display:block;width:100%;";
    var shadow = host.attachShadow({ mode: "open" });
    shadow.innerHTML = `
      <style>
        :host { display: block; }
        .toolbar {
          position: relative;
          box-sizing: border-box;
          display: flex;
          flex-wrap: wrap;
          align-items: center;
          gap: 4px;
          min-height: 44px;
          padding: 4px 10px;
          color: var(--aw-terminal-text, #b2edac);
          background: var(--aw-terminal-background, #101b13);
          border-bottom: 1px solid var(--aw-terminal-line, #58955c);
          font: 13px var(--aw-terminal-font, monospace);
        }
        button {
          display: inline-flex;
          align-items: center;
          gap: 5px;
          min-height: 34px;
          padding: 4px 8px;
          border: 1px solid transparent;
          border-radius: 0;
          color: inherit;
          background: transparent;
          font: inherit;
          cursor: pointer;
        }
        button:hover {
          background: var(--aw-terminal-accent, #b2edac);
          color: var(--aw-terminal-selection-text, #101b13);
        }
        button:focus-visible { outline: 2px solid var(--aw-terminal-focus, #cef7c8); }
        .skip-link {
          position: absolute;
          inset-block-start: 5px;
          inset-inline-start: 10px;
          z-index: 1;
          padding: 7px 10px;
          background: var(--aw-terminal-field, #0d1810);
          color: var(--aw-terminal-link, #c9f7bd);
          outline: 2px solid var(--aw-terminal-focus, #cef7c8);
          outline-offset: 2px;
        }
        .skip-link:not(:focus) {
          clip-path: inset(50%);
          width: 1px;
          height: 1px;
          overflow: hidden;
          padding: 0;
        }
        svg { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 1.8; }
        .spacer { flex: 1; }
        @media print { :host { display: none !important; } }
      </style>
      <div class="toolbar">
        <button type="button" aria-label="Back" title="Back">
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M7 3 2 8l5 5M2 8h12"/></svg>
          <span>Back</span>
        </button>
        <button type="button" aria-label="Forward" title="Forward">
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="m9 3 5 5-5 5m5-5H2"/></svg>
          <span>Forward</span>
        </button>
        <button type="button" aria-label="Refresh" title="Refresh">
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M13.5 5.5A5.5 5.5 0 0 0 3 4L1.5 5.5M1.5 2.5v3h3M2.5 10.5A5.5 5.5 0 0 0 13 12l1.5-1.5m0 3v-3h-3"/></svg>
          <span>Refresh</span>
        </button>
        <span class="spacer" aria-hidden="true"></span>
        <button type="button" title="Return to the Wiki Menu">
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2 2h5v5H2zM9 2h5v5H9zM2 9h5v5H2zM9 9h5v5H9z"/></svg>
          <span>Wiki Menu</span>
        </button>
      </div>`;

    var buttons = shadow.querySelectorAll("button");
    function leave(action) {
      if (window.archivewikiAfterDraftSaved) {
        window.archivewikiAfterDraftSaved(function (saved) { if (saved) action(); });
      } else {
        action();
      }
    }
    buttons[0].addEventListener("click", function () { leave(function () { history.back(); }); });
    buttons[1].addEventListener("click", function () { leave(function () { history.forward(); }); });
    buttons[2].addEventListener("click", function () { leave(function () { location.reload(); }); });
    buttons[3].addEventListener("click", function () { location.href = "archivewiki://startup/menu"; });
    var main = document.getElementById("dokuwiki__content");
    if (main) {
      var oldSkip = document.querySelector("#dokuwiki__header .skip a[href='#dokuwiki__content']");
      var skip = document.createElement("a");
      skip.className = "skip-link";
      skip.href = "#dokuwiki__content";
      skip.textContent = oldSkip ? oldSkip.textContent.trim() : "Skip to content";
      if (oldSkip) oldSkip.remove();
      if (!main.hasAttribute("tabindex")) main.tabIndex = -1;
      skip.addEventListener("click", function (event) {
        if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
        event.preventDefault();
        main.focus({ preventScroll: true });
        var top = window.scrollY + main.getBoundingClientRect().top - host.offsetHeight - 8;
        window.scrollTo(0, Math.max(0, top));
      });
      shadow.querySelector(".toolbar").prepend(skip);
    }
    document.body.insertBefore(host, document.body.firstChild);
    new ResizeObserver(function () {
      document.documentElement.style.setProperty("--aw-terminal-toolbar-height", host.offsetHeight + "px");
    }).observe(host);
  }

  var recentPagesKey = "archivewiki.recent-pages";
  var maxRecentPages = 8;

  function currentPageId() {
    var url = new URL(window.location.href);
    if (!url.pathname.endsWith("/doku.php")) return null;
    var action = url.searchParams.get("do");
    if (action && action !== "show") return null;
    return url.searchParams.get("id") || "start";
  }

  function readRecentPages() {
    try {
      var pages = JSON.parse(window.localStorage.getItem(recentPagesKey) || "[]");
      if (!Array.isArray(pages)) return [];
      return pages.filter(function (page) {
        return page && typeof page.id === "string" && page.id !== "start" &&
          typeof page.title === "string" && page.title.length > 0;
      }).slice(0, maxRecentPages).map(function (page) {
        if (page.id === "bible:start" && (page.title === "World English Bible" || page.title === "WEB Bible")) {
          return { id: page.id, title: "WEB Study Bible" };
        }
        return page;
      });
    } catch (_) {
      return [];
    }
  }

  function pageTitle(pageId) {
    var heading = document.querySelector("#dokuwiki__content .page h1, #dokuwiki__content h1");
    var title = heading && heading.textContent.trim();
    return title || pageId.split(":").map(function (part) {
      return part.replace(/_/g, " ");
    }).join(" / ");
  }

  function findHeading(page, title) {
    var headings = page.querySelectorAll("h1, h2, h3, h4");
    for (var i = 0; i < headings.length; i++) {
      if (headings[i].textContent.trim() === title) return headings[i];
    }
    return null;
  }

  function renderRecentPages(focusEmpty) {
    var content = document.querySelector("#dokuwiki__content");
    if (!content) return;
    var page = content.querySelector(".page") || content;
    Array.prototype.forEach.call(page.querySelectorAll("p"), function (paragraph) {
      if (paragraph.textContent.indexOf("This page does not show a list of recent page titles.") >= 0) {
        paragraph.remove();
      }
    });
    var heading = findHeading(page, "Continue where you left off") || findHeading(page, "Recent pages");
    if (!heading) {
      heading = document.createElement("h2");
      heading.textContent = "Recent pages";
      var before = findHeading(page, "Create or open a page") || findHeading(page, "Find or add a page");
      if (before && before.parentNode) {
        before.parentNode.insertBefore(heading, before);
      } else {
        page.appendChild(heading);
      }
    }

    var section = page.querySelector("#archivewiki-recent-pages");
    if (!section) {
      section = document.createElement("div");
      section.id = "archivewiki-recent-pages";
      heading.parentNode.insertBefore(section, heading.nextSibling);
    }
    while (section.firstChild) section.removeChild(section.firstChild);

    var pages = readRecentPages();
    if (!pages.length) {
      var empty = document.createElement("p");
      empty.appendChild(document.createTextNode("No recent pages yet. Start with "));
      function addActionLink(id, label) {
        var link = document.createElement("a");
        var query = new URLSearchParams();
        query.set("id", "archivewiki:" + id);
        link.href = "/doku.php?" + query.toString();
        link.textContent = label;
        empty.appendChild(link);
      }
      addActionLink("action_new_note", "a quick note");
      empty.appendChild(document.createTextNode(" or "));
      addActionLink("action_create_page", "create a page");
      empty.appendChild(document.createTextNode("."));
      section.appendChild(empty);
      if (focusEmpty) {
        empty.tabIndex = -1;
        empty.focus();
      }
      return;
    }

    var list = document.createElement("ul");
    pages.forEach(function (recent) {
      var item = document.createElement("li");
      var link = document.createElement("a");
      var query = new URLSearchParams();
      query.set("id", recent.id);
      link.href = "/doku.php?" + query.toString();
      link.textContent = recent.title;
      item.appendChild(link);
      list.appendChild(item);
    });
    section.appendChild(list);

    var clear = document.createElement("button");
    clear.type = "button";
    clear.textContent = "Clear recent pages";
    var status = document.createElement("p");
    status.setAttribute("role", "status");
    status.style.margin = "0";
    clear.addEventListener("click", function () {
      try {
        window.localStorage.removeItem(recentPagesKey);
        renderRecentPages(true);
      } catch (_) {
        status.textContent = "Recent pages could not be cleared. Please try again.";
      }
    });
    section.appendChild(clear);
    section.appendChild(status);
  }

  function installNewPageForm() {
    if (document.getElementById("archivewiki-new-page")) return;
    var content = document.querySelector("#dokuwiki__content .page");
    if (!content) return;
    var heading = findHeading(content, "Create or open a page") || findHeading(content, "Find or add a page");
    if (!heading || !heading.parentNode) return;

    var style = document.createElement("style");
    style.id = "archivewiki-new-page-style";
    style.textContent = `
      #archivewiki-new-page { margin: .8em 0 1.2em; }
      #archivewiki-new-page label { display: block; margin-bottom: .3em; font-weight: 600; }
      #archivewiki-new-page input { box-sizing: border-box; width: min(100%, 28rem); min-height: 2.5rem; padding: .45rem .6rem; font: inherit; }
      #archivewiki-new-page button { min-height: 2.4rem; margin-top: .6rem; padding: .4rem .8rem; cursor: pointer; }
      #archivewiki-new-page :focus-visible { outline: 2px solid var(--aw-terminal-focus, #cef7c8); outline-offset: 2px; }
    `;
    document.head.appendChild(style);

    var form = document.createElement("form");
    form.id = "archivewiki-new-page";
    form.noValidate = true;
    var label = document.createElement("label");
    label.htmlFor = "archivewiki-new-page-title";
    label.textContent = "Page title";
    var input = document.createElement("input");
    input.id = "archivewiki-new-page-title";
    input.type = "text";
    input.maxLength = 120;
    input.required = true;
    input.setAttribute("aria-describedby", "archivewiki-new-page-help archivewiki-new-page-status");
    var help = document.createElement("p");
    help.id = "archivewiki-new-page-help";
    help.textContent = "Try a title like Family trip. New pages use the title you enter; existing pages open without changes.";
    var button = document.createElement("button");
    button.type = "submit";
    button.textContent = "Create or open page";
    var status = document.createElement("p");
    status.id = "archivewiki-new-page-status";
    status.setAttribute("role", "status");
    status.setAttribute("aria-atomic", "true");
    form.appendChild(label);
    form.appendChild(input);
    form.appendChild(help);
    form.appendChild(button);
    form.appendChild(status);
    heading.parentNode.insertBefore(form, heading.nextSibling);

    function showTitleError(message) {
      status.textContent = message;
      input.setAttribute("aria-invalid", "true");
      input.focus();
    }

    var lookup = null;
    input.addEventListener("input", function () {
      lookup?.abort();
      lookup = null;
      button.removeAttribute("aria-disabled");
      input.removeAttribute("aria-invalid");
      status.textContent = "";
    });

    form.addEventListener("submit", async function (event) {
      event.preventDefault();
      if (lookup) return;
      var title = input.value.trim();
      if (!title) {
        showTitleError("Enter a page title.");
        return;
      }

      var request = new AbortController();
      lookup = request;
      // Keep the submit button focusable while the request is running.
      button.setAttribute("aria-disabled", "true");
      status.textContent = "Preparing the page…";
      var timeout = setTimeout(function () {
        if (lookup !== request) return;
        request.abort();
        lookup = null;
        button.removeAttribute("aria-disabled");
        status.textContent = "The title could not be checked. Please try again.";
      }, 8000);
      try {
        var response = await fetch("/_archivewiki/page-check", {
          method: "POST",
          credentials: "same-origin",
          headers: { "Content-Type": "application/x-www-form-urlencoded;charset=UTF-8" },
          body: new URLSearchParams({ title: title }),
          signal: request.signal
        });
        var result = await response.json();
        if (lookup !== request || input.value.trim() !== title) return;
        if (response.status === 422) {
          showTitleError("Use a page title that contains letters or numbers, such as Family trip.");
          return;
        }
        if (!response.ok) {
          throw new Error("The title could not be checked.");
        }
        if (typeof result.id !== "string" || !result.id) {
          showTitleError("Use a page title that contains letters or numbers, such as Family trip.");
          return;
        }
        if (typeof result.exists !== "boolean") throw new Error("The page could not be checked. Please try again.");

        var query = new URLSearchParams({ id: result.id });
        if (!result.exists) {
          query.set("do", "edit");
          // Scope the single-use title to this new-page navigation; an existing
          // page, draft, or namespace template must never be replaced by it.
          try {
            var token = String(Date.now()) + "-" + Math.random().toString(36).slice(2);
            window.sessionStorage.setItem("archivewiki.new-page-title", JSON.stringify({ id: result.id, title: title, token: token }));
            query.set("aw_title_seed", token);
          } catch (_) {}
        }
        window.location.assign("/doku.php?" + query.toString());
      } catch (_) {
        if (lookup === request && title === input.value.trim()) status.textContent = "The title could not be checked. Please try again.";
      } finally {
        clearTimeout(timeout);
        if (lookup === request) {
          lookup = null;
          button.removeAttribute("aria-disabled");
        }
      }
    });
  }

  var journalPromptCategories = {
    "Everyday life": [
      "What is one small moment from today worth remembering?",
      "What took more of your attention than you expected?",
      "What made today feel different from an ordinary day?"
    ],
    "People": [
      "Who did you spend time with today, and what stood out?",
      "What is something kind someone did for you recently?",
      "Who would you like to reconnect with?"
    ],
    "Memories": [
      "What place from your past can you picture clearly?",
      "What family tradition do you hope people remember?",
      "What is a story you have not written down yet?"
    ],
    "Gratitude": [
      "What are you glad you made time for today?",
      "What ordinary comfort did you appreciate today?",
      "What is something you appreciate about your home?"
    ],
    "Looking ahead": [
      "What is one thing you want to make time for tomorrow?",
      "What are you looking forward to this week?",
      "What would make a current challenge feel more manageable?"
    ]
  };
  var journalPromptsKey = "archivewiki.journal-prompts";
  var pendingJournalPromptKey = "archivewiki.pending-journal-prompt";

  function readCustomJournalPrompts() {
    try {
      var prompts = JSON.parse(window.localStorage.getItem(journalPromptsKey) || "[]");
      if (!Array.isArray(prompts)) return [];
      return prompts.filter(function (prompt) {
        return prompt && typeof prompt.category === "string" && prompt.category.trim() &&
          typeof prompt.text === "string" && prompt.text.trim() && prompt.text.length <= 180;
      }).slice(0, 100);
    } catch (_) {
      return [];
    }
  }

  function installJournalPromptPicker(page) {
    if (document.getElementById("archivewiki-journal-prompts")) return;
    var recentHeading = findHeading(page, "Recent entries");

    var section = document.createElement("section");
    section.id = "archivewiki-journal-prompts";
    section.setAttribute("aria-labelledby", "archivewiki-journal-prompts-title");
    var heading = document.createElement("h2");
    heading.id = "archivewiki-journal-prompts-title";
    heading.textContent = "Journal prompts";
    var description = document.createElement("p");
    description.textContent = "Add a prompt after any writing in today's entry. You can start writing right below it.";

    var picker = document.createElement("div");
    picker.className = "aw-dos-prompt-picker";
    var categoryField = document.createElement("div");
    categoryField.className = "aw-dos-prompt-field";
    var categoryLabel = document.createElement("label");
    categoryLabel.htmlFor = "archivewiki-journal-prompt-category";
    categoryLabel.textContent = "Category";
    var categorySelect = document.createElement("select");
    categorySelect.id = categoryLabel.htmlFor;
    var promptField = document.createElement("div");
    promptField.className = "aw-dos-prompt-field";
    var promptLabel = document.createElement("label");
    promptLabel.htmlFor = "archivewiki-journal-prompt";
    promptLabel.textContent = "Prompt";
    var promptSelect = document.createElement("select");
    promptSelect.id = promptLabel.htmlFor;
    var useButton = document.createElement("button");
    useButton.type = "button";
    useButton.textContent = "Use this prompt";
    var status = document.createElement("p");
    status.className = "aw-dos-prompt-status";
    status.setAttribute("role", "status");
    status.setAttribute("aria-live", "polite");

    var addForm = document.createElement("form");
    addForm.className = "aw-dos-prompt-add";
    var addHeading = document.createElement("h3");
    addHeading.textContent = "Add your own prompt";
    var addCategoryLabel = document.createElement("label");
    addCategoryLabel.htmlFor = "archivewiki-journal-prompt-new-category";
    addCategoryLabel.textContent = "Category";
    var addCategory = document.createElement("input");
    addCategory.id = addCategoryLabel.htmlFor;
    addCategory.type = "text";
    addCategory.maxLength = 40;
    addCategory.required = true;
    addCategory.placeholder = "e.g. Work or family";
    var addCategoryField = document.createElement("div");
    addCategoryField.className = "aw-dos-prompt-field";
    var addPromptLabel = document.createElement("label");
    addPromptLabel.htmlFor = "archivewiki-journal-prompt-new-text";
    addPromptLabel.textContent = "Short prompt";
    var addPrompt = document.createElement("textarea");
    addPrompt.id = addPromptLabel.htmlFor;
    addPrompt.maxLength = 180;
    addPrompt.required = true;
    addPrompt.rows = 2;
    addPrompt.placeholder = "Write a question you'd like to answer in a future entry.";
    var addPromptField = document.createElement("div");
    addPromptField.className = "aw-dos-prompt-field";
    var addButton = document.createElement("button");
    addButton.type = "submit";
    addButton.textContent = "Save prompt";

    categoryField.appendChild(categoryLabel);
    categoryField.appendChild(categorySelect);
    promptField.appendChild(promptLabel);
    promptField.appendChild(promptSelect);
    picker.appendChild(categoryField);
    picker.appendChild(promptField);
    picker.appendChild(useButton);
    picker.appendChild(status);
    addCategoryField.appendChild(addCategoryLabel);
    addCategoryField.appendChild(addCategory);
    addPromptField.appendChild(addPromptLabel);
    addPromptField.appendChild(addPrompt);
    addForm.appendChild(addHeading);
    addForm.appendChild(addCategoryField);
    addForm.appendChild(addPromptField);
    addForm.appendChild(addButton);
    section.appendChild(heading);
    section.appendChild(description);
    section.appendChild(picker);
    section.appendChild(addForm);
    if (recentHeading && recentHeading.parentNode) {
      recentHeading.parentNode.insertBefore(section, recentHeading);
    } else {
      var insertionTarget = page.querySelector(".wrap_aw-journal-actions") || page.querySelector("h1");
      if (insertionTarget && insertionTarget.parentNode) {
        insertionTarget.parentNode.insertBefore(section, insertionTarget.nextSibling);
      } else {
        page.appendChild(section);
      }
    }

    function allPrompts() {
      var prompts = [];
      Object.keys(journalPromptCategories).forEach(function (category) {
        journalPromptCategories[category].forEach(function (text) {
          prompts.push({ category: category, text: text });
        });
      });
      return prompts.concat(readCustomJournalPrompts());
    }

    function refreshPrompts(preferredCategory) {
      var prompts = allPrompts();
      var categories = [];
      prompts.forEach(function (prompt) {
        if (categories.indexOf(prompt.category) < 0) categories.push(prompt.category);
      });
      var selectedCategory = preferredCategory || categorySelect.value;
      while (categorySelect.firstChild) categorySelect.removeChild(categorySelect.firstChild);
      categories.forEach(function (category) {
        var option = document.createElement("option");
        option.value = category;
        option.textContent = category;
        categorySelect.appendChild(option);
      });
      if (categories.indexOf(selectedCategory) >= 0) categorySelect.value = selectedCategory;
      while (promptSelect.firstChild) promptSelect.removeChild(promptSelect.firstChild);
      prompts.filter(function (prompt) {
        return prompt.category === categorySelect.value;
      }).forEach(function (prompt) {
        var option = document.createElement("option");
        option.value = prompt.text;
        option.textContent = prompt.text;
        promptSelect.appendChild(option);
      });
      useButton.disabled = promptSelect.options.length === 0;
    }

    categorySelect.addEventListener("change", function () { refreshPrompts(); });
    useButton.addEventListener("click", function () {
      var prompt = promptSelect.value;
      if (!prompt) {
        status.textContent = "Choose a prompt first.";
        return;
      }
      try {
        var date = new Date();
        var pageId = "journal:" + date.getFullYear() + "-" +
          String(date.getMonth() + 1).padStart(2, "0") + "-" +
          String(date.getDate()).padStart(2, "0");
        window.sessionStorage.setItem(pendingJournalPromptKey, JSON.stringify({ pageId: pageId, text: prompt }));
        window.location.assign("/doku.php?" + new URLSearchParams({ id: pageId, do: "edit" }).toString());
      } catch (_) {
        status.textContent = "The prompt could not be opened. Check that site storage is available and try again.";
      }
    });

    addForm.addEventListener("submit", function (event) {
      event.preventDefault();
      var category = addCategory.value.trim();
      var text = addPrompt.value.trim();
      if (!category || category.length > 40 || !text || text.length > 180) {
        status.textContent = "Enter a category of 40 characters or fewer and a prompt of 180 characters or fewer.";
        return;
      }
      var prompts = readCustomJournalPrompts();
      if (prompts.length >= 100) {
        status.textContent = "Your personal prompt list has reached its 100-prompt limit.";
        return;
      }
      if (allPrompts().some(function (prompt) {
        return prompt.category.toLowerCase() === category.toLowerCase() &&
          prompt.text.toLowerCase() === text.toLowerCase();
      })) {
        status.textContent = "That prompt is already in this category.";
        return;
      }
      prompts.push({ category: category, text: text });
      try {
        window.localStorage.setItem(journalPromptsKey, JSON.stringify(prompts));
        addPrompt.value = "";
        refreshPrompts(category);
        status.textContent = "Prompt saved on this Mac for this wiki.";
      } catch (_) {
        status.textContent = "The prompt could not be saved. Check that site storage is available and try again.";
      }
    });
    refreshPrompts();
  }

  function applyPendingJournalPrompt() {
    var url = new URL(window.location.href);
    if (url.searchParams.get("do") !== "edit") return;
    var pageId = url.searchParams.get("id") || "";
    if (!/^journal:\d{4}-\d{2}-\d{2}$/.test(pageId)) return;
    var pending;
    try {
      pending = JSON.parse(window.sessionStorage.getItem(pendingJournalPromptKey) || "null");
    } catch (_) {
      return;
    }
    if (!pending || pending.pageId !== pageId || typeof pending.text !== "string") return;
    var editor = document.getElementById("wiki__text");
    if (!editor || editor.readOnly) return;
    try {
      window.sessionStorage.removeItem(pendingJournalPromptKey);
    } catch (_) {}
    var promptLine = "Prompt: " + pending.text;
    if (!editor.value.split("\n").includes(promptLine)) {
      var separator = "";
      if (editor.value && !editor.value.endsWith("\n\n")) {
        separator = editor.value.endsWith("\n") ? "\n" : "\n\n";
      }
      editor.value += separator + promptLine + "\n\n";
      editor.dispatchEvent(new Event("input", { bubbles: true }));
      editor.dispatchEvent(new Event("change", { bubbles: true }));
    }
    editor.focus();
    editor.setSelectionRange(editor.value.length, editor.value.length);
  }

  function initializeRecentPages() {
    var pageId = currentPageId();
    if (pageId === null) return;
    if (pageId === "start") {
      renderRecentPages();
      installNewPageForm();
      return;
    }
    if (pageId === "journal:start") {
      var journalPage = document.querySelector("#dokuwiki__content .page") || document.querySelector("#dokuwiki__content");
      if (journalPage) installJournalPromptPicker(journalPage);
    }

    var pages = readRecentPages().filter(function (page) { return page.id !== pageId; });
    pages.unshift({ id: pageId, title: pageTitle(pageId) });
    try {
      window.localStorage.setItem(recentPagesKey, JSON.stringify(pages.slice(0, maxRecentPages)));
    } catch (_) {}
  }

  function enableIndexKeys() {
    var index = document.querySelector("#dokuwiki__aside");
    if (!index) return;
    var heading = index.querySelector("h3.toggle");
    var content = index.querySelector("div.content");
    if (heading && content) {
      // Replace the legacy click-only heading before DokuWiki initializes its toggle.
      var toggle = document.createElement("button");
      toggle.type = "button";
      toggle.className = "aw-archive-index-toggle";
      toggle.textContent = "Archive index";
      content.id = "archivewiki-index-content";
      toggle.setAttribute("aria-controls", content.id);
      index.setAttribute("aria-label", "Archive index");
      heading.replaceWith(toggle);

      var narrow = window.matchMedia("(max-width: 800px)");
      var openOnNarrowScreen = false;
      function updateIndex() {
        var open = !narrow.matches || openOnNarrowScreen;
        if (!open && content.contains(document.activeElement)) toggle.focus();
        content.hidden = !open;
        toggle.setAttribute("aria-expanded", String(open));
      }
      toggle.addEventListener("click", function () {
        openOnNarrowScreen = !openOnNarrowScreen;
        updateIndex();
      });
      narrow.addEventListener("change", function () {
        if (narrow.matches && content.contains(document.activeElement)) openOnNarrowScreen = true;
        updateIndex();
      });
      updateIndex();
    }

    var pageId = (window.JSINFO && window.JSINFO.id) || currentPageId();
    var current = index.querySelector(".curid a");
    if (!current && pageId) {
      var wikiLinks = Array.from(index.querySelectorAll("a[data-wiki-id]"));
      current = wikiLinks.find(function (link) {
        return link.getAttribute("data-wiki-id") === pageId;
      });
      if (!current) {
        var section = null;
        var sectionDepth = 0;
        wikiLinks.forEach(function (link) {
          var linkId = link.getAttribute("data-wiki-id");
          if (!linkId.endsWith(":start")) return;
          var namespace = linkId.slice(0, -"start".length);
          if (namespace.length <= sectionDepth || !pageId.startsWith(namespace)) return;
          section = link;
          sectionDepth = namespace.length;
        });
        if (section) section.setAttribute("aria-current", "location");
      }
    }
    if (current) current.setAttribute("aria-current", "page");
    index.addEventListener("keydown", function (event) {
      if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
      var links = Array.prototype.filter.call(index.querySelectorAll("a[href]"), function (link) {
        return link.getClientRects().length !== 0;
      });
      var position = links.indexOf(event.target);
      if (position < 0) return;
      var target;
      switch (event.key) {
        case "ArrowUp": target = Math.max(position - 1, 0); break;
        case "ArrowDown": target = Math.min(position + 1, links.length - 1); break;
        case "Home": target = 0; break;
        case "End": target = links.length - 1; break;
        default: return;
      }
      event.preventDefault();
      links[target].focus();
    });
  }

  function enablePageContents() {
    var existing = document.getElementById("dw__toc");
    if (!existing || !existing.querySelector(":scope > h3.toggle")) return;
    var content = existing.querySelector(":scope > div");
    if (!content) return;
    var contents = document.createElement("details");
    contents.id = existing.id;
    contents.className = existing.className;
    var summary = document.createElement("summary");
    summary.textContent = "On this page";
    content.querySelectorAll("a[href^='#']").forEach(function (link) {
      var heading = document.getElementById(link.getAttribute("href").slice(1));
      if (!heading) return;
      if (!heading.hasAttribute("tabindex")) heading.tabIndex = -1;
      // Some embedded WebKit versions scroll to a fragment without moving keyboard focus.
      // Keep the normal link destination/history while making the next Tab follow the heading.
      link.addEventListener("click", function (event) {
        if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
        heading.focus({ preventScroll: true });
      });
    });
    contents.append(summary, content);
    existing.replaceWith(contents);
  }

  function labelSectionEdits() {
    var buttons = Array.from(document.querySelectorAll("#dokuwiki__content .secedit button[title]"));
    var labels = buttons.map(function (button) {
      var base = button.textContent.trim();
      var section = button.title.trim();
      return base && section && base !== section ? base + ": " + section : base;
    });
    buttons.forEach(function (button, index) {
      var label = labels[index];
      if (!label) return;
      // Include the visible action first; distinguish repeated section headings as well.
      if (labels.filter(function (other) { return other === label; }).length > 1) {
        label += " (" + (labels.slice(0, index + 1).filter(function (other) { return other === label; }).length) + ")";
      }
      button.setAttribute("aria-label", label);
    });
  }

  __ARCHIVEWIKI_SEARCH_UI__
  __ARCHIVEWIKI_NOTE_FILING_UI__

  function initializeAppUi() {
    if (document.body.classList.contains("aw-dos-startup")) return;
    if (window.location.pathname.endsWith("/install.php")) {
      var setupStyle = document.createElement("style");
      setupStyle.textContent = __ARCHIVEWIKI_SETUP_CSS__;
      document.head.appendChild(setupStyle);
    }
    __ARCHIVEWIKI_GUIDED_SETUP__
    installToolbar();
    if (!window.location.pathname.endsWith("/doku.php")) return;
    enableIndexKeys();
    enablePageContents();
    labelSectionEdits();
    labelArchiveSearch();
    if (typeof window.jQuery === "function") {
      // Run after DokuWiki has initialized the editor and its selection.
      window.jQuery(applyPendingJournalPrompt);
    } else {
      applyPendingJournalPrompt();
    }
    initializeRecentPages();
    var currentId = currentPageId();
    if (currentId) installNoteFiling(currentId);
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", initializeAppUi, { once: true });
  } else {
    initializeAppUi();
  }
})();
"##, include_str!("editor-ui.js"));
const SEARCH_ARCHIVE_SCRIPT: &str = "(function(){var e=document.getElementById('qsearch__in');if(e){e.focus();e.select();}else if(location.pathname.indexOf('install.php')<0){location.href='/doku.php?do=search';}})();";
const FOCUS_NEW_PAGE_SCRIPT: &str = "(function(){var e=document.getElementById('archivewiki-new-page-title');if(e){e.scrollIntoView({block:'center'});e.focus();}})();";
const STARTUP_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Welcome to ArchiveWiki</title>
<style>
  __TERMINAL_PALETTE__
  * { box-sizing: border-box; }
  html, body { margin: 0; min-height: 100%; }
  body.aw-dos-startup {
    min-height: 100vh;
    display: grid;
    place-items: center;
    padding: 1.25rem;
    background: var(--aw-terminal-background);
    color: var(--aw-terminal-text);
    font: 15px/1.5 var(--aw-terminal-font);
  }
  .aw-dos-window { width: min(100%, 48rem); border: 1px solid var(--aw-terminal-line); }
  .aw-dos-titlebar, .aw-dos-note {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: .25rem 1.25rem;
    padding: .55rem .9rem;
    background: var(--aw-terminal-surface);
  }
  .aw-dos-titlebar { border-bottom: 1px solid var(--aw-terminal-line); font-weight: bold; }
  .aw-dos-note { border-top: 1px solid var(--aw-terminal-line); }
  .aw-dos-panel { display: grid; grid-template-columns: minmax(14rem, 1fr) minmax(0, 1fr); }
  .aw-dos-menu { grid-area: 1 / 1; padding: .8rem; }
  .aw-dos-detail { grid-area: 1 / 2; border-left: 1px solid var(--aw-terminal-line); padding: 1rem; }
  .aw-dos-heading { margin: 0 0 .5rem; font-size: 1rem; }
  .aw-dos-detail p { margin: 0 0 .8rem; }
  .aw-dos-other-wikis { margin: .8rem .5rem .2rem; color: var(--aw-terminal-muted); }
  .aw-dos-help, .aw-dos-note { color: var(--aw-terminal-muted); }
  .aw-dos-note a { color: var(--aw-terminal-link); }
  .aw-dos-menu a {
    display: block;
    padding: .4rem .5rem;
    overflow-wrap: anywhere;
    color: inherit;
    text-decoration: none;
  }
  .aw-dos-menu a:hover { background: var(--aw-terminal-surface); }
  .aw-dos-menu a[data-selected] {
    background: var(--aw-terminal-accent);
    color: var(--aw-terminal-selection-text);
  }
  .aw-dos-menu a:focus-visible, .aw-dos-note a:focus-visible {
    outline: 2px solid var(--aw-terminal-focus);
    outline-offset: 2px;
  }
  @media (max-width: 35rem) {
    body.aw-dos-startup { padding: .65rem; }
    .aw-dos-panel { grid-template-columns: minmax(0, 1fr); }
    .aw-dos-detail { grid-area: 1 / 1; border-left: 0; border-bottom: 1px solid var(--aw-terminal-line); }
    .aw-dos-menu { grid-area: 2 / 1; }
    .aw-dos-titlebar, .aw-dos-note { padding-inline: .65rem; }
  }
</style>
</head>
<body class="aw-dos-startup">
<main class="aw-dos-window">
  <div class="aw-dos-titlebar"><span>ARCHIVEWIKI</span><span>STARTUP MENU</span></div>
  <div class="aw-dos-panel">
    <section class="aw-dos-detail" aria-labelledby="aw-startup-welcome">
      <h1 class="aw-dos-heading" id="aw-startup-welcome">Welcome to ArchiveWiki</h1>
      <p>__STARTUP_INTRO__</p>
      <p class="aw-dos-help" id="aw-startup-help" aria-hidden="true"></p>
    </section>
    <nav class="aw-dos-menu" aria-label="Wiki actions">
      <h2 class="aw-dos-heading">WIKI ACTIONS</h2>
      __STARTUP_ACTIONS__
    </nav>
  </div>
  <footer class="aw-dos-note">
    <span>Tab to actions &nbsp; ↑↓ Move &nbsp; Enter Open</span>
    <a href="archivewiki://startup/help">User Guide (Offline)</a>
    <a class="aw-dos-quit" href="archivewiki://startup/quit">Quit ArchiveWiki</a>
  </footer>
</main>
<script>
(function () {
  var startupToken = __STARTUP_TOKEN__;
  function ready() {
    if (window.ipc) window.ipc.postMessage("startup-ready:" + startupToken);
  }
  ready();
  window.addEventListener("pageshow", ready);
  var menu = document.querySelector(".aw-dos-menu");
  var links = Array.from(menu.querySelectorAll("a"));
  var help = document.getElementById("aw-startup-help");
  function select(link) {
    menu.querySelectorAll("[data-selected]").forEach(function (selected) {
      selected.removeAttribute("data-selected");
    });
    link.setAttribute("data-selected", "");
    help.textContent = document.getElementById(link.getAttribute("aria-describedby")).textContent;
  }
  var primary = menu.querySelector("[data-selected]");
  if (primary) select(primary);
  menu.addEventListener("focusin", function (event) {
    if (links.includes(event.target)) select(event.target);
  });
  document.addEventListener("keydown", function (event) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    var position = links.indexOf(event.target);
    if (position < 0) {
      if (event.target === document.body && primary &&
          (event.key === "ArrowDown" || event.key === "ArrowUp")) {
        event.preventDefault();
        primary.focus();
      }
      return;
    }
    var target;
    switch (event.key) {
      case "ArrowUp": target = Math.max(position - 1, 0); break;
      case "ArrowDown": target = Math.min(position + 1, links.length - 1); break;
      case "Home": target = 0; break;
      case "End": target = links.length - 1; break;
      default: return;
    }
    event.preventDefault();
    links[target].focus();
  });
})();
</script>
</body>
</html>"##;

fn escape_startup_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn append_startup_action(
    actions: &mut Vec<String>,
    action: &str,
    label: &str,
    help: &str,
    primary: bool,
) {
    let selection = if primary { " data-selected" } else { "" };
    let action = escape_startup_html(action);
    actions.push(format!(
        "<a{selection} href=\"archivewiki://startup/{action}\" aria-describedby=\"aw-startup-help-{action}\">{}</a><span id=\"aw-startup-help-{action}\" hidden>{}</span>",
        escape_startup_html(label),
        escape_startup_html(help),
    ));
}

fn startup_html(active: &WikiProfile, profiles: &[WikiProfile], return_to_page: bool, token: &str) -> String {
    let active_configured = active.wiki.join("conf/local.php").is_file();
    // The default profile is catalogued even before its files are initialized.
    // Only offer other profiles that actually have an engine to open.
    let mut others = profiles.iter().filter(|profile| {
        profile.id != active.id && profile.wiki.join("doku.php").is_file()
    }).collect::<Vec<_>>();
    others.sort_by_key(|profile| !profile.wiki.join("conf/local.php").is_file());
    let any_configured = active_configured || others.iter().any(|profile| profile.wiki.join("conf/local.php").is_file());
    let first_launch = !return_to_page && !any_configured && others.is_empty();
    let mut actions = Vec::new();
    let choose_configured_first = !return_to_page && !active_configured && any_configured;
    let intro = if return_to_page {
        append_startup_action(
            &mut actions,
            "continue",
            &format!("Return to {}", active.name),
            "Go back to the page you were using without switching wikis.",
            true,
        );
        "Return to your current page, or choose another wiki. Opening another wiki reopens ArchiveWiki; your current wiki is kept."
    } else if active_configured {
        append_startup_action(
            &mut actions,
            "continue",
            &format!("Continue with {}", active.name),
            "Open the home page of the wiki you last used.",
            true,
        );
        "Your wiki is ready. Continue with it or choose another."
    } else if choose_configured_first {
        "Choose a saved wiki, or finish setting up this one."
    } else if !first_launch {
        append_startup_action(
            &mut actions,
            "continue",
            &format!("Finish setting up {}", active.name),
            "Resume setup for this wiki.",
            !any_configured,
        );
        "Choose a saved wiki, or finish setting up this one."
    } else {
        append_startup_action(
            &mut actions,
            "create",
            "Create your first wiki",
            "Name your archive and choose its access settings.",
            true,
        );
        "Create a local wiki or import a backup to get started."
    };

    if !others.is_empty() {
        actions.push("<h3 class=\"aw-dos-heading aw-dos-other-wikis\">Other wikis</h3>".to_owned());
        for (index, profile) in others.iter().enumerate() {
            let configured = profile.wiki.join("conf/local.php").is_file();
            let label = if configured { format!("Open {}", profile.name) } else { format!("Finish setting up {}", profile.name) };
            append_startup_action(
                &mut actions,
                &format!("open/{}", profile.id),
                &label,
                if configured { "Reopen ArchiveWiki on this wiki." } else { "Reopen ArchiveWiki and continue this wiki's setup." },
                choose_configured_first && index == 0,
            );
        }
    }
    if choose_configured_first {
        append_startup_action(
            &mut actions,
            "continue",
            &format!("Finish setting up {}", active.name),
            "Resume setup for this wiki.",
            false,
        );
    }
    if !first_launch {
        append_startup_action(
            &mut actions,
            "create",
            "Create another wiki",
            "Start a separate wiki with its own pages and settings.",
            false,
        );
    }
    append_startup_action(
        &mut actions,
        "import",
        "Import a backup",
        "Add it as a new wiki without replacing your existing wikis.",
        false,
    );

    STARTUP_HTML
        .replace("__TERMINAL_PALETTE__", TERMINAL_PALETTE_CSS)
        .replace("__STARTUP_TOKEN__", &serde_json::Value::String(token.to_owned()).to_string())
        .replace("__STARTUP_INTRO__", &escape_startup_html(intro))
        .replace("__STARTUP_ACTIONS__", &actions.join("\n      "))
}

fn current_startup_html(support: &Path, profile_id: &str, return_to_page: bool, token: &str) -> Result<String> {
    let profiles = wiki_profiles(support)?;
    let active = profiles
        .iter()
        .find(|profile| profile.id == profile_id)
        .context("The open wiki could not be found in the profile list.")?;
    Ok(startup_html(active, &profiles, return_to_page, token))
}

fn open_startup_menu(webview: &wry::WebView, l: &Layout, startup_page: &AtomicBool, origin: &str, previous_page: &mut Option<String>, token: &str) -> Result<()> {
    // Remember only a trusted page in the current wiki. Reopening this menu from
    // itself must not overwrite the return destination with about:blank.
    let return_to = webview.url().ok().filter(|url| {
        app_path(origin, url).is_some_and(|path| matches!(path.split(['?', '#']).next(), Some("/doku.php" | "/install.php")))
    }).or_else(|| previous_page.clone());
    let html = current_startup_html(&l.support, &l.profile_id, return_to.is_some(), token)?;
    let was_startup_page = startup_page.swap(true, Ordering::SeqCst);
    if let Err(error) = webview.load_html(&html) {
        startup_page.store(was_startup_page, Ordering::SeqCst);
        return Err(error.into());
    }
    *previous_page = return_to;
    Ok(())
}

fn resolve_startup_profile(support: &Path, active_id: &str, selected_id: &str) -> Result<WikiProfile> {
    wiki_profiles(support)?.into_iter().find(|profile| {
        profile.id == selected_id && profile.id != active_id && profile.wiki.join("doku.php").is_file()
    }).context("That wiki is no longer available. Return to the Wiki Menu and choose again.")
}

const JOURNAL_BUTTONS_CSS: &str = r#"
/* ArchiveWiki journal action buttons */
.wrap_aw-journal-actions { display: flex; flex-wrap: wrap; gap: .7rem; margin: 1.2rem 0; }
.wrap_aw-journal-actions p { margin: 0; }
.wrap_aw-journal-actions a { display: inline-block; padding: .65rem 1rem; border: 1px solid #294a67; border-radius: .45rem; background: #365b7a; color: #fff !important; font-weight: 600; text-decoration: none !important; }
.wrap_aw-journal-actions a:hover { background: #294a67; }
.wrap_aw-journal-actions a:focus-visible { outline: 3px solid #82b8e5; outline-offset: 2px; }
"#;
const JOURNAL_BUTTON_CARDS_CSS: &str = r#"
/* ArchiveWiki action cards */
.wrap_aw-journal-actions, .wrap_aw-portfolio-actions { display: flex; flex-wrap: wrap; max-width: 700px; margin: 22px 0 26px; }
.wrap_aw-journal-actions .wrap_aw-journal-action, .wrap_aw-portfolio-actions .wrap_aw-portfolio-action { box-sizing: border-box; flex: 1 1 180px; min-width: 0; margin: 0 12px 12px 0; padding: 16px 18px; border: 1px solid #d7e0e8; border-left: 4px solid #547b9d; border-radius: 10px; background: #f6f8fa; transition: border-color .16s ease, background-color .16s ease; }
.wrap_aw-journal-actions .wrap_aw-journal-action p, .wrap_aw-portfolio-actions .wrap_aw-portfolio-action p { margin: 4px 0 0; color: #596b7b; font-size: .92em; }
.wrap_aw-journal-actions .wrap_aw-journal-action a, .wrap_aw-portfolio-actions .wrap_aw-portfolio-action a { display: block; padding: 0; border: 0; border-radius: 0; border-bottom: 0 !important; background: transparent; color: #294a67 !important; font-size: 1.08em; font-weight: 650; text-decoration: none !important; }
.wrap_aw-journal-actions .wrap_aw-journal-action a::after, .wrap_aw-portfolio-actions .wrap_aw-portfolio-action a::after { content: "  ›"; color: #547b9d; }
.wrap_aw-journal-actions .wrap_aw-journal-action:hover, .wrap_aw-portfolio-actions .wrap_aw-portfolio-action:hover { border-color: #9db3c6; border-left-color: #365b7a; background: #eef3f7; }
.wrap_aw-journal-actions .wrap_aw-journal-action a:focus-visible, .wrap_aw-portfolio-actions .wrap_aw-portfolio-action a:focus-visible { outline: 3px solid #82b8e5; outline-offset: 3px; }
@media (prefers-reduced-motion: reduce) { .wrap_aw-journal-actions .wrap_aw-journal-action, .wrap_aw-portfolio-actions .wrap_aw-portfolio-action { transition: none; } }
"#;
const HOME_ACTION_CARDS_CSS: &str = r#"
/* ArchiveWiki home action cards */
.wrap_aw-home-actions { display: flex; flex-wrap: wrap; gap: .75rem; max-width: 42rem; margin: 1.2rem 0 1.6rem; }
.wrap_aw-home-actions .wrap_aw-home-action { box-sizing: border-box; flex: 1 1 13rem; min-width: 0; padding: 1rem 1.1rem; border: 1px solid #d7e0e8; border-left: 4px solid #547b9d; border-radius: .65rem; background: #f6f8fa; transition: border-color .16s ease, background-color .16s ease; }
.wrap_aw-home-actions .wrap_aw-home-action p { margin: .25rem 0 0; color: #596b7b; font-size: .92em; }
.wrap_aw-home-actions .wrap_aw-home-action a { display: block; color: #294a67 !important; font-size: 1.08em; font-weight: 650; text-decoration: none !important; }
.wrap_aw-home-actions .wrap_aw-home-action a::after { content: "  ›"; color: #547b9d; }
.wrap_aw-home-actions .wrap_aw-home-action:hover { border-color: #9db3c6; border-left-color: #365b7a; background: #eef3f7; }
.wrap_aw-home-actions .wrap_aw-home-action a:focus-visible { outline: 3px solid #82b8e5; outline-offset: 3px; }
@media (prefers-reduced-motion: reduce) { .wrap_aw-home-actions .wrap_aw-home-action { transition: none; } }
"#;
// Version 5 briefly shipped this invalid nested min()/minmax() grid rule. Strip it before adding the compatible
// flex layout so an affected existing wiki can recover on its next launch.
const BROKEN_JOURNAL_BUTTON_CARDS_CSS: &str = r#"
/* ArchiveWiki journal action cards v2 */
.wrap_aw-journal-actions { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 15rem), 1fr)); gap: .85rem; max-width: 42rem; margin: 1.4rem 0 1.6rem; }
.wrap_aw-journal-actions .wrap_aw-journal-action { box-sizing: border-box; min-width: 0; padding: 1rem 1.1rem; border: 1px solid #d7e0e8; border-left: 4px solid #547b9d; border-radius: .65rem; background: #f6f8fa; transition: border-color .16s ease, background-color .16s ease, transform .16s ease; }
.wrap_aw-journal-actions .wrap_aw-journal-action p { margin: .25rem 0 0; color: #596b7b; font-size: .92em; }
.wrap_aw-journal-actions .wrap_aw-journal-action a { display: block; padding: 0; border: 0; border-radius: 0; background: transparent; color: #294a67 !important; font-size: 1.08em; font-weight: 650; text-decoration: none !important; }
.wrap_aw-journal-actions .wrap_aw-journal-action a::after { content: "  ›"; color: #547b9d; }
.wrap_aw-journal-actions .wrap_aw-journal-action:hover { border-color: #9db3c6; border-left-color: #365b7a; background: #eef3f7; transform: translateY(-1px); }
.wrap_aw-journal-actions .wrap_aw-journal-action a:focus-visible { outline: 3px solid #82b8e5; outline-offset: 3px; }
@media (prefers-reduced-motion: reduce) { .wrap_aw-journal-actions .wrap_aw-journal-action { transition: none; } }
"#;

fn previous_graphical_theme() -> &'static str {
    LEGACY_THEME_CSS.split(THEME_SNAPSHOT_SEPARATOR).next().unwrap_or("")
}

fn legacy_theme_css_v11() -> String {
    previous_graphical_theme()
        .replacen(
            "  html {\n    min-height: 100%;",
            "@media screen {\n  html {\n    min-height: 100%;",
            1,
        )
        .replacen(
            "  }\n\n@media (prefers-color-scheme: dark) {",
            "  }\n}\n\n@media screen and (prefers-color-scheme: dark) {",
            1,
        )
        .replacen(
            "  html[data-aw-theme=\"dark\"] {",
            "@media screen {\n  html[data-aw-theme=\"dark\"] {",
            1,
        )
        + "}\n"
}

fn legacy_theme_css_v12() -> String {
    let mut legacy = previous_graphical_theme().to_owned();
    legacy.push_str("}\n");
    legacy
}

fn update_theme_css(existing: &str) -> String {
    let v11_theme = legacy_theme_css_v11();
    let original_v11_theme = v11_theme.replace(
        "box-sizing: border-box;\n    width: 20em;\n    max-width: 100%;",
        "width: min(20em, 100%);",
    );
    let mut user_css = existing
        .replace(LEGACY_THEME_CSS_V3, "")
        .replace(&original_v11_theme, "")
        .replace(&v11_theme, "")
        .replace(&legacy_theme_css_v12(), "")
        .replace(BRANDING_CSS, TERMINAL_BRANDING_CSS)
        .replace(JOURNAL_BUTTONS_CSS, "")
        .replace(JOURNAL_BUTTON_CARDS_CSS, "")
        .replace(BROKEN_JOURNAL_BUTTON_CARDS_CSS, "")
        .replace(HOME_ACTION_CARDS_CSS, "")
        .replace(THEME_CSS, "");
    for shipped_theme in LEGACY_THEME_CSS.split(THEME_SNAPSHOT_SEPARATOR) {
        user_css = user_css.replace(shipped_theme, "");
    }
    format!("{THEME_CSS}\n{}", user_css.trim_start_matches('\n'))
}

fn theme_cache_seed_content(existing: &str, version: u32) -> String {
    let marker = format!("; ArchiveWiki theme cache revision {version}");
    if existing.lines().any(|line| line.trim() == marker) {
        return existing.to_owned();
    }

    let separator = if existing.is_empty() || existing.ends_with('\n') { "" } else { "\n" };
    format!("{existing}{separator}{marker}\n")
}

fn read_optional_theme_file(path: &Path) -> std::io::Result<String> {
    match fs::read_to_string(path) {
        Ok(css) => Ok(css),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(err) => Err(err),
    }
}

fn update_theme_cache_seed(wiki: &Path) -> std::io::Result<()> {
    let path = wiki.join("conf/tpl/dokuwiki/style.ini");
    fs::create_dir_all(wiki.join("conf/tpl/dokuwiki"))?;
    let existing = read_optional_theme_file(&path)?;
    let updated = theme_cache_seed_content(&existing, BRANDING_VERSION);
    if updated != existing {
        fs::write(path, updated)?;
    }
    Ok(())
}

// Starter structure, installed on first run; new pages are added and untouched built-in pages may be refreshed.
const STARTER_VERSION: u32 = 44;
const GENEALOGY_TEMPLATE_V36: &str = concat!(
    "====== @!!PAGE@ ======\n\n",
    "<person>\n",
    "name: @!!PAGE@\n",
    "sex: \x20\n",
    "born: \x20\n",
    "birthplace: \x20\n",
    "died: \x20\n",
    "deathplace: \x20\n",
    "father: \x20\n",
    "mother: \x20\n",
    "living: yes\n",
    "</person>\n\n",
    "===== Family and relationships =====\n\n",
    "Record spouses, children, siblings, and other family links here. The ancestor chart below follows parents.\n\n",
    "===== Life story =====\n\n",
    "===== Timeline =====\n\n",
    "===== Sources =====\n\n",
    "Add one source per entry. Include the record or publication, date, archive or URL, and any page or certificate number.\n\n",
    "===== Research notes =====\n\n",
    "===== Ancestor chart =====\n\n",
    "{{pedigree>@ID@}}\n",
);
const STARTER: &[(&str, &str)] = &[
    ("data/pages/start.txt", include_str!("starter/start.txt")),
    ("data/pages/sidebar.txt", include_str!("starter/sidebar.txt")),
    ("data/pages/journal/start.txt", include_str!("starter/journal_start.txt")),
    ("data/pages/journal/_template.txt", include_str!("starter/journal_template.txt")),
    ("data/pages/genealogy/start.txt", include_str!("starter/genealogy_start.txt")),
    ("data/pages/genealogy/_template.txt", include_str!("starter/genealogy_template.txt")),
    ("data/pages/genealogy/families/start.txt", include_str!("starter/genealogy_families_start.txt")),
    ("data/pages/portfolio/start.txt", include_str!("starter/portfolio_start.txt")),
    ("data/pages/portfolio/profile.txt", include_str!("starter/portfolio_profile.txt")),
    ("data/pages/portfolio/residential.txt", include_str!("starter/portfolio_residential.txt")),
    ("data/pages/portfolio/residential/entry_template.txt", include_str!("starter/portfolio_residential_entry_template.txt")),
    ("data/pages/portfolio/employment.txt", include_str!("starter/portfolio_employment.txt")),
    ("data/pages/portfolio/employment/entry_template.txt", include_str!("starter/portfolio_employment_entry_template.txt")),
    ("data/pages/portfolio/credentials.txt", include_str!("starter/portfolio_credentials.txt")),
    ("data/pages/portfolio/credentials/entry_template.txt", include_str!("starter/portfolio_credentials_entry_template.txt")),
    ("data/pages/reference/start.txt", include_str!("starter/reference_start.txt")),
    ("data/pages/bible/genesis/1.txt", include_str!("starter/bible/genesis/1.txt")),
    ("data/pages/bible/genesis/2.txt", include_str!("starter/bible/genesis/2.txt")),
    ("data/pages/bible/genesis/3.txt", include_str!("starter/bible/genesis/3.txt")),
    ("data/pages/bible/genesis/4.txt", include_str!("starter/bible/genesis/4.txt")),
    ("data/pages/bible/genesis/5.txt", include_str!("starter/bible/genesis/5.txt")),
    ("data/pages/bible/genesis/6.txt", include_str!("starter/bible/genesis/6.txt")),
    ("data/pages/bible/genesis/7.txt", include_str!("starter/bible/genesis/7.txt")),
    ("data/pages/bible/genesis/8.txt", include_str!("starter/bible/genesis/8.txt")),
    ("data/pages/bible/genesis/9.txt", include_str!("starter/bible/genesis/9.txt")),
    ("data/pages/bible/genesis/10.txt", include_str!("starter/bible/genesis/10.txt")),
    ("data/pages/bible/genesis/11.txt", include_str!("starter/bible/genesis/11.txt")),
    ("data/pages/bible/genesis/12.txt", include_str!("starter/bible/genesis/12.txt")),
    ("data/pages/bible/genesis/13.txt", include_str!("starter/bible/genesis/13.txt")),
    ("data/pages/bible/genesis/14.txt", include_str!("starter/bible/genesis/14.txt")),
    ("data/pages/bible/genesis/15.txt", include_str!("starter/bible/genesis/15.txt")),
    ("data/pages/bible/genesis/16.txt", include_str!("starter/bible/genesis/16.txt")),
    ("data/pages/bible/genesis/17.txt", include_str!("starter/bible/genesis/17.txt")),
    ("data/pages/bible/genesis/18.txt", include_str!("starter/bible/genesis/18.txt")),
    ("data/pages/bible/genesis/19.txt", include_str!("starter/bible/genesis/19.txt")),
    ("data/pages/bible/genesis/20.txt", include_str!("starter/bible/genesis/20.txt")),
    ("data/pages/bible/genesis/21.txt", include_str!("starter/bible/genesis/21.txt")),
    ("data/pages/bible/genesis/22.txt", include_str!("starter/bible/genesis/22.txt")),
    ("data/pages/bible/genesis/23.txt", include_str!("starter/bible/genesis/23.txt")),
    ("data/pages/bible/genesis/24.txt", include_str!("starter/bible/genesis/24.txt")),
    ("data/pages/bible/genesis/25.txt", include_str!("starter/bible/genesis/25.txt")),
    ("data/pages/bible/genesis/26.txt", include_str!("starter/bible/genesis/26.txt")),
    ("data/pages/bible/genesis/27.txt", include_str!("starter/bible/genesis/27.txt")),
    ("data/pages/bible/genesis/28.txt", include_str!("starter/bible/genesis/28.txt")),
    ("data/pages/bible/genesis/29.txt", include_str!("starter/bible/genesis/29.txt")),
    ("data/pages/bible/genesis/30.txt", include_str!("starter/bible/genesis/30.txt")),
    ("data/pages/bible/genesis/31.txt", include_str!("starter/bible/genesis/31.txt")),
    ("data/pages/bible/genesis/32.txt", include_str!("starter/bible/genesis/32.txt")),
    ("data/pages/bible/genesis/33.txt", include_str!("starter/bible/genesis/33.txt")),
    ("data/pages/bible/genesis/34.txt", include_str!("starter/bible/genesis/34.txt")),
    ("data/pages/bible/genesis/35.txt", include_str!("starter/bible/genesis/35.txt")),
    ("data/pages/bible/genesis/36.txt", include_str!("starter/bible/genesis/36.txt")),
    ("data/pages/bible/genesis/37.txt", include_str!("starter/bible/genesis/37.txt")),
    ("data/pages/bible/genesis/38.txt", include_str!("starter/bible/genesis/38.txt")),
    ("data/pages/bible/genesis/39.txt", include_str!("starter/bible/genesis/39.txt")),
    ("data/pages/bible/genesis/40.txt", include_str!("starter/bible/genesis/40.txt")),
    ("data/pages/bible/genesis/41.txt", include_str!("starter/bible/genesis/41.txt")),
    ("data/pages/bible/genesis/42.txt", include_str!("starter/bible/genesis/42.txt")),
    ("data/pages/bible/genesis/43.txt", include_str!("starter/bible/genesis/43.txt")),
    ("data/pages/bible/genesis/44.txt", include_str!("starter/bible/genesis/44.txt")),
    ("data/pages/bible/genesis/45.txt", include_str!("starter/bible/genesis/45.txt")),
    ("data/pages/bible/genesis/46.txt", include_str!("starter/bible/genesis/46.txt")),
    ("data/pages/bible/genesis/47.txt", include_str!("starter/bible/genesis/47.txt")),
    ("data/pages/bible/genesis/48.txt", include_str!("starter/bible/genesis/48.txt")),
    ("data/pages/bible/genesis/49.txt", include_str!("starter/bible/genesis/49.txt")),
    ("data/pages/bible/genesis/50.txt", include_str!("starter/bible/genesis/50.txt")),
    ("data/pages/bible/genesis/start.txt", include_str!("starter/bible/genesis/start.txt")),
    ("data/pages/bible/exodus/1.txt", include_str!("starter/bible/exodus/1.txt")),
    ("data/pages/bible/exodus/2.txt", include_str!("starter/bible/exodus/2.txt")),
    ("data/pages/bible/exodus/3.txt", include_str!("starter/bible/exodus/3.txt")),
    ("data/pages/bible/exodus/4.txt", include_str!("starter/bible/exodus/4.txt")),
    ("data/pages/bible/exodus/5.txt", include_str!("starter/bible/exodus/5.txt")),
    ("data/pages/bible/exodus/6.txt", include_str!("starter/bible/exodus/6.txt")),
    ("data/pages/bible/exodus/7.txt", include_str!("starter/bible/exodus/7.txt")),
    ("data/pages/bible/exodus/8.txt", include_str!("starter/bible/exodus/8.txt")),
    ("data/pages/bible/exodus/9.txt", include_str!("starter/bible/exodus/9.txt")),
    ("data/pages/bible/exodus/10.txt", include_str!("starter/bible/exodus/10.txt")),
    ("data/pages/bible/exodus/11.txt", include_str!("starter/bible/exodus/11.txt")),
    ("data/pages/bible/exodus/12.txt", include_str!("starter/bible/exodus/12.txt")),
    ("data/pages/bible/exodus/13.txt", include_str!("starter/bible/exodus/13.txt")),
    ("data/pages/bible/exodus/14.txt", include_str!("starter/bible/exodus/14.txt")),
    ("data/pages/bible/exodus/15.txt", include_str!("starter/bible/exodus/15.txt")),
    ("data/pages/bible/exodus/16.txt", include_str!("starter/bible/exodus/16.txt")),
    ("data/pages/bible/exodus/17.txt", include_str!("starter/bible/exodus/17.txt")),
    ("data/pages/bible/exodus/18.txt", include_str!("starter/bible/exodus/18.txt")),
    ("data/pages/bible/exodus/19.txt", include_str!("starter/bible/exodus/19.txt")),
    ("data/pages/bible/exodus/20.txt", include_str!("starter/bible/exodus/20.txt")),
    ("data/pages/bible/exodus/21.txt", include_str!("starter/bible/exodus/21.txt")),
    ("data/pages/bible/exodus/22.txt", include_str!("starter/bible/exodus/22.txt")),
    ("data/pages/bible/exodus/23.txt", include_str!("starter/bible/exodus/23.txt")),
    ("data/pages/bible/exodus/24.txt", include_str!("starter/bible/exodus/24.txt")),
    ("data/pages/bible/exodus/25.txt", include_str!("starter/bible/exodus/25.txt")),
    ("data/pages/bible/exodus/26.txt", include_str!("starter/bible/exodus/26.txt")),
    ("data/pages/bible/exodus/27.txt", include_str!("starter/bible/exodus/27.txt")),
    ("data/pages/bible/exodus/28.txt", include_str!("starter/bible/exodus/28.txt")),
    ("data/pages/bible/exodus/29.txt", include_str!("starter/bible/exodus/29.txt")),
    ("data/pages/bible/exodus/30.txt", include_str!("starter/bible/exodus/30.txt")),
    ("data/pages/bible/exodus/31.txt", include_str!("starter/bible/exodus/31.txt")),
    ("data/pages/bible/exodus/32.txt", include_str!("starter/bible/exodus/32.txt")),
    ("data/pages/bible/exodus/33.txt", include_str!("starter/bible/exodus/33.txt")),
    ("data/pages/bible/exodus/34.txt", include_str!("starter/bible/exodus/34.txt")),
    ("data/pages/bible/exodus/35.txt", include_str!("starter/bible/exodus/35.txt")),
    ("data/pages/bible/exodus/36.txt", include_str!("starter/bible/exodus/36.txt")),
    ("data/pages/bible/exodus/37.txt", include_str!("starter/bible/exodus/37.txt")),
    ("data/pages/bible/exodus/38.txt", include_str!("starter/bible/exodus/38.txt")),
    ("data/pages/bible/exodus/39.txt", include_str!("starter/bible/exodus/39.txt")),
    ("data/pages/bible/exodus/40.txt", include_str!("starter/bible/exodus/40.txt")),
    ("data/pages/bible/exodus/start.txt", include_str!("starter/bible/exodus/start.txt")),
    ("data/pages/bible/leviticus/1.txt", include_str!("starter/bible/leviticus/1.txt")),
    ("data/pages/bible/leviticus/2.txt", include_str!("starter/bible/leviticus/2.txt")),
    ("data/pages/bible/leviticus/3.txt", include_str!("starter/bible/leviticus/3.txt")),
    ("data/pages/bible/leviticus/4.txt", include_str!("starter/bible/leviticus/4.txt")),
    ("data/pages/bible/leviticus/5.txt", include_str!("starter/bible/leviticus/5.txt")),
    ("data/pages/bible/leviticus/6.txt", include_str!("starter/bible/leviticus/6.txt")),
    ("data/pages/bible/leviticus/7.txt", include_str!("starter/bible/leviticus/7.txt")),
    ("data/pages/bible/leviticus/8.txt", include_str!("starter/bible/leviticus/8.txt")),
    ("data/pages/bible/leviticus/9.txt", include_str!("starter/bible/leviticus/9.txt")),
    ("data/pages/bible/leviticus/10.txt", include_str!("starter/bible/leviticus/10.txt")),
    ("data/pages/bible/leviticus/11.txt", include_str!("starter/bible/leviticus/11.txt")),
    ("data/pages/bible/leviticus/12.txt", include_str!("starter/bible/leviticus/12.txt")),
    ("data/pages/bible/leviticus/13.txt", include_str!("starter/bible/leviticus/13.txt")),
    ("data/pages/bible/leviticus/14.txt", include_str!("starter/bible/leviticus/14.txt")),
    ("data/pages/bible/leviticus/15.txt", include_str!("starter/bible/leviticus/15.txt")),
    ("data/pages/bible/leviticus/16.txt", include_str!("starter/bible/leviticus/16.txt")),
    ("data/pages/bible/leviticus/17.txt", include_str!("starter/bible/leviticus/17.txt")),
    ("data/pages/bible/leviticus/18.txt", include_str!("starter/bible/leviticus/18.txt")),
    ("data/pages/bible/leviticus/19.txt", include_str!("starter/bible/leviticus/19.txt")),
    ("data/pages/bible/leviticus/20.txt", include_str!("starter/bible/leviticus/20.txt")),
    ("data/pages/bible/leviticus/21.txt", include_str!("starter/bible/leviticus/21.txt")),
    ("data/pages/bible/leviticus/22.txt", include_str!("starter/bible/leviticus/22.txt")),
    ("data/pages/bible/leviticus/23.txt", include_str!("starter/bible/leviticus/23.txt")),
    ("data/pages/bible/leviticus/24.txt", include_str!("starter/bible/leviticus/24.txt")),
    ("data/pages/bible/leviticus/25.txt", include_str!("starter/bible/leviticus/25.txt")),
    ("data/pages/bible/leviticus/26.txt", include_str!("starter/bible/leviticus/26.txt")),
    ("data/pages/bible/leviticus/27.txt", include_str!("starter/bible/leviticus/27.txt")),
    ("data/pages/bible/leviticus/start.txt", include_str!("starter/bible/leviticus/start.txt")),
    ("data/pages/bible/numbers/1.txt", include_str!("starter/bible/numbers/1.txt")),
    ("data/pages/bible/numbers/2.txt", include_str!("starter/bible/numbers/2.txt")),
    ("data/pages/bible/numbers/3.txt", include_str!("starter/bible/numbers/3.txt")),
    ("data/pages/bible/numbers/4.txt", include_str!("starter/bible/numbers/4.txt")),
    ("data/pages/bible/numbers/5.txt", include_str!("starter/bible/numbers/5.txt")),
    ("data/pages/bible/numbers/6.txt", include_str!("starter/bible/numbers/6.txt")),
    ("data/pages/bible/numbers/7.txt", include_str!("starter/bible/numbers/7.txt")),
    ("data/pages/bible/numbers/8.txt", include_str!("starter/bible/numbers/8.txt")),
    ("data/pages/bible/numbers/9.txt", include_str!("starter/bible/numbers/9.txt")),
    ("data/pages/bible/numbers/10.txt", include_str!("starter/bible/numbers/10.txt")),
    ("data/pages/bible/numbers/11.txt", include_str!("starter/bible/numbers/11.txt")),
    ("data/pages/bible/numbers/12.txt", include_str!("starter/bible/numbers/12.txt")),
    ("data/pages/bible/numbers/13.txt", include_str!("starter/bible/numbers/13.txt")),
    ("data/pages/bible/numbers/14.txt", include_str!("starter/bible/numbers/14.txt")),
    ("data/pages/bible/numbers/15.txt", include_str!("starter/bible/numbers/15.txt")),
    ("data/pages/bible/numbers/16.txt", include_str!("starter/bible/numbers/16.txt")),
    ("data/pages/bible/numbers/17.txt", include_str!("starter/bible/numbers/17.txt")),
    ("data/pages/bible/numbers/18.txt", include_str!("starter/bible/numbers/18.txt")),
    ("data/pages/bible/numbers/19.txt", include_str!("starter/bible/numbers/19.txt")),
    ("data/pages/bible/numbers/20.txt", include_str!("starter/bible/numbers/20.txt")),
    ("data/pages/bible/numbers/21.txt", include_str!("starter/bible/numbers/21.txt")),
    ("data/pages/bible/numbers/22.txt", include_str!("starter/bible/numbers/22.txt")),
    ("data/pages/bible/numbers/23.txt", include_str!("starter/bible/numbers/23.txt")),
    ("data/pages/bible/numbers/24.txt", include_str!("starter/bible/numbers/24.txt")),
    ("data/pages/bible/numbers/25.txt", include_str!("starter/bible/numbers/25.txt")),
    ("data/pages/bible/numbers/26.txt", include_str!("starter/bible/numbers/26.txt")),
    ("data/pages/bible/numbers/27.txt", include_str!("starter/bible/numbers/27.txt")),
    ("data/pages/bible/numbers/28.txt", include_str!("starter/bible/numbers/28.txt")),
    ("data/pages/bible/numbers/29.txt", include_str!("starter/bible/numbers/29.txt")),
    ("data/pages/bible/numbers/30.txt", include_str!("starter/bible/numbers/30.txt")),
    ("data/pages/bible/numbers/31.txt", include_str!("starter/bible/numbers/31.txt")),
    ("data/pages/bible/numbers/32.txt", include_str!("starter/bible/numbers/32.txt")),
    ("data/pages/bible/numbers/33.txt", include_str!("starter/bible/numbers/33.txt")),
    ("data/pages/bible/numbers/34.txt", include_str!("starter/bible/numbers/34.txt")),
    ("data/pages/bible/numbers/35.txt", include_str!("starter/bible/numbers/35.txt")),
    ("data/pages/bible/numbers/36.txt", include_str!("starter/bible/numbers/36.txt")),
    ("data/pages/bible/numbers/start.txt", include_str!("starter/bible/numbers/start.txt")),
    ("data/pages/bible/deuteronomy/1.txt", include_str!("starter/bible/deuteronomy/1.txt")),
    ("data/pages/bible/deuteronomy/2.txt", include_str!("starter/bible/deuteronomy/2.txt")),
    ("data/pages/bible/deuteronomy/3.txt", include_str!("starter/bible/deuteronomy/3.txt")),
    ("data/pages/bible/deuteronomy/4.txt", include_str!("starter/bible/deuteronomy/4.txt")),
    ("data/pages/bible/deuteronomy/5.txt", include_str!("starter/bible/deuteronomy/5.txt")),
    ("data/pages/bible/deuteronomy/6.txt", include_str!("starter/bible/deuteronomy/6.txt")),
    ("data/pages/bible/deuteronomy/7.txt", include_str!("starter/bible/deuteronomy/7.txt")),
    ("data/pages/bible/deuteronomy/8.txt", include_str!("starter/bible/deuteronomy/8.txt")),
    ("data/pages/bible/deuteronomy/9.txt", include_str!("starter/bible/deuteronomy/9.txt")),
    ("data/pages/bible/deuteronomy/10.txt", include_str!("starter/bible/deuteronomy/10.txt")),
    ("data/pages/bible/deuteronomy/11.txt", include_str!("starter/bible/deuteronomy/11.txt")),
    ("data/pages/bible/deuteronomy/12.txt", include_str!("starter/bible/deuteronomy/12.txt")),
    ("data/pages/bible/deuteronomy/13.txt", include_str!("starter/bible/deuteronomy/13.txt")),
    ("data/pages/bible/deuteronomy/14.txt", include_str!("starter/bible/deuteronomy/14.txt")),
    ("data/pages/bible/deuteronomy/15.txt", include_str!("starter/bible/deuteronomy/15.txt")),
    ("data/pages/bible/deuteronomy/16.txt", include_str!("starter/bible/deuteronomy/16.txt")),
    ("data/pages/bible/deuteronomy/17.txt", include_str!("starter/bible/deuteronomy/17.txt")),
    ("data/pages/bible/deuteronomy/18.txt", include_str!("starter/bible/deuteronomy/18.txt")),
    ("data/pages/bible/deuteronomy/19.txt", include_str!("starter/bible/deuteronomy/19.txt")),
    ("data/pages/bible/deuteronomy/20.txt", include_str!("starter/bible/deuteronomy/20.txt")),
    ("data/pages/bible/deuteronomy/21.txt", include_str!("starter/bible/deuteronomy/21.txt")),
    ("data/pages/bible/deuteronomy/22.txt", include_str!("starter/bible/deuteronomy/22.txt")),
    ("data/pages/bible/deuteronomy/23.txt", include_str!("starter/bible/deuteronomy/23.txt")),
    ("data/pages/bible/deuteronomy/24.txt", include_str!("starter/bible/deuteronomy/24.txt")),
    ("data/pages/bible/deuteronomy/25.txt", include_str!("starter/bible/deuteronomy/25.txt")),
    ("data/pages/bible/deuteronomy/26.txt", include_str!("starter/bible/deuteronomy/26.txt")),
    ("data/pages/bible/deuteronomy/27.txt", include_str!("starter/bible/deuteronomy/27.txt")),
    ("data/pages/bible/deuteronomy/28.txt", include_str!("starter/bible/deuteronomy/28.txt")),
    ("data/pages/bible/deuteronomy/29.txt", include_str!("starter/bible/deuteronomy/29.txt")),
    ("data/pages/bible/deuteronomy/30.txt", include_str!("starter/bible/deuteronomy/30.txt")),
    ("data/pages/bible/deuteronomy/31.txt", include_str!("starter/bible/deuteronomy/31.txt")),
    ("data/pages/bible/deuteronomy/32.txt", include_str!("starter/bible/deuteronomy/32.txt")),
    ("data/pages/bible/deuteronomy/33.txt", include_str!("starter/bible/deuteronomy/33.txt")),
    ("data/pages/bible/deuteronomy/34.txt", include_str!("starter/bible/deuteronomy/34.txt")),
    ("data/pages/bible/deuteronomy/start.txt", include_str!("starter/bible/deuteronomy/start.txt")),
    ("data/pages/bible/joshua/1.txt", include_str!("starter/bible/joshua/1.txt")),
    ("data/pages/bible/joshua/2.txt", include_str!("starter/bible/joshua/2.txt")),
    ("data/pages/bible/joshua/3.txt", include_str!("starter/bible/joshua/3.txt")),
    ("data/pages/bible/joshua/4.txt", include_str!("starter/bible/joshua/4.txt")),
    ("data/pages/bible/joshua/5.txt", include_str!("starter/bible/joshua/5.txt")),
    ("data/pages/bible/joshua/6.txt", include_str!("starter/bible/joshua/6.txt")),
    ("data/pages/bible/joshua/7.txt", include_str!("starter/bible/joshua/7.txt")),
    ("data/pages/bible/joshua/8.txt", include_str!("starter/bible/joshua/8.txt")),
    ("data/pages/bible/joshua/9.txt", include_str!("starter/bible/joshua/9.txt")),
    ("data/pages/bible/joshua/10.txt", include_str!("starter/bible/joshua/10.txt")),
    ("data/pages/bible/joshua/11.txt", include_str!("starter/bible/joshua/11.txt")),
    ("data/pages/bible/joshua/12.txt", include_str!("starter/bible/joshua/12.txt")),
    ("data/pages/bible/joshua/13.txt", include_str!("starter/bible/joshua/13.txt")),
    ("data/pages/bible/joshua/14.txt", include_str!("starter/bible/joshua/14.txt")),
    ("data/pages/bible/joshua/15.txt", include_str!("starter/bible/joshua/15.txt")),
    ("data/pages/bible/joshua/16.txt", include_str!("starter/bible/joshua/16.txt")),
    ("data/pages/bible/joshua/17.txt", include_str!("starter/bible/joshua/17.txt")),
    ("data/pages/bible/joshua/18.txt", include_str!("starter/bible/joshua/18.txt")),
    ("data/pages/bible/joshua/19.txt", include_str!("starter/bible/joshua/19.txt")),
    ("data/pages/bible/joshua/20.txt", include_str!("starter/bible/joshua/20.txt")),
    ("data/pages/bible/joshua/21.txt", include_str!("starter/bible/joshua/21.txt")),
    ("data/pages/bible/joshua/22.txt", include_str!("starter/bible/joshua/22.txt")),
    ("data/pages/bible/joshua/23.txt", include_str!("starter/bible/joshua/23.txt")),
    ("data/pages/bible/joshua/24.txt", include_str!("starter/bible/joshua/24.txt")),
    ("data/pages/bible/joshua/start.txt", include_str!("starter/bible/joshua/start.txt")),
    ("data/pages/bible/judges/1.txt", include_str!("starter/bible/judges/1.txt")),
    ("data/pages/bible/judges/2.txt", include_str!("starter/bible/judges/2.txt")),
    ("data/pages/bible/judges/3.txt", include_str!("starter/bible/judges/3.txt")),
    ("data/pages/bible/judges/4.txt", include_str!("starter/bible/judges/4.txt")),
    ("data/pages/bible/judges/5.txt", include_str!("starter/bible/judges/5.txt")),
    ("data/pages/bible/judges/6.txt", include_str!("starter/bible/judges/6.txt")),
    ("data/pages/bible/judges/7.txt", include_str!("starter/bible/judges/7.txt")),
    ("data/pages/bible/judges/8.txt", include_str!("starter/bible/judges/8.txt")),
    ("data/pages/bible/judges/9.txt", include_str!("starter/bible/judges/9.txt")),
    ("data/pages/bible/judges/10.txt", include_str!("starter/bible/judges/10.txt")),
    ("data/pages/bible/judges/11.txt", include_str!("starter/bible/judges/11.txt")),
    ("data/pages/bible/judges/12.txt", include_str!("starter/bible/judges/12.txt")),
    ("data/pages/bible/judges/13.txt", include_str!("starter/bible/judges/13.txt")),
    ("data/pages/bible/judges/14.txt", include_str!("starter/bible/judges/14.txt")),
    ("data/pages/bible/judges/15.txt", include_str!("starter/bible/judges/15.txt")),
    ("data/pages/bible/judges/16.txt", include_str!("starter/bible/judges/16.txt")),
    ("data/pages/bible/judges/17.txt", include_str!("starter/bible/judges/17.txt")),
    ("data/pages/bible/judges/18.txt", include_str!("starter/bible/judges/18.txt")),
    ("data/pages/bible/judges/19.txt", include_str!("starter/bible/judges/19.txt")),
    ("data/pages/bible/judges/20.txt", include_str!("starter/bible/judges/20.txt")),
    ("data/pages/bible/judges/21.txt", include_str!("starter/bible/judges/21.txt")),
    ("data/pages/bible/judges/start.txt", include_str!("starter/bible/judges/start.txt")),
    ("data/pages/bible/ruth/1.txt", include_str!("starter/bible/ruth/1.txt")),
    ("data/pages/bible/ruth/2.txt", include_str!("starter/bible/ruth/2.txt")),
    ("data/pages/bible/ruth/3.txt", include_str!("starter/bible/ruth/3.txt")),
    ("data/pages/bible/ruth/4.txt", include_str!("starter/bible/ruth/4.txt")),
    ("data/pages/bible/ruth/start.txt", include_str!("starter/bible/ruth/start.txt")),
    ("data/pages/bible/1_samuel/1.txt", include_str!("starter/bible/1_samuel/1.txt")),
    ("data/pages/bible/1_samuel/2.txt", include_str!("starter/bible/1_samuel/2.txt")),
    ("data/pages/bible/1_samuel/3.txt", include_str!("starter/bible/1_samuel/3.txt")),
    ("data/pages/bible/1_samuel/4.txt", include_str!("starter/bible/1_samuel/4.txt")),
    ("data/pages/bible/1_samuel/5.txt", include_str!("starter/bible/1_samuel/5.txt")),
    ("data/pages/bible/1_samuel/6.txt", include_str!("starter/bible/1_samuel/6.txt")),
    ("data/pages/bible/1_samuel/7.txt", include_str!("starter/bible/1_samuel/7.txt")),
    ("data/pages/bible/1_samuel/8.txt", include_str!("starter/bible/1_samuel/8.txt")),
    ("data/pages/bible/1_samuel/9.txt", include_str!("starter/bible/1_samuel/9.txt")),
    ("data/pages/bible/1_samuel/10.txt", include_str!("starter/bible/1_samuel/10.txt")),
    ("data/pages/bible/1_samuel/11.txt", include_str!("starter/bible/1_samuel/11.txt")),
    ("data/pages/bible/1_samuel/12.txt", include_str!("starter/bible/1_samuel/12.txt")),
    ("data/pages/bible/1_samuel/13.txt", include_str!("starter/bible/1_samuel/13.txt")),
    ("data/pages/bible/1_samuel/14.txt", include_str!("starter/bible/1_samuel/14.txt")),
    ("data/pages/bible/1_samuel/15.txt", include_str!("starter/bible/1_samuel/15.txt")),
    ("data/pages/bible/1_samuel/16.txt", include_str!("starter/bible/1_samuel/16.txt")),
    ("data/pages/bible/1_samuel/17.txt", include_str!("starter/bible/1_samuel/17.txt")),
    ("data/pages/bible/1_samuel/18.txt", include_str!("starter/bible/1_samuel/18.txt")),
    ("data/pages/bible/1_samuel/19.txt", include_str!("starter/bible/1_samuel/19.txt")),
    ("data/pages/bible/1_samuel/20.txt", include_str!("starter/bible/1_samuel/20.txt")),
    ("data/pages/bible/1_samuel/21.txt", include_str!("starter/bible/1_samuel/21.txt")),
    ("data/pages/bible/1_samuel/22.txt", include_str!("starter/bible/1_samuel/22.txt")),
    ("data/pages/bible/1_samuel/23.txt", include_str!("starter/bible/1_samuel/23.txt")),
    ("data/pages/bible/1_samuel/24.txt", include_str!("starter/bible/1_samuel/24.txt")),
    ("data/pages/bible/1_samuel/25.txt", include_str!("starter/bible/1_samuel/25.txt")),
    ("data/pages/bible/1_samuel/26.txt", include_str!("starter/bible/1_samuel/26.txt")),
    ("data/pages/bible/1_samuel/27.txt", include_str!("starter/bible/1_samuel/27.txt")),
    ("data/pages/bible/1_samuel/28.txt", include_str!("starter/bible/1_samuel/28.txt")),
    ("data/pages/bible/1_samuel/29.txt", include_str!("starter/bible/1_samuel/29.txt")),
    ("data/pages/bible/1_samuel/30.txt", include_str!("starter/bible/1_samuel/30.txt")),
    ("data/pages/bible/1_samuel/31.txt", include_str!("starter/bible/1_samuel/31.txt")),
    ("data/pages/bible/1_samuel/start.txt", include_str!("starter/bible/1_samuel/start.txt")),
    ("data/pages/bible/2_samuel/1.txt", include_str!("starter/bible/2_samuel/1.txt")),
    ("data/pages/bible/2_samuel/2.txt", include_str!("starter/bible/2_samuel/2.txt")),
    ("data/pages/bible/2_samuel/3.txt", include_str!("starter/bible/2_samuel/3.txt")),
    ("data/pages/bible/2_samuel/4.txt", include_str!("starter/bible/2_samuel/4.txt")),
    ("data/pages/bible/2_samuel/5.txt", include_str!("starter/bible/2_samuel/5.txt")),
    ("data/pages/bible/2_samuel/6.txt", include_str!("starter/bible/2_samuel/6.txt")),
    ("data/pages/bible/2_samuel/7.txt", include_str!("starter/bible/2_samuel/7.txt")),
    ("data/pages/bible/2_samuel/8.txt", include_str!("starter/bible/2_samuel/8.txt")),
    ("data/pages/bible/2_samuel/9.txt", include_str!("starter/bible/2_samuel/9.txt")),
    ("data/pages/bible/2_samuel/10.txt", include_str!("starter/bible/2_samuel/10.txt")),
    ("data/pages/bible/2_samuel/11.txt", include_str!("starter/bible/2_samuel/11.txt")),
    ("data/pages/bible/2_samuel/12.txt", include_str!("starter/bible/2_samuel/12.txt")),
    ("data/pages/bible/2_samuel/13.txt", include_str!("starter/bible/2_samuel/13.txt")),
    ("data/pages/bible/2_samuel/14.txt", include_str!("starter/bible/2_samuel/14.txt")),
    ("data/pages/bible/2_samuel/15.txt", include_str!("starter/bible/2_samuel/15.txt")),
    ("data/pages/bible/2_samuel/16.txt", include_str!("starter/bible/2_samuel/16.txt")),
    ("data/pages/bible/2_samuel/17.txt", include_str!("starter/bible/2_samuel/17.txt")),
    ("data/pages/bible/2_samuel/18.txt", include_str!("starter/bible/2_samuel/18.txt")),
    ("data/pages/bible/2_samuel/19.txt", include_str!("starter/bible/2_samuel/19.txt")),
    ("data/pages/bible/2_samuel/20.txt", include_str!("starter/bible/2_samuel/20.txt")),
    ("data/pages/bible/2_samuel/21.txt", include_str!("starter/bible/2_samuel/21.txt")),
    ("data/pages/bible/2_samuel/22.txt", include_str!("starter/bible/2_samuel/22.txt")),
    ("data/pages/bible/2_samuel/23.txt", include_str!("starter/bible/2_samuel/23.txt")),
    ("data/pages/bible/2_samuel/24.txt", include_str!("starter/bible/2_samuel/24.txt")),
    ("data/pages/bible/2_samuel/start.txt", include_str!("starter/bible/2_samuel/start.txt")),
    ("data/pages/bible/1_kings/1.txt", include_str!("starter/bible/1_kings/1.txt")),
    ("data/pages/bible/1_kings/2.txt", include_str!("starter/bible/1_kings/2.txt")),
    ("data/pages/bible/1_kings/3.txt", include_str!("starter/bible/1_kings/3.txt")),
    ("data/pages/bible/1_kings/4.txt", include_str!("starter/bible/1_kings/4.txt")),
    ("data/pages/bible/1_kings/5.txt", include_str!("starter/bible/1_kings/5.txt")),
    ("data/pages/bible/1_kings/6.txt", include_str!("starter/bible/1_kings/6.txt")),
    ("data/pages/bible/1_kings/7.txt", include_str!("starter/bible/1_kings/7.txt")),
    ("data/pages/bible/1_kings/8.txt", include_str!("starter/bible/1_kings/8.txt")),
    ("data/pages/bible/1_kings/9.txt", include_str!("starter/bible/1_kings/9.txt")),
    ("data/pages/bible/1_kings/10.txt", include_str!("starter/bible/1_kings/10.txt")),
    ("data/pages/bible/1_kings/11.txt", include_str!("starter/bible/1_kings/11.txt")),
    ("data/pages/bible/1_kings/12.txt", include_str!("starter/bible/1_kings/12.txt")),
    ("data/pages/bible/1_kings/13.txt", include_str!("starter/bible/1_kings/13.txt")),
    ("data/pages/bible/1_kings/14.txt", include_str!("starter/bible/1_kings/14.txt")),
    ("data/pages/bible/1_kings/15.txt", include_str!("starter/bible/1_kings/15.txt")),
    ("data/pages/bible/1_kings/16.txt", include_str!("starter/bible/1_kings/16.txt")),
    ("data/pages/bible/1_kings/17.txt", include_str!("starter/bible/1_kings/17.txt")),
    ("data/pages/bible/1_kings/18.txt", include_str!("starter/bible/1_kings/18.txt")),
    ("data/pages/bible/1_kings/19.txt", include_str!("starter/bible/1_kings/19.txt")),
    ("data/pages/bible/1_kings/20.txt", include_str!("starter/bible/1_kings/20.txt")),
    ("data/pages/bible/1_kings/21.txt", include_str!("starter/bible/1_kings/21.txt")),
    ("data/pages/bible/1_kings/22.txt", include_str!("starter/bible/1_kings/22.txt")),
    ("data/pages/bible/1_kings/start.txt", include_str!("starter/bible/1_kings/start.txt")),
    ("data/pages/bible/2_kings/1.txt", include_str!("starter/bible/2_kings/1.txt")),
    ("data/pages/bible/2_kings/2.txt", include_str!("starter/bible/2_kings/2.txt")),
    ("data/pages/bible/2_kings/3.txt", include_str!("starter/bible/2_kings/3.txt")),
    ("data/pages/bible/2_kings/4.txt", include_str!("starter/bible/2_kings/4.txt")),
    ("data/pages/bible/2_kings/5.txt", include_str!("starter/bible/2_kings/5.txt")),
    ("data/pages/bible/2_kings/6.txt", include_str!("starter/bible/2_kings/6.txt")),
    ("data/pages/bible/2_kings/7.txt", include_str!("starter/bible/2_kings/7.txt")),
    ("data/pages/bible/2_kings/8.txt", include_str!("starter/bible/2_kings/8.txt")),
    ("data/pages/bible/2_kings/9.txt", include_str!("starter/bible/2_kings/9.txt")),
    ("data/pages/bible/2_kings/10.txt", include_str!("starter/bible/2_kings/10.txt")),
    ("data/pages/bible/2_kings/11.txt", include_str!("starter/bible/2_kings/11.txt")),
    ("data/pages/bible/2_kings/12.txt", include_str!("starter/bible/2_kings/12.txt")),
    ("data/pages/bible/2_kings/13.txt", include_str!("starter/bible/2_kings/13.txt")),
    ("data/pages/bible/2_kings/14.txt", include_str!("starter/bible/2_kings/14.txt")),
    ("data/pages/bible/2_kings/15.txt", include_str!("starter/bible/2_kings/15.txt")),
    ("data/pages/bible/2_kings/16.txt", include_str!("starter/bible/2_kings/16.txt")),
    ("data/pages/bible/2_kings/17.txt", include_str!("starter/bible/2_kings/17.txt")),
    ("data/pages/bible/2_kings/18.txt", include_str!("starter/bible/2_kings/18.txt")),
    ("data/pages/bible/2_kings/19.txt", include_str!("starter/bible/2_kings/19.txt")),
    ("data/pages/bible/2_kings/20.txt", include_str!("starter/bible/2_kings/20.txt")),
    ("data/pages/bible/2_kings/21.txt", include_str!("starter/bible/2_kings/21.txt")),
    ("data/pages/bible/2_kings/22.txt", include_str!("starter/bible/2_kings/22.txt")),
    ("data/pages/bible/2_kings/23.txt", include_str!("starter/bible/2_kings/23.txt")),
    ("data/pages/bible/2_kings/24.txt", include_str!("starter/bible/2_kings/24.txt")),
    ("data/pages/bible/2_kings/25.txt", include_str!("starter/bible/2_kings/25.txt")),
    ("data/pages/bible/2_kings/start.txt", include_str!("starter/bible/2_kings/start.txt")),
    ("data/pages/bible/1_chronicles/1.txt", include_str!("starter/bible/1_chronicles/1.txt")),
    ("data/pages/bible/1_chronicles/2.txt", include_str!("starter/bible/1_chronicles/2.txt")),
    ("data/pages/bible/1_chronicles/3.txt", include_str!("starter/bible/1_chronicles/3.txt")),
    ("data/pages/bible/1_chronicles/4.txt", include_str!("starter/bible/1_chronicles/4.txt")),
    ("data/pages/bible/1_chronicles/5.txt", include_str!("starter/bible/1_chronicles/5.txt")),
    ("data/pages/bible/1_chronicles/6.txt", include_str!("starter/bible/1_chronicles/6.txt")),
    ("data/pages/bible/1_chronicles/7.txt", include_str!("starter/bible/1_chronicles/7.txt")),
    ("data/pages/bible/1_chronicles/8.txt", include_str!("starter/bible/1_chronicles/8.txt")),
    ("data/pages/bible/1_chronicles/9.txt", include_str!("starter/bible/1_chronicles/9.txt")),
    ("data/pages/bible/1_chronicles/10.txt", include_str!("starter/bible/1_chronicles/10.txt")),
    ("data/pages/bible/1_chronicles/11.txt", include_str!("starter/bible/1_chronicles/11.txt")),
    ("data/pages/bible/1_chronicles/12.txt", include_str!("starter/bible/1_chronicles/12.txt")),
    ("data/pages/bible/1_chronicles/13.txt", include_str!("starter/bible/1_chronicles/13.txt")),
    ("data/pages/bible/1_chronicles/14.txt", include_str!("starter/bible/1_chronicles/14.txt")),
    ("data/pages/bible/1_chronicles/15.txt", include_str!("starter/bible/1_chronicles/15.txt")),
    ("data/pages/bible/1_chronicles/16.txt", include_str!("starter/bible/1_chronicles/16.txt")),
    ("data/pages/bible/1_chronicles/17.txt", include_str!("starter/bible/1_chronicles/17.txt")),
    ("data/pages/bible/1_chronicles/18.txt", include_str!("starter/bible/1_chronicles/18.txt")),
    ("data/pages/bible/1_chronicles/19.txt", include_str!("starter/bible/1_chronicles/19.txt")),
    ("data/pages/bible/1_chronicles/20.txt", include_str!("starter/bible/1_chronicles/20.txt")),
    ("data/pages/bible/1_chronicles/21.txt", include_str!("starter/bible/1_chronicles/21.txt")),
    ("data/pages/bible/1_chronicles/22.txt", include_str!("starter/bible/1_chronicles/22.txt")),
    ("data/pages/bible/1_chronicles/23.txt", include_str!("starter/bible/1_chronicles/23.txt")),
    ("data/pages/bible/1_chronicles/24.txt", include_str!("starter/bible/1_chronicles/24.txt")),
    ("data/pages/bible/1_chronicles/25.txt", include_str!("starter/bible/1_chronicles/25.txt")),
    ("data/pages/bible/1_chronicles/26.txt", include_str!("starter/bible/1_chronicles/26.txt")),
    ("data/pages/bible/1_chronicles/27.txt", include_str!("starter/bible/1_chronicles/27.txt")),
    ("data/pages/bible/1_chronicles/28.txt", include_str!("starter/bible/1_chronicles/28.txt")),
    ("data/pages/bible/1_chronicles/29.txt", include_str!("starter/bible/1_chronicles/29.txt")),
    ("data/pages/bible/1_chronicles/start.txt", include_str!("starter/bible/1_chronicles/start.txt")),
    ("data/pages/bible/2_chronicles/1.txt", include_str!("starter/bible/2_chronicles/1.txt")),
    ("data/pages/bible/2_chronicles/2.txt", include_str!("starter/bible/2_chronicles/2.txt")),
    ("data/pages/bible/2_chronicles/3.txt", include_str!("starter/bible/2_chronicles/3.txt")),
    ("data/pages/bible/2_chronicles/4.txt", include_str!("starter/bible/2_chronicles/4.txt")),
    ("data/pages/bible/2_chronicles/5.txt", include_str!("starter/bible/2_chronicles/5.txt")),
    ("data/pages/bible/2_chronicles/6.txt", include_str!("starter/bible/2_chronicles/6.txt")),
    ("data/pages/bible/2_chronicles/7.txt", include_str!("starter/bible/2_chronicles/7.txt")),
    ("data/pages/bible/2_chronicles/8.txt", include_str!("starter/bible/2_chronicles/8.txt")),
    ("data/pages/bible/2_chronicles/9.txt", include_str!("starter/bible/2_chronicles/9.txt")),
    ("data/pages/bible/2_chronicles/10.txt", include_str!("starter/bible/2_chronicles/10.txt")),
    ("data/pages/bible/2_chronicles/11.txt", include_str!("starter/bible/2_chronicles/11.txt")),
    ("data/pages/bible/2_chronicles/12.txt", include_str!("starter/bible/2_chronicles/12.txt")),
    ("data/pages/bible/2_chronicles/13.txt", include_str!("starter/bible/2_chronicles/13.txt")),
    ("data/pages/bible/2_chronicles/14.txt", include_str!("starter/bible/2_chronicles/14.txt")),
    ("data/pages/bible/2_chronicles/15.txt", include_str!("starter/bible/2_chronicles/15.txt")),
    ("data/pages/bible/2_chronicles/16.txt", include_str!("starter/bible/2_chronicles/16.txt")),
    ("data/pages/bible/2_chronicles/17.txt", include_str!("starter/bible/2_chronicles/17.txt")),
    ("data/pages/bible/2_chronicles/18.txt", include_str!("starter/bible/2_chronicles/18.txt")),
    ("data/pages/bible/2_chronicles/19.txt", include_str!("starter/bible/2_chronicles/19.txt")),
    ("data/pages/bible/2_chronicles/20.txt", include_str!("starter/bible/2_chronicles/20.txt")),
    ("data/pages/bible/2_chronicles/21.txt", include_str!("starter/bible/2_chronicles/21.txt")),
    ("data/pages/bible/2_chronicles/22.txt", include_str!("starter/bible/2_chronicles/22.txt")),
    ("data/pages/bible/2_chronicles/23.txt", include_str!("starter/bible/2_chronicles/23.txt")),
    ("data/pages/bible/2_chronicles/24.txt", include_str!("starter/bible/2_chronicles/24.txt")),
    ("data/pages/bible/2_chronicles/25.txt", include_str!("starter/bible/2_chronicles/25.txt")),
    ("data/pages/bible/2_chronicles/26.txt", include_str!("starter/bible/2_chronicles/26.txt")),
    ("data/pages/bible/2_chronicles/27.txt", include_str!("starter/bible/2_chronicles/27.txt")),
    ("data/pages/bible/2_chronicles/28.txt", include_str!("starter/bible/2_chronicles/28.txt")),
    ("data/pages/bible/2_chronicles/29.txt", include_str!("starter/bible/2_chronicles/29.txt")),
    ("data/pages/bible/2_chronicles/30.txt", include_str!("starter/bible/2_chronicles/30.txt")),
    ("data/pages/bible/2_chronicles/31.txt", include_str!("starter/bible/2_chronicles/31.txt")),
    ("data/pages/bible/2_chronicles/32.txt", include_str!("starter/bible/2_chronicles/32.txt")),
    ("data/pages/bible/2_chronicles/33.txt", include_str!("starter/bible/2_chronicles/33.txt")),
    ("data/pages/bible/2_chronicles/34.txt", include_str!("starter/bible/2_chronicles/34.txt")),
    ("data/pages/bible/2_chronicles/35.txt", include_str!("starter/bible/2_chronicles/35.txt")),
    ("data/pages/bible/2_chronicles/36.txt", include_str!("starter/bible/2_chronicles/36.txt")),
    ("data/pages/bible/2_chronicles/start.txt", include_str!("starter/bible/2_chronicles/start.txt")),
    ("data/pages/bible/ezra/1.txt", include_str!("starter/bible/ezra/1.txt")),
    ("data/pages/bible/ezra/2.txt", include_str!("starter/bible/ezra/2.txt")),
    ("data/pages/bible/ezra/3.txt", include_str!("starter/bible/ezra/3.txt")),
    ("data/pages/bible/ezra/4.txt", include_str!("starter/bible/ezra/4.txt")),
    ("data/pages/bible/ezra/5.txt", include_str!("starter/bible/ezra/5.txt")),
    ("data/pages/bible/ezra/6.txt", include_str!("starter/bible/ezra/6.txt")),
    ("data/pages/bible/ezra/7.txt", include_str!("starter/bible/ezra/7.txt")),
    ("data/pages/bible/ezra/8.txt", include_str!("starter/bible/ezra/8.txt")),
    ("data/pages/bible/ezra/9.txt", include_str!("starter/bible/ezra/9.txt")),
    ("data/pages/bible/ezra/10.txt", include_str!("starter/bible/ezra/10.txt")),
    ("data/pages/bible/ezra/start.txt", include_str!("starter/bible/ezra/start.txt")),
    ("data/pages/bible/nehemiah/1.txt", include_str!("starter/bible/nehemiah/1.txt")),
    ("data/pages/bible/nehemiah/2.txt", include_str!("starter/bible/nehemiah/2.txt")),
    ("data/pages/bible/nehemiah/3.txt", include_str!("starter/bible/nehemiah/3.txt")),
    ("data/pages/bible/nehemiah/4.txt", include_str!("starter/bible/nehemiah/4.txt")),
    ("data/pages/bible/nehemiah/5.txt", include_str!("starter/bible/nehemiah/5.txt")),
    ("data/pages/bible/nehemiah/6.txt", include_str!("starter/bible/nehemiah/6.txt")),
    ("data/pages/bible/nehemiah/7.txt", include_str!("starter/bible/nehemiah/7.txt")),
    ("data/pages/bible/nehemiah/8.txt", include_str!("starter/bible/nehemiah/8.txt")),
    ("data/pages/bible/nehemiah/9.txt", include_str!("starter/bible/nehemiah/9.txt")),
    ("data/pages/bible/nehemiah/10.txt", include_str!("starter/bible/nehemiah/10.txt")),
    ("data/pages/bible/nehemiah/11.txt", include_str!("starter/bible/nehemiah/11.txt")),
    ("data/pages/bible/nehemiah/12.txt", include_str!("starter/bible/nehemiah/12.txt")),
    ("data/pages/bible/nehemiah/13.txt", include_str!("starter/bible/nehemiah/13.txt")),
    ("data/pages/bible/nehemiah/start.txt", include_str!("starter/bible/nehemiah/start.txt")),
    ("data/pages/bible/esther/1.txt", include_str!("starter/bible/esther/1.txt")),
    ("data/pages/bible/esther/2.txt", include_str!("starter/bible/esther/2.txt")),
    ("data/pages/bible/esther/3.txt", include_str!("starter/bible/esther/3.txt")),
    ("data/pages/bible/esther/4.txt", include_str!("starter/bible/esther/4.txt")),
    ("data/pages/bible/esther/5.txt", include_str!("starter/bible/esther/5.txt")),
    ("data/pages/bible/esther/6.txt", include_str!("starter/bible/esther/6.txt")),
    ("data/pages/bible/esther/7.txt", include_str!("starter/bible/esther/7.txt")),
    ("data/pages/bible/esther/8.txt", include_str!("starter/bible/esther/8.txt")),
    ("data/pages/bible/esther/9.txt", include_str!("starter/bible/esther/9.txt")),
    ("data/pages/bible/esther/10.txt", include_str!("starter/bible/esther/10.txt")),
    ("data/pages/bible/esther/start.txt", include_str!("starter/bible/esther/start.txt")),
    ("data/pages/bible/job/1.txt", include_str!("starter/bible/job/1.txt")),
    ("data/pages/bible/job/2.txt", include_str!("starter/bible/job/2.txt")),
    ("data/pages/bible/job/3.txt", include_str!("starter/bible/job/3.txt")),
    ("data/pages/bible/job/4.txt", include_str!("starter/bible/job/4.txt")),
    ("data/pages/bible/job/5.txt", include_str!("starter/bible/job/5.txt")),
    ("data/pages/bible/job/6.txt", include_str!("starter/bible/job/6.txt")),
    ("data/pages/bible/job/7.txt", include_str!("starter/bible/job/7.txt")),
    ("data/pages/bible/job/8.txt", include_str!("starter/bible/job/8.txt")),
    ("data/pages/bible/job/9.txt", include_str!("starter/bible/job/9.txt")),
    ("data/pages/bible/job/10.txt", include_str!("starter/bible/job/10.txt")),
    ("data/pages/bible/job/11.txt", include_str!("starter/bible/job/11.txt")),
    ("data/pages/bible/job/12.txt", include_str!("starter/bible/job/12.txt")),
    ("data/pages/bible/job/13.txt", include_str!("starter/bible/job/13.txt")),
    ("data/pages/bible/job/14.txt", include_str!("starter/bible/job/14.txt")),
    ("data/pages/bible/job/15.txt", include_str!("starter/bible/job/15.txt")),
    ("data/pages/bible/job/16.txt", include_str!("starter/bible/job/16.txt")),
    ("data/pages/bible/job/17.txt", include_str!("starter/bible/job/17.txt")),
    ("data/pages/bible/job/18.txt", include_str!("starter/bible/job/18.txt")),
    ("data/pages/bible/job/19.txt", include_str!("starter/bible/job/19.txt")),
    ("data/pages/bible/job/20.txt", include_str!("starter/bible/job/20.txt")),
    ("data/pages/bible/job/21.txt", include_str!("starter/bible/job/21.txt")),
    ("data/pages/bible/job/22.txt", include_str!("starter/bible/job/22.txt")),
    ("data/pages/bible/job/23.txt", include_str!("starter/bible/job/23.txt")),
    ("data/pages/bible/job/24.txt", include_str!("starter/bible/job/24.txt")),
    ("data/pages/bible/job/25.txt", include_str!("starter/bible/job/25.txt")),
    ("data/pages/bible/job/26.txt", include_str!("starter/bible/job/26.txt")),
    ("data/pages/bible/job/27.txt", include_str!("starter/bible/job/27.txt")),
    ("data/pages/bible/job/28.txt", include_str!("starter/bible/job/28.txt")),
    ("data/pages/bible/job/29.txt", include_str!("starter/bible/job/29.txt")),
    ("data/pages/bible/job/30.txt", include_str!("starter/bible/job/30.txt")),
    ("data/pages/bible/job/31.txt", include_str!("starter/bible/job/31.txt")),
    ("data/pages/bible/job/32.txt", include_str!("starter/bible/job/32.txt")),
    ("data/pages/bible/job/33.txt", include_str!("starter/bible/job/33.txt")),
    ("data/pages/bible/job/34.txt", include_str!("starter/bible/job/34.txt")),
    ("data/pages/bible/job/35.txt", include_str!("starter/bible/job/35.txt")),
    ("data/pages/bible/job/36.txt", include_str!("starter/bible/job/36.txt")),
    ("data/pages/bible/job/37.txt", include_str!("starter/bible/job/37.txt")),
    ("data/pages/bible/job/38.txt", include_str!("starter/bible/job/38.txt")),
    ("data/pages/bible/job/39.txt", include_str!("starter/bible/job/39.txt")),
    ("data/pages/bible/job/40.txt", include_str!("starter/bible/job/40.txt")),
    ("data/pages/bible/job/41.txt", include_str!("starter/bible/job/41.txt")),
    ("data/pages/bible/job/42.txt", include_str!("starter/bible/job/42.txt")),
    ("data/pages/bible/job/start.txt", include_str!("starter/bible/job/start.txt")),
    ("data/pages/bible/psalms/1.txt", include_str!("starter/bible/psalms/1.txt")),
    ("data/pages/bible/psalms/2.txt", include_str!("starter/bible/psalms/2.txt")),
    ("data/pages/bible/psalms/3.txt", include_str!("starter/bible/psalms/3.txt")),
    ("data/pages/bible/psalms/4.txt", include_str!("starter/bible/psalms/4.txt")),
    ("data/pages/bible/psalms/5.txt", include_str!("starter/bible/psalms/5.txt")),
    ("data/pages/bible/psalms/6.txt", include_str!("starter/bible/psalms/6.txt")),
    ("data/pages/bible/psalms/7.txt", include_str!("starter/bible/psalms/7.txt")),
    ("data/pages/bible/psalms/8.txt", include_str!("starter/bible/psalms/8.txt")),
    ("data/pages/bible/psalms/9.txt", include_str!("starter/bible/psalms/9.txt")),
    ("data/pages/bible/psalms/10.txt", include_str!("starter/bible/psalms/10.txt")),
    ("data/pages/bible/psalms/11.txt", include_str!("starter/bible/psalms/11.txt")),
    ("data/pages/bible/psalms/12.txt", include_str!("starter/bible/psalms/12.txt")),
    ("data/pages/bible/psalms/13.txt", include_str!("starter/bible/psalms/13.txt")),
    ("data/pages/bible/psalms/14.txt", include_str!("starter/bible/psalms/14.txt")),
    ("data/pages/bible/psalms/15.txt", include_str!("starter/bible/psalms/15.txt")),
    ("data/pages/bible/psalms/16.txt", include_str!("starter/bible/psalms/16.txt")),
    ("data/pages/bible/psalms/17.txt", include_str!("starter/bible/psalms/17.txt")),
    ("data/pages/bible/psalms/18.txt", include_str!("starter/bible/psalms/18.txt")),
    ("data/pages/bible/psalms/19.txt", include_str!("starter/bible/psalms/19.txt")),
    ("data/pages/bible/psalms/20.txt", include_str!("starter/bible/psalms/20.txt")),
    ("data/pages/bible/psalms/21.txt", include_str!("starter/bible/psalms/21.txt")),
    ("data/pages/bible/psalms/22.txt", include_str!("starter/bible/psalms/22.txt")),
    ("data/pages/bible/psalms/23.txt", include_str!("starter/bible/psalms/23.txt")),
    ("data/pages/bible/psalms/24.txt", include_str!("starter/bible/psalms/24.txt")),
    ("data/pages/bible/psalms/25.txt", include_str!("starter/bible/psalms/25.txt")),
    ("data/pages/bible/psalms/26.txt", include_str!("starter/bible/psalms/26.txt")),
    ("data/pages/bible/psalms/27.txt", include_str!("starter/bible/psalms/27.txt")),
    ("data/pages/bible/psalms/28.txt", include_str!("starter/bible/psalms/28.txt")),
    ("data/pages/bible/psalms/29.txt", include_str!("starter/bible/psalms/29.txt")),
    ("data/pages/bible/psalms/30.txt", include_str!("starter/bible/psalms/30.txt")),
    ("data/pages/bible/psalms/31.txt", include_str!("starter/bible/psalms/31.txt")),
    ("data/pages/bible/psalms/32.txt", include_str!("starter/bible/psalms/32.txt")),
    ("data/pages/bible/psalms/33.txt", include_str!("starter/bible/psalms/33.txt")),
    ("data/pages/bible/psalms/34.txt", include_str!("starter/bible/psalms/34.txt")),
    ("data/pages/bible/psalms/35.txt", include_str!("starter/bible/psalms/35.txt")),
    ("data/pages/bible/psalms/36.txt", include_str!("starter/bible/psalms/36.txt")),
    ("data/pages/bible/psalms/37.txt", include_str!("starter/bible/psalms/37.txt")),
    ("data/pages/bible/psalms/38.txt", include_str!("starter/bible/psalms/38.txt")),
    ("data/pages/bible/psalms/39.txt", include_str!("starter/bible/psalms/39.txt")),
    ("data/pages/bible/psalms/40.txt", include_str!("starter/bible/psalms/40.txt")),
    ("data/pages/bible/psalms/41.txt", include_str!("starter/bible/psalms/41.txt")),
    ("data/pages/bible/psalms/42.txt", include_str!("starter/bible/psalms/42.txt")),
    ("data/pages/bible/psalms/43.txt", include_str!("starter/bible/psalms/43.txt")),
    ("data/pages/bible/psalms/44.txt", include_str!("starter/bible/psalms/44.txt")),
    ("data/pages/bible/psalms/45.txt", include_str!("starter/bible/psalms/45.txt")),
    ("data/pages/bible/psalms/46.txt", include_str!("starter/bible/psalms/46.txt")),
    ("data/pages/bible/psalms/47.txt", include_str!("starter/bible/psalms/47.txt")),
    ("data/pages/bible/psalms/48.txt", include_str!("starter/bible/psalms/48.txt")),
    ("data/pages/bible/psalms/49.txt", include_str!("starter/bible/psalms/49.txt")),
    ("data/pages/bible/psalms/50.txt", include_str!("starter/bible/psalms/50.txt")),
    ("data/pages/bible/psalms/51.txt", include_str!("starter/bible/psalms/51.txt")),
    ("data/pages/bible/psalms/52.txt", include_str!("starter/bible/psalms/52.txt")),
    ("data/pages/bible/psalms/53.txt", include_str!("starter/bible/psalms/53.txt")),
    ("data/pages/bible/psalms/54.txt", include_str!("starter/bible/psalms/54.txt")),
    ("data/pages/bible/psalms/55.txt", include_str!("starter/bible/psalms/55.txt")),
    ("data/pages/bible/psalms/56.txt", include_str!("starter/bible/psalms/56.txt")),
    ("data/pages/bible/psalms/57.txt", include_str!("starter/bible/psalms/57.txt")),
    ("data/pages/bible/psalms/58.txt", include_str!("starter/bible/psalms/58.txt")),
    ("data/pages/bible/psalms/59.txt", include_str!("starter/bible/psalms/59.txt")),
    ("data/pages/bible/psalms/60.txt", include_str!("starter/bible/psalms/60.txt")),
    ("data/pages/bible/psalms/61.txt", include_str!("starter/bible/psalms/61.txt")),
    ("data/pages/bible/psalms/62.txt", include_str!("starter/bible/psalms/62.txt")),
    ("data/pages/bible/psalms/63.txt", include_str!("starter/bible/psalms/63.txt")),
    ("data/pages/bible/psalms/64.txt", include_str!("starter/bible/psalms/64.txt")),
    ("data/pages/bible/psalms/65.txt", include_str!("starter/bible/psalms/65.txt")),
    ("data/pages/bible/psalms/66.txt", include_str!("starter/bible/psalms/66.txt")),
    ("data/pages/bible/psalms/67.txt", include_str!("starter/bible/psalms/67.txt")),
    ("data/pages/bible/psalms/68.txt", include_str!("starter/bible/psalms/68.txt")),
    ("data/pages/bible/psalms/69.txt", include_str!("starter/bible/psalms/69.txt")),
    ("data/pages/bible/psalms/70.txt", include_str!("starter/bible/psalms/70.txt")),
    ("data/pages/bible/psalms/71.txt", include_str!("starter/bible/psalms/71.txt")),
    ("data/pages/bible/psalms/72.txt", include_str!("starter/bible/psalms/72.txt")),
    ("data/pages/bible/psalms/73.txt", include_str!("starter/bible/psalms/73.txt")),
    ("data/pages/bible/psalms/74.txt", include_str!("starter/bible/psalms/74.txt")),
    ("data/pages/bible/psalms/75.txt", include_str!("starter/bible/psalms/75.txt")),
    ("data/pages/bible/psalms/76.txt", include_str!("starter/bible/psalms/76.txt")),
    ("data/pages/bible/psalms/77.txt", include_str!("starter/bible/psalms/77.txt")),
    ("data/pages/bible/psalms/78.txt", include_str!("starter/bible/psalms/78.txt")),
    ("data/pages/bible/psalms/79.txt", include_str!("starter/bible/psalms/79.txt")),
    ("data/pages/bible/psalms/80.txt", include_str!("starter/bible/psalms/80.txt")),
    ("data/pages/bible/psalms/81.txt", include_str!("starter/bible/psalms/81.txt")),
    ("data/pages/bible/psalms/82.txt", include_str!("starter/bible/psalms/82.txt")),
    ("data/pages/bible/psalms/83.txt", include_str!("starter/bible/psalms/83.txt")),
    ("data/pages/bible/psalms/84.txt", include_str!("starter/bible/psalms/84.txt")),
    ("data/pages/bible/psalms/85.txt", include_str!("starter/bible/psalms/85.txt")),
    ("data/pages/bible/psalms/86.txt", include_str!("starter/bible/psalms/86.txt")),
    ("data/pages/bible/psalms/87.txt", include_str!("starter/bible/psalms/87.txt")),
    ("data/pages/bible/psalms/88.txt", include_str!("starter/bible/psalms/88.txt")),
    ("data/pages/bible/psalms/89.txt", include_str!("starter/bible/psalms/89.txt")),
    ("data/pages/bible/psalms/90.txt", include_str!("starter/bible/psalms/90.txt")),
    ("data/pages/bible/psalms/91.txt", include_str!("starter/bible/psalms/91.txt")),
    ("data/pages/bible/psalms/92.txt", include_str!("starter/bible/psalms/92.txt")),
    ("data/pages/bible/psalms/93.txt", include_str!("starter/bible/psalms/93.txt")),
    ("data/pages/bible/psalms/94.txt", include_str!("starter/bible/psalms/94.txt")),
    ("data/pages/bible/psalms/95.txt", include_str!("starter/bible/psalms/95.txt")),
    ("data/pages/bible/psalms/96.txt", include_str!("starter/bible/psalms/96.txt")),
    ("data/pages/bible/psalms/97.txt", include_str!("starter/bible/psalms/97.txt")),
    ("data/pages/bible/psalms/98.txt", include_str!("starter/bible/psalms/98.txt")),
    ("data/pages/bible/psalms/99.txt", include_str!("starter/bible/psalms/99.txt")),
    ("data/pages/bible/psalms/100.txt", include_str!("starter/bible/psalms/100.txt")),
    ("data/pages/bible/psalms/101.txt", include_str!("starter/bible/psalms/101.txt")),
    ("data/pages/bible/psalms/102.txt", include_str!("starter/bible/psalms/102.txt")),
    ("data/pages/bible/psalms/103.txt", include_str!("starter/bible/psalms/103.txt")),
    ("data/pages/bible/psalms/104.txt", include_str!("starter/bible/psalms/104.txt")),
    ("data/pages/bible/psalms/105.txt", include_str!("starter/bible/psalms/105.txt")),
    ("data/pages/bible/psalms/106.txt", include_str!("starter/bible/psalms/106.txt")),
    ("data/pages/bible/psalms/107.txt", include_str!("starter/bible/psalms/107.txt")),
    ("data/pages/bible/psalms/108.txt", include_str!("starter/bible/psalms/108.txt")),
    ("data/pages/bible/psalms/109.txt", include_str!("starter/bible/psalms/109.txt")),
    ("data/pages/bible/psalms/110.txt", include_str!("starter/bible/psalms/110.txt")),
    ("data/pages/bible/psalms/111.txt", include_str!("starter/bible/psalms/111.txt")),
    ("data/pages/bible/psalms/112.txt", include_str!("starter/bible/psalms/112.txt")),
    ("data/pages/bible/psalms/113.txt", include_str!("starter/bible/psalms/113.txt")),
    ("data/pages/bible/psalms/114.txt", include_str!("starter/bible/psalms/114.txt")),
    ("data/pages/bible/psalms/115.txt", include_str!("starter/bible/psalms/115.txt")),
    ("data/pages/bible/psalms/116.txt", include_str!("starter/bible/psalms/116.txt")),
    ("data/pages/bible/psalms/117.txt", include_str!("starter/bible/psalms/117.txt")),
    ("data/pages/bible/psalms/118.txt", include_str!("starter/bible/psalms/118.txt")),
    ("data/pages/bible/psalms/119.txt", include_str!("starter/bible/psalms/119.txt")),
    ("data/pages/bible/psalms/120.txt", include_str!("starter/bible/psalms/120.txt")),
    ("data/pages/bible/psalms/121.txt", include_str!("starter/bible/psalms/121.txt")),
    ("data/pages/bible/psalms/122.txt", include_str!("starter/bible/psalms/122.txt")),
    ("data/pages/bible/psalms/123.txt", include_str!("starter/bible/psalms/123.txt")),
    ("data/pages/bible/psalms/124.txt", include_str!("starter/bible/psalms/124.txt")),
    ("data/pages/bible/psalms/125.txt", include_str!("starter/bible/psalms/125.txt")),
    ("data/pages/bible/psalms/126.txt", include_str!("starter/bible/psalms/126.txt")),
    ("data/pages/bible/psalms/127.txt", include_str!("starter/bible/psalms/127.txt")),
    ("data/pages/bible/psalms/128.txt", include_str!("starter/bible/psalms/128.txt")),
    ("data/pages/bible/psalms/129.txt", include_str!("starter/bible/psalms/129.txt")),
    ("data/pages/bible/psalms/130.txt", include_str!("starter/bible/psalms/130.txt")),
    ("data/pages/bible/psalms/131.txt", include_str!("starter/bible/psalms/131.txt")),
    ("data/pages/bible/psalms/132.txt", include_str!("starter/bible/psalms/132.txt")),
    ("data/pages/bible/psalms/133.txt", include_str!("starter/bible/psalms/133.txt")),
    ("data/pages/bible/psalms/134.txt", include_str!("starter/bible/psalms/134.txt")),
    ("data/pages/bible/psalms/135.txt", include_str!("starter/bible/psalms/135.txt")),
    ("data/pages/bible/psalms/136.txt", include_str!("starter/bible/psalms/136.txt")),
    ("data/pages/bible/psalms/137.txt", include_str!("starter/bible/psalms/137.txt")),
    ("data/pages/bible/psalms/138.txt", include_str!("starter/bible/psalms/138.txt")),
    ("data/pages/bible/psalms/139.txt", include_str!("starter/bible/psalms/139.txt")),
    ("data/pages/bible/psalms/140.txt", include_str!("starter/bible/psalms/140.txt")),
    ("data/pages/bible/psalms/141.txt", include_str!("starter/bible/psalms/141.txt")),
    ("data/pages/bible/psalms/142.txt", include_str!("starter/bible/psalms/142.txt")),
    ("data/pages/bible/psalms/143.txt", include_str!("starter/bible/psalms/143.txt")),
    ("data/pages/bible/psalms/144.txt", include_str!("starter/bible/psalms/144.txt")),
    ("data/pages/bible/psalms/145.txt", include_str!("starter/bible/psalms/145.txt")),
    ("data/pages/bible/psalms/146.txt", include_str!("starter/bible/psalms/146.txt")),
    ("data/pages/bible/psalms/147.txt", include_str!("starter/bible/psalms/147.txt")),
    ("data/pages/bible/psalms/148.txt", include_str!("starter/bible/psalms/148.txt")),
    ("data/pages/bible/psalms/149.txt", include_str!("starter/bible/psalms/149.txt")),
    ("data/pages/bible/psalms/150.txt", include_str!("starter/bible/psalms/150.txt")),
    ("data/pages/bible/psalms/start.txt", include_str!("starter/bible/psalms/start.txt")),
    ("data/pages/bible/proverbs/1.txt", include_str!("starter/bible/proverbs/1.txt")),
    ("data/pages/bible/proverbs/2.txt", include_str!("starter/bible/proverbs/2.txt")),
    ("data/pages/bible/proverbs/3.txt", include_str!("starter/bible/proverbs/3.txt")),
    ("data/pages/bible/proverbs/4.txt", include_str!("starter/bible/proverbs/4.txt")),
    ("data/pages/bible/proverbs/5.txt", include_str!("starter/bible/proverbs/5.txt")),
    ("data/pages/bible/proverbs/6.txt", include_str!("starter/bible/proverbs/6.txt")),
    ("data/pages/bible/proverbs/7.txt", include_str!("starter/bible/proverbs/7.txt")),
    ("data/pages/bible/proverbs/8.txt", include_str!("starter/bible/proverbs/8.txt")),
    ("data/pages/bible/proverbs/9.txt", include_str!("starter/bible/proverbs/9.txt")),
    ("data/pages/bible/proverbs/10.txt", include_str!("starter/bible/proverbs/10.txt")),
    ("data/pages/bible/proverbs/11.txt", include_str!("starter/bible/proverbs/11.txt")),
    ("data/pages/bible/proverbs/12.txt", include_str!("starter/bible/proverbs/12.txt")),
    ("data/pages/bible/proverbs/13.txt", include_str!("starter/bible/proverbs/13.txt")),
    ("data/pages/bible/proverbs/14.txt", include_str!("starter/bible/proverbs/14.txt")),
    ("data/pages/bible/proverbs/15.txt", include_str!("starter/bible/proverbs/15.txt")),
    ("data/pages/bible/proverbs/16.txt", include_str!("starter/bible/proverbs/16.txt")),
    ("data/pages/bible/proverbs/17.txt", include_str!("starter/bible/proverbs/17.txt")),
    ("data/pages/bible/proverbs/18.txt", include_str!("starter/bible/proverbs/18.txt")),
    ("data/pages/bible/proverbs/19.txt", include_str!("starter/bible/proverbs/19.txt")),
    ("data/pages/bible/proverbs/20.txt", include_str!("starter/bible/proverbs/20.txt")),
    ("data/pages/bible/proverbs/21.txt", include_str!("starter/bible/proverbs/21.txt")),
    ("data/pages/bible/proverbs/22.txt", include_str!("starter/bible/proverbs/22.txt")),
    ("data/pages/bible/proverbs/23.txt", include_str!("starter/bible/proverbs/23.txt")),
    ("data/pages/bible/proverbs/24.txt", include_str!("starter/bible/proverbs/24.txt")),
    ("data/pages/bible/proverbs/25.txt", include_str!("starter/bible/proverbs/25.txt")),
    ("data/pages/bible/proverbs/26.txt", include_str!("starter/bible/proverbs/26.txt")),
    ("data/pages/bible/proverbs/27.txt", include_str!("starter/bible/proverbs/27.txt")),
    ("data/pages/bible/proverbs/28.txt", include_str!("starter/bible/proverbs/28.txt")),
    ("data/pages/bible/proverbs/29.txt", include_str!("starter/bible/proverbs/29.txt")),
    ("data/pages/bible/proverbs/30.txt", include_str!("starter/bible/proverbs/30.txt")),
    ("data/pages/bible/proverbs/31.txt", include_str!("starter/bible/proverbs/31.txt")),
    ("data/pages/bible/proverbs/start.txt", include_str!("starter/bible/proverbs/start.txt")),
    ("data/pages/bible/ecclesiastes/1.txt", include_str!("starter/bible/ecclesiastes/1.txt")),
    ("data/pages/bible/ecclesiastes/2.txt", include_str!("starter/bible/ecclesiastes/2.txt")),
    ("data/pages/bible/ecclesiastes/3.txt", include_str!("starter/bible/ecclesiastes/3.txt")),
    ("data/pages/bible/ecclesiastes/4.txt", include_str!("starter/bible/ecclesiastes/4.txt")),
    ("data/pages/bible/ecclesiastes/5.txt", include_str!("starter/bible/ecclesiastes/5.txt")),
    ("data/pages/bible/ecclesiastes/6.txt", include_str!("starter/bible/ecclesiastes/6.txt")),
    ("data/pages/bible/ecclesiastes/7.txt", include_str!("starter/bible/ecclesiastes/7.txt")),
    ("data/pages/bible/ecclesiastes/8.txt", include_str!("starter/bible/ecclesiastes/8.txt")),
    ("data/pages/bible/ecclesiastes/9.txt", include_str!("starter/bible/ecclesiastes/9.txt")),
    ("data/pages/bible/ecclesiastes/10.txt", include_str!("starter/bible/ecclesiastes/10.txt")),
    ("data/pages/bible/ecclesiastes/11.txt", include_str!("starter/bible/ecclesiastes/11.txt")),
    ("data/pages/bible/ecclesiastes/12.txt", include_str!("starter/bible/ecclesiastes/12.txt")),
    ("data/pages/bible/ecclesiastes/start.txt", include_str!("starter/bible/ecclesiastes/start.txt")),
    ("data/pages/bible/song_of_solomon/1.txt", include_str!("starter/bible/song_of_solomon/1.txt")),
    ("data/pages/bible/song_of_solomon/2.txt", include_str!("starter/bible/song_of_solomon/2.txt")),
    ("data/pages/bible/song_of_solomon/3.txt", include_str!("starter/bible/song_of_solomon/3.txt")),
    ("data/pages/bible/song_of_solomon/4.txt", include_str!("starter/bible/song_of_solomon/4.txt")),
    ("data/pages/bible/song_of_solomon/5.txt", include_str!("starter/bible/song_of_solomon/5.txt")),
    ("data/pages/bible/song_of_solomon/6.txt", include_str!("starter/bible/song_of_solomon/6.txt")),
    ("data/pages/bible/song_of_solomon/7.txt", include_str!("starter/bible/song_of_solomon/7.txt")),
    ("data/pages/bible/song_of_solomon/8.txt", include_str!("starter/bible/song_of_solomon/8.txt")),
    ("data/pages/bible/song_of_solomon/start.txt", include_str!("starter/bible/song_of_solomon/start.txt")),
    ("data/pages/bible/isaiah/1.txt", include_str!("starter/bible/isaiah/1.txt")),
    ("data/pages/bible/isaiah/2.txt", include_str!("starter/bible/isaiah/2.txt")),
    ("data/pages/bible/isaiah/3.txt", include_str!("starter/bible/isaiah/3.txt")),
    ("data/pages/bible/isaiah/4.txt", include_str!("starter/bible/isaiah/4.txt")),
    ("data/pages/bible/isaiah/5.txt", include_str!("starter/bible/isaiah/5.txt")),
    ("data/pages/bible/isaiah/6.txt", include_str!("starter/bible/isaiah/6.txt")),
    ("data/pages/bible/isaiah/7.txt", include_str!("starter/bible/isaiah/7.txt")),
    ("data/pages/bible/isaiah/8.txt", include_str!("starter/bible/isaiah/8.txt")),
    ("data/pages/bible/isaiah/9.txt", include_str!("starter/bible/isaiah/9.txt")),
    ("data/pages/bible/isaiah/10.txt", include_str!("starter/bible/isaiah/10.txt")),
    ("data/pages/bible/isaiah/11.txt", include_str!("starter/bible/isaiah/11.txt")),
    ("data/pages/bible/isaiah/12.txt", include_str!("starter/bible/isaiah/12.txt")),
    ("data/pages/bible/isaiah/13.txt", include_str!("starter/bible/isaiah/13.txt")),
    ("data/pages/bible/isaiah/14.txt", include_str!("starter/bible/isaiah/14.txt")),
    ("data/pages/bible/isaiah/15.txt", include_str!("starter/bible/isaiah/15.txt")),
    ("data/pages/bible/isaiah/16.txt", include_str!("starter/bible/isaiah/16.txt")),
    ("data/pages/bible/isaiah/17.txt", include_str!("starter/bible/isaiah/17.txt")),
    ("data/pages/bible/isaiah/18.txt", include_str!("starter/bible/isaiah/18.txt")),
    ("data/pages/bible/isaiah/19.txt", include_str!("starter/bible/isaiah/19.txt")),
    ("data/pages/bible/isaiah/20.txt", include_str!("starter/bible/isaiah/20.txt")),
    ("data/pages/bible/isaiah/21.txt", include_str!("starter/bible/isaiah/21.txt")),
    ("data/pages/bible/isaiah/22.txt", include_str!("starter/bible/isaiah/22.txt")),
    ("data/pages/bible/isaiah/23.txt", include_str!("starter/bible/isaiah/23.txt")),
    ("data/pages/bible/isaiah/24.txt", include_str!("starter/bible/isaiah/24.txt")),
    ("data/pages/bible/isaiah/25.txt", include_str!("starter/bible/isaiah/25.txt")),
    ("data/pages/bible/isaiah/26.txt", include_str!("starter/bible/isaiah/26.txt")),
    ("data/pages/bible/isaiah/27.txt", include_str!("starter/bible/isaiah/27.txt")),
    ("data/pages/bible/isaiah/28.txt", include_str!("starter/bible/isaiah/28.txt")),
    ("data/pages/bible/isaiah/29.txt", include_str!("starter/bible/isaiah/29.txt")),
    ("data/pages/bible/isaiah/30.txt", include_str!("starter/bible/isaiah/30.txt")),
    ("data/pages/bible/isaiah/31.txt", include_str!("starter/bible/isaiah/31.txt")),
    ("data/pages/bible/isaiah/32.txt", include_str!("starter/bible/isaiah/32.txt")),
    ("data/pages/bible/isaiah/33.txt", include_str!("starter/bible/isaiah/33.txt")),
    ("data/pages/bible/isaiah/34.txt", include_str!("starter/bible/isaiah/34.txt")),
    ("data/pages/bible/isaiah/35.txt", include_str!("starter/bible/isaiah/35.txt")),
    ("data/pages/bible/isaiah/36.txt", include_str!("starter/bible/isaiah/36.txt")),
    ("data/pages/bible/isaiah/37.txt", include_str!("starter/bible/isaiah/37.txt")),
    ("data/pages/bible/isaiah/38.txt", include_str!("starter/bible/isaiah/38.txt")),
    ("data/pages/bible/isaiah/39.txt", include_str!("starter/bible/isaiah/39.txt")),
    ("data/pages/bible/isaiah/40.txt", include_str!("starter/bible/isaiah/40.txt")),
    ("data/pages/bible/isaiah/41.txt", include_str!("starter/bible/isaiah/41.txt")),
    ("data/pages/bible/isaiah/42.txt", include_str!("starter/bible/isaiah/42.txt")),
    ("data/pages/bible/isaiah/43.txt", include_str!("starter/bible/isaiah/43.txt")),
    ("data/pages/bible/isaiah/44.txt", include_str!("starter/bible/isaiah/44.txt")),
    ("data/pages/bible/isaiah/45.txt", include_str!("starter/bible/isaiah/45.txt")),
    ("data/pages/bible/isaiah/46.txt", include_str!("starter/bible/isaiah/46.txt")),
    ("data/pages/bible/isaiah/47.txt", include_str!("starter/bible/isaiah/47.txt")),
    ("data/pages/bible/isaiah/48.txt", include_str!("starter/bible/isaiah/48.txt")),
    ("data/pages/bible/isaiah/49.txt", include_str!("starter/bible/isaiah/49.txt")),
    ("data/pages/bible/isaiah/50.txt", include_str!("starter/bible/isaiah/50.txt")),
    ("data/pages/bible/isaiah/51.txt", include_str!("starter/bible/isaiah/51.txt")),
    ("data/pages/bible/isaiah/52.txt", include_str!("starter/bible/isaiah/52.txt")),
    ("data/pages/bible/isaiah/53.txt", include_str!("starter/bible/isaiah/53.txt")),
    ("data/pages/bible/isaiah/54.txt", include_str!("starter/bible/isaiah/54.txt")),
    ("data/pages/bible/isaiah/55.txt", include_str!("starter/bible/isaiah/55.txt")),
    ("data/pages/bible/isaiah/56.txt", include_str!("starter/bible/isaiah/56.txt")),
    ("data/pages/bible/isaiah/57.txt", include_str!("starter/bible/isaiah/57.txt")),
    ("data/pages/bible/isaiah/58.txt", include_str!("starter/bible/isaiah/58.txt")),
    ("data/pages/bible/isaiah/59.txt", include_str!("starter/bible/isaiah/59.txt")),
    ("data/pages/bible/isaiah/60.txt", include_str!("starter/bible/isaiah/60.txt")),
    ("data/pages/bible/isaiah/61.txt", include_str!("starter/bible/isaiah/61.txt")),
    ("data/pages/bible/isaiah/62.txt", include_str!("starter/bible/isaiah/62.txt")),
    ("data/pages/bible/isaiah/63.txt", include_str!("starter/bible/isaiah/63.txt")),
    ("data/pages/bible/isaiah/64.txt", include_str!("starter/bible/isaiah/64.txt")),
    ("data/pages/bible/isaiah/65.txt", include_str!("starter/bible/isaiah/65.txt")),
    ("data/pages/bible/isaiah/66.txt", include_str!("starter/bible/isaiah/66.txt")),
    ("data/pages/bible/isaiah/start.txt", include_str!("starter/bible/isaiah/start.txt")),
    ("data/pages/bible/jeremiah/1.txt", include_str!("starter/bible/jeremiah/1.txt")),
    ("data/pages/bible/jeremiah/2.txt", include_str!("starter/bible/jeremiah/2.txt")),
    ("data/pages/bible/jeremiah/3.txt", include_str!("starter/bible/jeremiah/3.txt")),
    ("data/pages/bible/jeremiah/4.txt", include_str!("starter/bible/jeremiah/4.txt")),
    ("data/pages/bible/jeremiah/5.txt", include_str!("starter/bible/jeremiah/5.txt")),
    ("data/pages/bible/jeremiah/6.txt", include_str!("starter/bible/jeremiah/6.txt")),
    ("data/pages/bible/jeremiah/7.txt", include_str!("starter/bible/jeremiah/7.txt")),
    ("data/pages/bible/jeremiah/8.txt", include_str!("starter/bible/jeremiah/8.txt")),
    ("data/pages/bible/jeremiah/9.txt", include_str!("starter/bible/jeremiah/9.txt")),
    ("data/pages/bible/jeremiah/10.txt", include_str!("starter/bible/jeremiah/10.txt")),
    ("data/pages/bible/jeremiah/11.txt", include_str!("starter/bible/jeremiah/11.txt")),
    ("data/pages/bible/jeremiah/12.txt", include_str!("starter/bible/jeremiah/12.txt")),
    ("data/pages/bible/jeremiah/13.txt", include_str!("starter/bible/jeremiah/13.txt")),
    ("data/pages/bible/jeremiah/14.txt", include_str!("starter/bible/jeremiah/14.txt")),
    ("data/pages/bible/jeremiah/15.txt", include_str!("starter/bible/jeremiah/15.txt")),
    ("data/pages/bible/jeremiah/16.txt", include_str!("starter/bible/jeremiah/16.txt")),
    ("data/pages/bible/jeremiah/17.txt", include_str!("starter/bible/jeremiah/17.txt")),
    ("data/pages/bible/jeremiah/18.txt", include_str!("starter/bible/jeremiah/18.txt")),
    ("data/pages/bible/jeremiah/19.txt", include_str!("starter/bible/jeremiah/19.txt")),
    ("data/pages/bible/jeremiah/20.txt", include_str!("starter/bible/jeremiah/20.txt")),
    ("data/pages/bible/jeremiah/21.txt", include_str!("starter/bible/jeremiah/21.txt")),
    ("data/pages/bible/jeremiah/22.txt", include_str!("starter/bible/jeremiah/22.txt")),
    ("data/pages/bible/jeremiah/23.txt", include_str!("starter/bible/jeremiah/23.txt")),
    ("data/pages/bible/jeremiah/24.txt", include_str!("starter/bible/jeremiah/24.txt")),
    ("data/pages/bible/jeremiah/25.txt", include_str!("starter/bible/jeremiah/25.txt")),
    ("data/pages/bible/jeremiah/26.txt", include_str!("starter/bible/jeremiah/26.txt")),
    ("data/pages/bible/jeremiah/27.txt", include_str!("starter/bible/jeremiah/27.txt")),
    ("data/pages/bible/jeremiah/28.txt", include_str!("starter/bible/jeremiah/28.txt")),
    ("data/pages/bible/jeremiah/29.txt", include_str!("starter/bible/jeremiah/29.txt")),
    ("data/pages/bible/jeremiah/30.txt", include_str!("starter/bible/jeremiah/30.txt")),
    ("data/pages/bible/jeremiah/31.txt", include_str!("starter/bible/jeremiah/31.txt")),
    ("data/pages/bible/jeremiah/32.txt", include_str!("starter/bible/jeremiah/32.txt")),
    ("data/pages/bible/jeremiah/33.txt", include_str!("starter/bible/jeremiah/33.txt")),
    ("data/pages/bible/jeremiah/34.txt", include_str!("starter/bible/jeremiah/34.txt")),
    ("data/pages/bible/jeremiah/35.txt", include_str!("starter/bible/jeremiah/35.txt")),
    ("data/pages/bible/jeremiah/36.txt", include_str!("starter/bible/jeremiah/36.txt")),
    ("data/pages/bible/jeremiah/37.txt", include_str!("starter/bible/jeremiah/37.txt")),
    ("data/pages/bible/jeremiah/38.txt", include_str!("starter/bible/jeremiah/38.txt")),
    ("data/pages/bible/jeremiah/39.txt", include_str!("starter/bible/jeremiah/39.txt")),
    ("data/pages/bible/jeremiah/40.txt", include_str!("starter/bible/jeremiah/40.txt")),
    ("data/pages/bible/jeremiah/41.txt", include_str!("starter/bible/jeremiah/41.txt")),
    ("data/pages/bible/jeremiah/42.txt", include_str!("starter/bible/jeremiah/42.txt")),
    ("data/pages/bible/jeremiah/43.txt", include_str!("starter/bible/jeremiah/43.txt")),
    ("data/pages/bible/jeremiah/44.txt", include_str!("starter/bible/jeremiah/44.txt")),
    ("data/pages/bible/jeremiah/45.txt", include_str!("starter/bible/jeremiah/45.txt")),
    ("data/pages/bible/jeremiah/46.txt", include_str!("starter/bible/jeremiah/46.txt")),
    ("data/pages/bible/jeremiah/47.txt", include_str!("starter/bible/jeremiah/47.txt")),
    ("data/pages/bible/jeremiah/48.txt", include_str!("starter/bible/jeremiah/48.txt")),
    ("data/pages/bible/jeremiah/49.txt", include_str!("starter/bible/jeremiah/49.txt")),
    ("data/pages/bible/jeremiah/50.txt", include_str!("starter/bible/jeremiah/50.txt")),
    ("data/pages/bible/jeremiah/51.txt", include_str!("starter/bible/jeremiah/51.txt")),
    ("data/pages/bible/jeremiah/52.txt", include_str!("starter/bible/jeremiah/52.txt")),
    ("data/pages/bible/jeremiah/start.txt", include_str!("starter/bible/jeremiah/start.txt")),
    ("data/pages/bible/lamentations/1.txt", include_str!("starter/bible/lamentations/1.txt")),
    ("data/pages/bible/lamentations/2.txt", include_str!("starter/bible/lamentations/2.txt")),
    ("data/pages/bible/lamentations/3.txt", include_str!("starter/bible/lamentations/3.txt")),
    ("data/pages/bible/lamentations/4.txt", include_str!("starter/bible/lamentations/4.txt")),
    ("data/pages/bible/lamentations/5.txt", include_str!("starter/bible/lamentations/5.txt")),
    ("data/pages/bible/lamentations/start.txt", include_str!("starter/bible/lamentations/start.txt")),
    ("data/pages/bible/ezekiel/1.txt", include_str!("starter/bible/ezekiel/1.txt")),
    ("data/pages/bible/ezekiel/2.txt", include_str!("starter/bible/ezekiel/2.txt")),
    ("data/pages/bible/ezekiel/3.txt", include_str!("starter/bible/ezekiel/3.txt")),
    ("data/pages/bible/ezekiel/4.txt", include_str!("starter/bible/ezekiel/4.txt")),
    ("data/pages/bible/ezekiel/5.txt", include_str!("starter/bible/ezekiel/5.txt")),
    ("data/pages/bible/ezekiel/6.txt", include_str!("starter/bible/ezekiel/6.txt")),
    ("data/pages/bible/ezekiel/7.txt", include_str!("starter/bible/ezekiel/7.txt")),
    ("data/pages/bible/ezekiel/8.txt", include_str!("starter/bible/ezekiel/8.txt")),
    ("data/pages/bible/ezekiel/9.txt", include_str!("starter/bible/ezekiel/9.txt")),
    ("data/pages/bible/ezekiel/10.txt", include_str!("starter/bible/ezekiel/10.txt")),
    ("data/pages/bible/ezekiel/11.txt", include_str!("starter/bible/ezekiel/11.txt")),
    ("data/pages/bible/ezekiel/12.txt", include_str!("starter/bible/ezekiel/12.txt")),
    ("data/pages/bible/ezekiel/13.txt", include_str!("starter/bible/ezekiel/13.txt")),
    ("data/pages/bible/ezekiel/14.txt", include_str!("starter/bible/ezekiel/14.txt")),
    ("data/pages/bible/ezekiel/15.txt", include_str!("starter/bible/ezekiel/15.txt")),
    ("data/pages/bible/ezekiel/16.txt", include_str!("starter/bible/ezekiel/16.txt")),
    ("data/pages/bible/ezekiel/17.txt", include_str!("starter/bible/ezekiel/17.txt")),
    ("data/pages/bible/ezekiel/18.txt", include_str!("starter/bible/ezekiel/18.txt")),
    ("data/pages/bible/ezekiel/19.txt", include_str!("starter/bible/ezekiel/19.txt")),
    ("data/pages/bible/ezekiel/20.txt", include_str!("starter/bible/ezekiel/20.txt")),
    ("data/pages/bible/ezekiel/21.txt", include_str!("starter/bible/ezekiel/21.txt")),
    ("data/pages/bible/ezekiel/22.txt", include_str!("starter/bible/ezekiel/22.txt")),
    ("data/pages/bible/ezekiel/23.txt", include_str!("starter/bible/ezekiel/23.txt")),
    ("data/pages/bible/ezekiel/24.txt", include_str!("starter/bible/ezekiel/24.txt")),
    ("data/pages/bible/ezekiel/25.txt", include_str!("starter/bible/ezekiel/25.txt")),
    ("data/pages/bible/ezekiel/26.txt", include_str!("starter/bible/ezekiel/26.txt")),
    ("data/pages/bible/ezekiel/27.txt", include_str!("starter/bible/ezekiel/27.txt")),
    ("data/pages/bible/ezekiel/28.txt", include_str!("starter/bible/ezekiel/28.txt")),
    ("data/pages/bible/ezekiel/29.txt", include_str!("starter/bible/ezekiel/29.txt")),
    ("data/pages/bible/ezekiel/30.txt", include_str!("starter/bible/ezekiel/30.txt")),
    ("data/pages/bible/ezekiel/31.txt", include_str!("starter/bible/ezekiel/31.txt")),
    ("data/pages/bible/ezekiel/32.txt", include_str!("starter/bible/ezekiel/32.txt")),
    ("data/pages/bible/ezekiel/33.txt", include_str!("starter/bible/ezekiel/33.txt")),
    ("data/pages/bible/ezekiel/34.txt", include_str!("starter/bible/ezekiel/34.txt")),
    ("data/pages/bible/ezekiel/35.txt", include_str!("starter/bible/ezekiel/35.txt")),
    ("data/pages/bible/ezekiel/36.txt", include_str!("starter/bible/ezekiel/36.txt")),
    ("data/pages/bible/ezekiel/37.txt", include_str!("starter/bible/ezekiel/37.txt")),
    ("data/pages/bible/ezekiel/38.txt", include_str!("starter/bible/ezekiel/38.txt")),
    ("data/pages/bible/ezekiel/39.txt", include_str!("starter/bible/ezekiel/39.txt")),
    ("data/pages/bible/ezekiel/40.txt", include_str!("starter/bible/ezekiel/40.txt")),
    ("data/pages/bible/ezekiel/41.txt", include_str!("starter/bible/ezekiel/41.txt")),
    ("data/pages/bible/ezekiel/42.txt", include_str!("starter/bible/ezekiel/42.txt")),
    ("data/pages/bible/ezekiel/43.txt", include_str!("starter/bible/ezekiel/43.txt")),
    ("data/pages/bible/ezekiel/44.txt", include_str!("starter/bible/ezekiel/44.txt")),
    ("data/pages/bible/ezekiel/45.txt", include_str!("starter/bible/ezekiel/45.txt")),
    ("data/pages/bible/ezekiel/46.txt", include_str!("starter/bible/ezekiel/46.txt")),
    ("data/pages/bible/ezekiel/47.txt", include_str!("starter/bible/ezekiel/47.txt")),
    ("data/pages/bible/ezekiel/48.txt", include_str!("starter/bible/ezekiel/48.txt")),
    ("data/pages/bible/ezekiel/start.txt", include_str!("starter/bible/ezekiel/start.txt")),
    ("data/pages/bible/daniel/1.txt", include_str!("starter/bible/daniel/1.txt")),
    ("data/pages/bible/daniel/2.txt", include_str!("starter/bible/daniel/2.txt")),
    ("data/pages/bible/daniel/3.txt", include_str!("starter/bible/daniel/3.txt")),
    ("data/pages/bible/daniel/4.txt", include_str!("starter/bible/daniel/4.txt")),
    ("data/pages/bible/daniel/5.txt", include_str!("starter/bible/daniel/5.txt")),
    ("data/pages/bible/daniel/6.txt", include_str!("starter/bible/daniel/6.txt")),
    ("data/pages/bible/daniel/7.txt", include_str!("starter/bible/daniel/7.txt")),
    ("data/pages/bible/daniel/8.txt", include_str!("starter/bible/daniel/8.txt")),
    ("data/pages/bible/daniel/9.txt", include_str!("starter/bible/daniel/9.txt")),
    ("data/pages/bible/daniel/10.txt", include_str!("starter/bible/daniel/10.txt")),
    ("data/pages/bible/daniel/11.txt", include_str!("starter/bible/daniel/11.txt")),
    ("data/pages/bible/daniel/12.txt", include_str!("starter/bible/daniel/12.txt")),
    ("data/pages/bible/daniel/start.txt", include_str!("starter/bible/daniel/start.txt")),
    ("data/pages/bible/hosea/1.txt", include_str!("starter/bible/hosea/1.txt")),
    ("data/pages/bible/hosea/2.txt", include_str!("starter/bible/hosea/2.txt")),
    ("data/pages/bible/hosea/3.txt", include_str!("starter/bible/hosea/3.txt")),
    ("data/pages/bible/hosea/4.txt", include_str!("starter/bible/hosea/4.txt")),
    ("data/pages/bible/hosea/5.txt", include_str!("starter/bible/hosea/5.txt")),
    ("data/pages/bible/hosea/6.txt", include_str!("starter/bible/hosea/6.txt")),
    ("data/pages/bible/hosea/7.txt", include_str!("starter/bible/hosea/7.txt")),
    ("data/pages/bible/hosea/8.txt", include_str!("starter/bible/hosea/8.txt")),
    ("data/pages/bible/hosea/9.txt", include_str!("starter/bible/hosea/9.txt")),
    ("data/pages/bible/hosea/10.txt", include_str!("starter/bible/hosea/10.txt")),
    ("data/pages/bible/hosea/11.txt", include_str!("starter/bible/hosea/11.txt")),
    ("data/pages/bible/hosea/12.txt", include_str!("starter/bible/hosea/12.txt")),
    ("data/pages/bible/hosea/13.txt", include_str!("starter/bible/hosea/13.txt")),
    ("data/pages/bible/hosea/14.txt", include_str!("starter/bible/hosea/14.txt")),
    ("data/pages/bible/hosea/start.txt", include_str!("starter/bible/hosea/start.txt")),
    ("data/pages/bible/joel/1.txt", include_str!("starter/bible/joel/1.txt")),
    ("data/pages/bible/joel/2.txt", include_str!("starter/bible/joel/2.txt")),
    ("data/pages/bible/joel/3.txt", include_str!("starter/bible/joel/3.txt")),
    ("data/pages/bible/joel/start.txt", include_str!("starter/bible/joel/start.txt")),
    ("data/pages/bible/amos/1.txt", include_str!("starter/bible/amos/1.txt")),
    ("data/pages/bible/amos/2.txt", include_str!("starter/bible/amos/2.txt")),
    ("data/pages/bible/amos/3.txt", include_str!("starter/bible/amos/3.txt")),
    ("data/pages/bible/amos/4.txt", include_str!("starter/bible/amos/4.txt")),
    ("data/pages/bible/amos/5.txt", include_str!("starter/bible/amos/5.txt")),
    ("data/pages/bible/amos/6.txt", include_str!("starter/bible/amos/6.txt")),
    ("data/pages/bible/amos/7.txt", include_str!("starter/bible/amos/7.txt")),
    ("data/pages/bible/amos/8.txt", include_str!("starter/bible/amos/8.txt")),
    ("data/pages/bible/amos/9.txt", include_str!("starter/bible/amos/9.txt")),
    ("data/pages/bible/amos/start.txt", include_str!("starter/bible/amos/start.txt")),
    ("data/pages/bible/obadiah/1.txt", include_str!("starter/bible/obadiah/1.txt")),
    ("data/pages/bible/obadiah/start.txt", include_str!("starter/bible/obadiah/start.txt")),
    ("data/pages/bible/jonah/1.txt", include_str!("starter/bible/jonah/1.txt")),
    ("data/pages/bible/jonah/2.txt", include_str!("starter/bible/jonah/2.txt")),
    ("data/pages/bible/jonah/3.txt", include_str!("starter/bible/jonah/3.txt")),
    ("data/pages/bible/jonah/4.txt", include_str!("starter/bible/jonah/4.txt")),
    ("data/pages/bible/jonah/start.txt", include_str!("starter/bible/jonah/start.txt")),
    ("data/pages/bible/micah/1.txt", include_str!("starter/bible/micah/1.txt")),
    ("data/pages/bible/micah/2.txt", include_str!("starter/bible/micah/2.txt")),
    ("data/pages/bible/micah/3.txt", include_str!("starter/bible/micah/3.txt")),
    ("data/pages/bible/micah/4.txt", include_str!("starter/bible/micah/4.txt")),
    ("data/pages/bible/micah/5.txt", include_str!("starter/bible/micah/5.txt")),
    ("data/pages/bible/micah/6.txt", include_str!("starter/bible/micah/6.txt")),
    ("data/pages/bible/micah/7.txt", include_str!("starter/bible/micah/7.txt")),
    ("data/pages/bible/micah/start.txt", include_str!("starter/bible/micah/start.txt")),
    ("data/pages/bible/nahum/1.txt", include_str!("starter/bible/nahum/1.txt")),
    ("data/pages/bible/nahum/2.txt", include_str!("starter/bible/nahum/2.txt")),
    ("data/pages/bible/nahum/3.txt", include_str!("starter/bible/nahum/3.txt")),
    ("data/pages/bible/nahum/start.txt", include_str!("starter/bible/nahum/start.txt")),
    ("data/pages/bible/habakkuk/1.txt", include_str!("starter/bible/habakkuk/1.txt")),
    ("data/pages/bible/habakkuk/2.txt", include_str!("starter/bible/habakkuk/2.txt")),
    ("data/pages/bible/habakkuk/3.txt", include_str!("starter/bible/habakkuk/3.txt")),
    ("data/pages/bible/habakkuk/start.txt", include_str!("starter/bible/habakkuk/start.txt")),
    ("data/pages/bible/zephaniah/1.txt", include_str!("starter/bible/zephaniah/1.txt")),
    ("data/pages/bible/zephaniah/2.txt", include_str!("starter/bible/zephaniah/2.txt")),
    ("data/pages/bible/zephaniah/3.txt", include_str!("starter/bible/zephaniah/3.txt")),
    ("data/pages/bible/zephaniah/start.txt", include_str!("starter/bible/zephaniah/start.txt")),
    ("data/pages/bible/haggai/1.txt", include_str!("starter/bible/haggai/1.txt")),
    ("data/pages/bible/haggai/2.txt", include_str!("starter/bible/haggai/2.txt")),
    ("data/pages/bible/haggai/start.txt", include_str!("starter/bible/haggai/start.txt")),
    ("data/pages/bible/zechariah/1.txt", include_str!("starter/bible/zechariah/1.txt")),
    ("data/pages/bible/zechariah/2.txt", include_str!("starter/bible/zechariah/2.txt")),
    ("data/pages/bible/zechariah/3.txt", include_str!("starter/bible/zechariah/3.txt")),
    ("data/pages/bible/zechariah/4.txt", include_str!("starter/bible/zechariah/4.txt")),
    ("data/pages/bible/zechariah/5.txt", include_str!("starter/bible/zechariah/5.txt")),
    ("data/pages/bible/zechariah/6.txt", include_str!("starter/bible/zechariah/6.txt")),
    ("data/pages/bible/zechariah/7.txt", include_str!("starter/bible/zechariah/7.txt")),
    ("data/pages/bible/zechariah/8.txt", include_str!("starter/bible/zechariah/8.txt")),
    ("data/pages/bible/zechariah/9.txt", include_str!("starter/bible/zechariah/9.txt")),
    ("data/pages/bible/zechariah/10.txt", include_str!("starter/bible/zechariah/10.txt")),
    ("data/pages/bible/zechariah/11.txt", include_str!("starter/bible/zechariah/11.txt")),
    ("data/pages/bible/zechariah/12.txt", include_str!("starter/bible/zechariah/12.txt")),
    ("data/pages/bible/zechariah/13.txt", include_str!("starter/bible/zechariah/13.txt")),
    ("data/pages/bible/zechariah/14.txt", include_str!("starter/bible/zechariah/14.txt")),
    ("data/pages/bible/zechariah/start.txt", include_str!("starter/bible/zechariah/start.txt")),
    ("data/pages/bible/malachi/1.txt", include_str!("starter/bible/malachi/1.txt")),
    ("data/pages/bible/malachi/2.txt", include_str!("starter/bible/malachi/2.txt")),
    ("data/pages/bible/malachi/3.txt", include_str!("starter/bible/malachi/3.txt")),
    ("data/pages/bible/malachi/4.txt", include_str!("starter/bible/malachi/4.txt")),
    ("data/pages/bible/malachi/start.txt", include_str!("starter/bible/malachi/start.txt")),
    ("data/pages/bible/matthew/1.txt", include_str!("starter/bible/matthew/1.txt")),
    ("data/pages/bible/matthew/2.txt", include_str!("starter/bible/matthew/2.txt")),
    ("data/pages/bible/matthew/3.txt", include_str!("starter/bible/matthew/3.txt")),
    ("data/pages/bible/matthew/4.txt", include_str!("starter/bible/matthew/4.txt")),
    ("data/pages/bible/matthew/5.txt", include_str!("starter/bible/matthew/5.txt")),
    ("data/pages/bible/matthew/6.txt", include_str!("starter/bible/matthew/6.txt")),
    ("data/pages/bible/matthew/7.txt", include_str!("starter/bible/matthew/7.txt")),
    ("data/pages/bible/matthew/8.txt", include_str!("starter/bible/matthew/8.txt")),
    ("data/pages/bible/matthew/9.txt", include_str!("starter/bible/matthew/9.txt")),
    ("data/pages/bible/matthew/10.txt", include_str!("starter/bible/matthew/10.txt")),
    ("data/pages/bible/matthew/11.txt", include_str!("starter/bible/matthew/11.txt")),
    ("data/pages/bible/matthew/12.txt", include_str!("starter/bible/matthew/12.txt")),
    ("data/pages/bible/matthew/13.txt", include_str!("starter/bible/matthew/13.txt")),
    ("data/pages/bible/matthew/14.txt", include_str!("starter/bible/matthew/14.txt")),
    ("data/pages/bible/matthew/15.txt", include_str!("starter/bible/matthew/15.txt")),
    ("data/pages/bible/matthew/16.txt", include_str!("starter/bible/matthew/16.txt")),
    ("data/pages/bible/matthew/17.txt", include_str!("starter/bible/matthew/17.txt")),
    ("data/pages/bible/matthew/18.txt", include_str!("starter/bible/matthew/18.txt")),
    ("data/pages/bible/matthew/19.txt", include_str!("starter/bible/matthew/19.txt")),
    ("data/pages/bible/matthew/20.txt", include_str!("starter/bible/matthew/20.txt")),
    ("data/pages/bible/matthew/21.txt", include_str!("starter/bible/matthew/21.txt")),
    ("data/pages/bible/matthew/22.txt", include_str!("starter/bible/matthew/22.txt")),
    ("data/pages/bible/matthew/23.txt", include_str!("starter/bible/matthew/23.txt")),
    ("data/pages/bible/matthew/24.txt", include_str!("starter/bible/matthew/24.txt")),
    ("data/pages/bible/matthew/25.txt", include_str!("starter/bible/matthew/25.txt")),
    ("data/pages/bible/matthew/26.txt", include_str!("starter/bible/matthew/26.txt")),
    ("data/pages/bible/matthew/27.txt", include_str!("starter/bible/matthew/27.txt")),
    ("data/pages/bible/matthew/28.txt", include_str!("starter/bible/matthew/28.txt")),
    ("data/pages/bible/matthew/start.txt", include_str!("starter/bible/matthew/start.txt")),
    ("data/pages/bible/mark/1.txt", include_str!("starter/bible/mark/1.txt")),
    ("data/pages/bible/mark/2.txt", include_str!("starter/bible/mark/2.txt")),
    ("data/pages/bible/mark/3.txt", include_str!("starter/bible/mark/3.txt")),
    ("data/pages/bible/mark/4.txt", include_str!("starter/bible/mark/4.txt")),
    ("data/pages/bible/mark/5.txt", include_str!("starter/bible/mark/5.txt")),
    ("data/pages/bible/mark/6.txt", include_str!("starter/bible/mark/6.txt")),
    ("data/pages/bible/mark/7.txt", include_str!("starter/bible/mark/7.txt")),
    ("data/pages/bible/mark/8.txt", include_str!("starter/bible/mark/8.txt")),
    ("data/pages/bible/mark/9.txt", include_str!("starter/bible/mark/9.txt")),
    ("data/pages/bible/mark/10.txt", include_str!("starter/bible/mark/10.txt")),
    ("data/pages/bible/mark/11.txt", include_str!("starter/bible/mark/11.txt")),
    ("data/pages/bible/mark/12.txt", include_str!("starter/bible/mark/12.txt")),
    ("data/pages/bible/mark/13.txt", include_str!("starter/bible/mark/13.txt")),
    ("data/pages/bible/mark/14.txt", include_str!("starter/bible/mark/14.txt")),
    ("data/pages/bible/mark/15.txt", include_str!("starter/bible/mark/15.txt")),
    ("data/pages/bible/mark/16.txt", include_str!("starter/bible/mark/16.txt")),
    ("data/pages/bible/mark/start.txt", include_str!("starter/bible/mark/start.txt")),
    ("data/pages/bible/luke/1.txt", include_str!("starter/bible/luke/1.txt")),
    ("data/pages/bible/luke/2.txt", include_str!("starter/bible/luke/2.txt")),
    ("data/pages/bible/luke/3.txt", include_str!("starter/bible/luke/3.txt")),
    ("data/pages/bible/luke/4.txt", include_str!("starter/bible/luke/4.txt")),
    ("data/pages/bible/luke/5.txt", include_str!("starter/bible/luke/5.txt")),
    ("data/pages/bible/luke/6.txt", include_str!("starter/bible/luke/6.txt")),
    ("data/pages/bible/luke/7.txt", include_str!("starter/bible/luke/7.txt")),
    ("data/pages/bible/luke/8.txt", include_str!("starter/bible/luke/8.txt")),
    ("data/pages/bible/luke/9.txt", include_str!("starter/bible/luke/9.txt")),
    ("data/pages/bible/luke/10.txt", include_str!("starter/bible/luke/10.txt")),
    ("data/pages/bible/luke/11.txt", include_str!("starter/bible/luke/11.txt")),
    ("data/pages/bible/luke/12.txt", include_str!("starter/bible/luke/12.txt")),
    ("data/pages/bible/luke/13.txt", include_str!("starter/bible/luke/13.txt")),
    ("data/pages/bible/luke/14.txt", include_str!("starter/bible/luke/14.txt")),
    ("data/pages/bible/luke/15.txt", include_str!("starter/bible/luke/15.txt")),
    ("data/pages/bible/luke/16.txt", include_str!("starter/bible/luke/16.txt")),
    ("data/pages/bible/luke/17.txt", include_str!("starter/bible/luke/17.txt")),
    ("data/pages/bible/luke/18.txt", include_str!("starter/bible/luke/18.txt")),
    ("data/pages/bible/luke/19.txt", include_str!("starter/bible/luke/19.txt")),
    ("data/pages/bible/luke/20.txt", include_str!("starter/bible/luke/20.txt")),
    ("data/pages/bible/luke/21.txt", include_str!("starter/bible/luke/21.txt")),
    ("data/pages/bible/luke/22.txt", include_str!("starter/bible/luke/22.txt")),
    ("data/pages/bible/luke/23.txt", include_str!("starter/bible/luke/23.txt")),
    ("data/pages/bible/luke/24.txt", include_str!("starter/bible/luke/24.txt")),
    ("data/pages/bible/luke/start.txt", include_str!("starter/bible/luke/start.txt")),
    ("data/pages/bible/john/1.txt", include_str!("starter/bible/john/1.txt")),
    ("data/pages/bible/john/2.txt", include_str!("starter/bible/john/2.txt")),
    ("data/pages/bible/john/3.txt", include_str!("starter/bible/john/3.txt")),
    ("data/pages/bible/john/4.txt", include_str!("starter/bible/john/4.txt")),
    ("data/pages/bible/john/5.txt", include_str!("starter/bible/john/5.txt")),
    ("data/pages/bible/john/6.txt", include_str!("starter/bible/john/6.txt")),
    ("data/pages/bible/john/7.txt", include_str!("starter/bible/john/7.txt")),
    ("data/pages/bible/john/8.txt", include_str!("starter/bible/john/8.txt")),
    ("data/pages/bible/john/9.txt", include_str!("starter/bible/john/9.txt")),
    ("data/pages/bible/john/10.txt", include_str!("starter/bible/john/10.txt")),
    ("data/pages/bible/john/11.txt", include_str!("starter/bible/john/11.txt")),
    ("data/pages/bible/john/12.txt", include_str!("starter/bible/john/12.txt")),
    ("data/pages/bible/john/13.txt", include_str!("starter/bible/john/13.txt")),
    ("data/pages/bible/john/14.txt", include_str!("starter/bible/john/14.txt")),
    ("data/pages/bible/john/15.txt", include_str!("starter/bible/john/15.txt")),
    ("data/pages/bible/john/16.txt", include_str!("starter/bible/john/16.txt")),
    ("data/pages/bible/john/17.txt", include_str!("starter/bible/john/17.txt")),
    ("data/pages/bible/john/18.txt", include_str!("starter/bible/john/18.txt")),
    ("data/pages/bible/john/19.txt", include_str!("starter/bible/john/19.txt")),
    ("data/pages/bible/john/20.txt", include_str!("starter/bible/john/20.txt")),
    ("data/pages/bible/john/21.txt", include_str!("starter/bible/john/21.txt")),
    ("data/pages/bible/john/start.txt", include_str!("starter/bible/john/start.txt")),
    ("data/pages/bible/acts/1.txt", include_str!("starter/bible/acts/1.txt")),
    ("data/pages/bible/acts/2.txt", include_str!("starter/bible/acts/2.txt")),
    ("data/pages/bible/acts/3.txt", include_str!("starter/bible/acts/3.txt")),
    ("data/pages/bible/acts/4.txt", include_str!("starter/bible/acts/4.txt")),
    ("data/pages/bible/acts/5.txt", include_str!("starter/bible/acts/5.txt")),
    ("data/pages/bible/acts/6.txt", include_str!("starter/bible/acts/6.txt")),
    ("data/pages/bible/acts/7.txt", include_str!("starter/bible/acts/7.txt")),
    ("data/pages/bible/acts/8.txt", include_str!("starter/bible/acts/8.txt")),
    ("data/pages/bible/acts/9.txt", include_str!("starter/bible/acts/9.txt")),
    ("data/pages/bible/acts/10.txt", include_str!("starter/bible/acts/10.txt")),
    ("data/pages/bible/acts/11.txt", include_str!("starter/bible/acts/11.txt")),
    ("data/pages/bible/acts/12.txt", include_str!("starter/bible/acts/12.txt")),
    ("data/pages/bible/acts/13.txt", include_str!("starter/bible/acts/13.txt")),
    ("data/pages/bible/acts/14.txt", include_str!("starter/bible/acts/14.txt")),
    ("data/pages/bible/acts/15.txt", include_str!("starter/bible/acts/15.txt")),
    ("data/pages/bible/acts/16.txt", include_str!("starter/bible/acts/16.txt")),
    ("data/pages/bible/acts/17.txt", include_str!("starter/bible/acts/17.txt")),
    ("data/pages/bible/acts/18.txt", include_str!("starter/bible/acts/18.txt")),
    ("data/pages/bible/acts/19.txt", include_str!("starter/bible/acts/19.txt")),
    ("data/pages/bible/acts/20.txt", include_str!("starter/bible/acts/20.txt")),
    ("data/pages/bible/acts/21.txt", include_str!("starter/bible/acts/21.txt")),
    ("data/pages/bible/acts/22.txt", include_str!("starter/bible/acts/22.txt")),
    ("data/pages/bible/acts/23.txt", include_str!("starter/bible/acts/23.txt")),
    ("data/pages/bible/acts/24.txt", include_str!("starter/bible/acts/24.txt")),
    ("data/pages/bible/acts/25.txt", include_str!("starter/bible/acts/25.txt")),
    ("data/pages/bible/acts/26.txt", include_str!("starter/bible/acts/26.txt")),
    ("data/pages/bible/acts/27.txt", include_str!("starter/bible/acts/27.txt")),
    ("data/pages/bible/acts/28.txt", include_str!("starter/bible/acts/28.txt")),
    ("data/pages/bible/acts/start.txt", include_str!("starter/bible/acts/start.txt")),
    ("data/pages/bible/romans/1.txt", include_str!("starter/bible/romans/1.txt")),
    ("data/pages/bible/romans/2.txt", include_str!("starter/bible/romans/2.txt")),
    ("data/pages/bible/romans/3.txt", include_str!("starter/bible/romans/3.txt")),
    ("data/pages/bible/romans/4.txt", include_str!("starter/bible/romans/4.txt")),
    ("data/pages/bible/romans/5.txt", include_str!("starter/bible/romans/5.txt")),
    ("data/pages/bible/romans/6.txt", include_str!("starter/bible/romans/6.txt")),
    ("data/pages/bible/romans/7.txt", include_str!("starter/bible/romans/7.txt")),
    ("data/pages/bible/romans/8.txt", include_str!("starter/bible/romans/8.txt")),
    ("data/pages/bible/romans/9.txt", include_str!("starter/bible/romans/9.txt")),
    ("data/pages/bible/romans/10.txt", include_str!("starter/bible/romans/10.txt")),
    ("data/pages/bible/romans/11.txt", include_str!("starter/bible/romans/11.txt")),
    ("data/pages/bible/romans/12.txt", include_str!("starter/bible/romans/12.txt")),
    ("data/pages/bible/romans/13.txt", include_str!("starter/bible/romans/13.txt")),
    ("data/pages/bible/romans/14.txt", include_str!("starter/bible/romans/14.txt")),
    ("data/pages/bible/romans/15.txt", include_str!("starter/bible/romans/15.txt")),
    ("data/pages/bible/romans/16.txt", include_str!("starter/bible/romans/16.txt")),
    ("data/pages/bible/romans/start.txt", include_str!("starter/bible/romans/start.txt")),
    ("data/pages/bible/1_corinthians/1.txt", include_str!("starter/bible/1_corinthians/1.txt")),
    ("data/pages/bible/1_corinthians/2.txt", include_str!("starter/bible/1_corinthians/2.txt")),
    ("data/pages/bible/1_corinthians/3.txt", include_str!("starter/bible/1_corinthians/3.txt")),
    ("data/pages/bible/1_corinthians/4.txt", include_str!("starter/bible/1_corinthians/4.txt")),
    ("data/pages/bible/1_corinthians/5.txt", include_str!("starter/bible/1_corinthians/5.txt")),
    ("data/pages/bible/1_corinthians/6.txt", include_str!("starter/bible/1_corinthians/6.txt")),
    ("data/pages/bible/1_corinthians/7.txt", include_str!("starter/bible/1_corinthians/7.txt")),
    ("data/pages/bible/1_corinthians/8.txt", include_str!("starter/bible/1_corinthians/8.txt")),
    ("data/pages/bible/1_corinthians/9.txt", include_str!("starter/bible/1_corinthians/9.txt")),
    ("data/pages/bible/1_corinthians/10.txt", include_str!("starter/bible/1_corinthians/10.txt")),
    ("data/pages/bible/1_corinthians/11.txt", include_str!("starter/bible/1_corinthians/11.txt")),
    ("data/pages/bible/1_corinthians/12.txt", include_str!("starter/bible/1_corinthians/12.txt")),
    ("data/pages/bible/1_corinthians/13.txt", include_str!("starter/bible/1_corinthians/13.txt")),
    ("data/pages/bible/1_corinthians/14.txt", include_str!("starter/bible/1_corinthians/14.txt")),
    ("data/pages/bible/1_corinthians/15.txt", include_str!("starter/bible/1_corinthians/15.txt")),
    ("data/pages/bible/1_corinthians/16.txt", include_str!("starter/bible/1_corinthians/16.txt")),
    ("data/pages/bible/1_corinthians/start.txt", include_str!("starter/bible/1_corinthians/start.txt")),
    ("data/pages/bible/2_corinthians/1.txt", include_str!("starter/bible/2_corinthians/1.txt")),
    ("data/pages/bible/2_corinthians/2.txt", include_str!("starter/bible/2_corinthians/2.txt")),
    ("data/pages/bible/2_corinthians/3.txt", include_str!("starter/bible/2_corinthians/3.txt")),
    ("data/pages/bible/2_corinthians/4.txt", include_str!("starter/bible/2_corinthians/4.txt")),
    ("data/pages/bible/2_corinthians/5.txt", include_str!("starter/bible/2_corinthians/5.txt")),
    ("data/pages/bible/2_corinthians/6.txt", include_str!("starter/bible/2_corinthians/6.txt")),
    ("data/pages/bible/2_corinthians/7.txt", include_str!("starter/bible/2_corinthians/7.txt")),
    ("data/pages/bible/2_corinthians/8.txt", include_str!("starter/bible/2_corinthians/8.txt")),
    ("data/pages/bible/2_corinthians/9.txt", include_str!("starter/bible/2_corinthians/9.txt")),
    ("data/pages/bible/2_corinthians/10.txt", include_str!("starter/bible/2_corinthians/10.txt")),
    ("data/pages/bible/2_corinthians/11.txt", include_str!("starter/bible/2_corinthians/11.txt")),
    ("data/pages/bible/2_corinthians/12.txt", include_str!("starter/bible/2_corinthians/12.txt")),
    ("data/pages/bible/2_corinthians/13.txt", include_str!("starter/bible/2_corinthians/13.txt")),
    ("data/pages/bible/2_corinthians/start.txt", include_str!("starter/bible/2_corinthians/start.txt")),
    ("data/pages/bible/galatians/1.txt", include_str!("starter/bible/galatians/1.txt")),
    ("data/pages/bible/galatians/2.txt", include_str!("starter/bible/galatians/2.txt")),
    ("data/pages/bible/galatians/3.txt", include_str!("starter/bible/galatians/3.txt")),
    ("data/pages/bible/galatians/4.txt", include_str!("starter/bible/galatians/4.txt")),
    ("data/pages/bible/galatians/5.txt", include_str!("starter/bible/galatians/5.txt")),
    ("data/pages/bible/galatians/6.txt", include_str!("starter/bible/galatians/6.txt")),
    ("data/pages/bible/galatians/start.txt", include_str!("starter/bible/galatians/start.txt")),
    ("data/pages/bible/ephesians/1.txt", include_str!("starter/bible/ephesians/1.txt")),
    ("data/pages/bible/ephesians/2.txt", include_str!("starter/bible/ephesians/2.txt")),
    ("data/pages/bible/ephesians/3.txt", include_str!("starter/bible/ephesians/3.txt")),
    ("data/pages/bible/ephesians/4.txt", include_str!("starter/bible/ephesians/4.txt")),
    ("data/pages/bible/ephesians/5.txt", include_str!("starter/bible/ephesians/5.txt")),
    ("data/pages/bible/ephesians/6.txt", include_str!("starter/bible/ephesians/6.txt")),
    ("data/pages/bible/ephesians/start.txt", include_str!("starter/bible/ephesians/start.txt")),
    ("data/pages/bible/philippians/1.txt", include_str!("starter/bible/philippians/1.txt")),
    ("data/pages/bible/philippians/2.txt", include_str!("starter/bible/philippians/2.txt")),
    ("data/pages/bible/philippians/3.txt", include_str!("starter/bible/philippians/3.txt")),
    ("data/pages/bible/philippians/4.txt", include_str!("starter/bible/philippians/4.txt")),
    ("data/pages/bible/philippians/start.txt", include_str!("starter/bible/philippians/start.txt")),
    ("data/pages/bible/colossians/1.txt", include_str!("starter/bible/colossians/1.txt")),
    ("data/pages/bible/colossians/2.txt", include_str!("starter/bible/colossians/2.txt")),
    ("data/pages/bible/colossians/3.txt", include_str!("starter/bible/colossians/3.txt")),
    ("data/pages/bible/colossians/4.txt", include_str!("starter/bible/colossians/4.txt")),
    ("data/pages/bible/colossians/start.txt", include_str!("starter/bible/colossians/start.txt")),
    ("data/pages/bible/1_thessalonians/1.txt", include_str!("starter/bible/1_thessalonians/1.txt")),
    ("data/pages/bible/1_thessalonians/2.txt", include_str!("starter/bible/1_thessalonians/2.txt")),
    ("data/pages/bible/1_thessalonians/3.txt", include_str!("starter/bible/1_thessalonians/3.txt")),
    ("data/pages/bible/1_thessalonians/4.txt", include_str!("starter/bible/1_thessalonians/4.txt")),
    ("data/pages/bible/1_thessalonians/5.txt", include_str!("starter/bible/1_thessalonians/5.txt")),
    ("data/pages/bible/1_thessalonians/start.txt", include_str!("starter/bible/1_thessalonians/start.txt")),
    ("data/pages/bible/2_thessalonians/1.txt", include_str!("starter/bible/2_thessalonians/1.txt")),
    ("data/pages/bible/2_thessalonians/2.txt", include_str!("starter/bible/2_thessalonians/2.txt")),
    ("data/pages/bible/2_thessalonians/3.txt", include_str!("starter/bible/2_thessalonians/3.txt")),
    ("data/pages/bible/2_thessalonians/start.txt", include_str!("starter/bible/2_thessalonians/start.txt")),
    ("data/pages/bible/1_timothy/1.txt", include_str!("starter/bible/1_timothy/1.txt")),
    ("data/pages/bible/1_timothy/2.txt", include_str!("starter/bible/1_timothy/2.txt")),
    ("data/pages/bible/1_timothy/3.txt", include_str!("starter/bible/1_timothy/3.txt")),
    ("data/pages/bible/1_timothy/4.txt", include_str!("starter/bible/1_timothy/4.txt")),
    ("data/pages/bible/1_timothy/5.txt", include_str!("starter/bible/1_timothy/5.txt")),
    ("data/pages/bible/1_timothy/6.txt", include_str!("starter/bible/1_timothy/6.txt")),
    ("data/pages/bible/1_timothy/start.txt", include_str!("starter/bible/1_timothy/start.txt")),
    ("data/pages/bible/2_timothy/1.txt", include_str!("starter/bible/2_timothy/1.txt")),
    ("data/pages/bible/2_timothy/2.txt", include_str!("starter/bible/2_timothy/2.txt")),
    ("data/pages/bible/2_timothy/3.txt", include_str!("starter/bible/2_timothy/3.txt")),
    ("data/pages/bible/2_timothy/4.txt", include_str!("starter/bible/2_timothy/4.txt")),
    ("data/pages/bible/2_timothy/start.txt", include_str!("starter/bible/2_timothy/start.txt")),
    ("data/pages/bible/titus/1.txt", include_str!("starter/bible/titus/1.txt")),
    ("data/pages/bible/titus/2.txt", include_str!("starter/bible/titus/2.txt")),
    ("data/pages/bible/titus/3.txt", include_str!("starter/bible/titus/3.txt")),
    ("data/pages/bible/titus/start.txt", include_str!("starter/bible/titus/start.txt")),
    ("data/pages/bible/philemon/1.txt", include_str!("starter/bible/philemon/1.txt")),
    ("data/pages/bible/philemon/start.txt", include_str!("starter/bible/philemon/start.txt")),
    ("data/pages/bible/hebrews/1.txt", include_str!("starter/bible/hebrews/1.txt")),
    ("data/pages/bible/hebrews/2.txt", include_str!("starter/bible/hebrews/2.txt")),
    ("data/pages/bible/hebrews/3.txt", include_str!("starter/bible/hebrews/3.txt")),
    ("data/pages/bible/hebrews/4.txt", include_str!("starter/bible/hebrews/4.txt")),
    ("data/pages/bible/hebrews/5.txt", include_str!("starter/bible/hebrews/5.txt")),
    ("data/pages/bible/hebrews/6.txt", include_str!("starter/bible/hebrews/6.txt")),
    ("data/pages/bible/hebrews/7.txt", include_str!("starter/bible/hebrews/7.txt")),
    ("data/pages/bible/hebrews/8.txt", include_str!("starter/bible/hebrews/8.txt")),
    ("data/pages/bible/hebrews/9.txt", include_str!("starter/bible/hebrews/9.txt")),
    ("data/pages/bible/hebrews/10.txt", include_str!("starter/bible/hebrews/10.txt")),
    ("data/pages/bible/hebrews/11.txt", include_str!("starter/bible/hebrews/11.txt")),
    ("data/pages/bible/hebrews/12.txt", include_str!("starter/bible/hebrews/12.txt")),
    ("data/pages/bible/hebrews/13.txt", include_str!("starter/bible/hebrews/13.txt")),
    ("data/pages/bible/hebrews/start.txt", include_str!("starter/bible/hebrews/start.txt")),
    ("data/pages/bible/james/1.txt", include_str!("starter/bible/james/1.txt")),
    ("data/pages/bible/james/2.txt", include_str!("starter/bible/james/2.txt")),
    ("data/pages/bible/james/3.txt", include_str!("starter/bible/james/3.txt")),
    ("data/pages/bible/james/4.txt", include_str!("starter/bible/james/4.txt")),
    ("data/pages/bible/james/5.txt", include_str!("starter/bible/james/5.txt")),
    ("data/pages/bible/james/start.txt", include_str!("starter/bible/james/start.txt")),
    ("data/pages/bible/1_peter/1.txt", include_str!("starter/bible/1_peter/1.txt")),
    ("data/pages/bible/1_peter/2.txt", include_str!("starter/bible/1_peter/2.txt")),
    ("data/pages/bible/1_peter/3.txt", include_str!("starter/bible/1_peter/3.txt")),
    ("data/pages/bible/1_peter/4.txt", include_str!("starter/bible/1_peter/4.txt")),
    ("data/pages/bible/1_peter/5.txt", include_str!("starter/bible/1_peter/5.txt")),
    ("data/pages/bible/1_peter/start.txt", include_str!("starter/bible/1_peter/start.txt")),
    ("data/pages/bible/2_peter/1.txt", include_str!("starter/bible/2_peter/1.txt")),
    ("data/pages/bible/2_peter/2.txt", include_str!("starter/bible/2_peter/2.txt")),
    ("data/pages/bible/2_peter/3.txt", include_str!("starter/bible/2_peter/3.txt")),
    ("data/pages/bible/2_peter/start.txt", include_str!("starter/bible/2_peter/start.txt")),
    ("data/pages/bible/1_john/1.txt", include_str!("starter/bible/1_john/1.txt")),
    ("data/pages/bible/1_john/2.txt", include_str!("starter/bible/1_john/2.txt")),
    ("data/pages/bible/1_john/3.txt", include_str!("starter/bible/1_john/3.txt")),
    ("data/pages/bible/1_john/4.txt", include_str!("starter/bible/1_john/4.txt")),
    ("data/pages/bible/1_john/5.txt", include_str!("starter/bible/1_john/5.txt")),
    ("data/pages/bible/1_john/start.txt", include_str!("starter/bible/1_john/start.txt")),
    ("data/pages/bible/2_john/1.txt", include_str!("starter/bible/2_john/1.txt")),
    ("data/pages/bible/2_john/start.txt", include_str!("starter/bible/2_john/start.txt")),
    ("data/pages/bible/3_john/1.txt", include_str!("starter/bible/3_john/1.txt")),
    ("data/pages/bible/3_john/start.txt", include_str!("starter/bible/3_john/start.txt")),
    ("data/pages/bible/jude/1.txt", include_str!("starter/bible/jude/1.txt")),
    ("data/pages/bible/jude/start.txt", include_str!("starter/bible/jude/start.txt")),
    ("data/pages/bible/revelation/1.txt", include_str!("starter/bible/revelation/1.txt")),
    ("data/pages/bible/revelation/2.txt", include_str!("starter/bible/revelation/2.txt")),
    ("data/pages/bible/revelation/3.txt", include_str!("starter/bible/revelation/3.txt")),
    ("data/pages/bible/revelation/4.txt", include_str!("starter/bible/revelation/4.txt")),
    ("data/pages/bible/revelation/5.txt", include_str!("starter/bible/revelation/5.txt")),
    ("data/pages/bible/revelation/6.txt", include_str!("starter/bible/revelation/6.txt")),
    ("data/pages/bible/revelation/7.txt", include_str!("starter/bible/revelation/7.txt")),
    ("data/pages/bible/revelation/8.txt", include_str!("starter/bible/revelation/8.txt")),
    ("data/pages/bible/revelation/9.txt", include_str!("starter/bible/revelation/9.txt")),
    ("data/pages/bible/revelation/10.txt", include_str!("starter/bible/revelation/10.txt")),
    ("data/pages/bible/revelation/11.txt", include_str!("starter/bible/revelation/11.txt")),
    ("data/pages/bible/revelation/12.txt", include_str!("starter/bible/revelation/12.txt")),
    ("data/pages/bible/revelation/13.txt", include_str!("starter/bible/revelation/13.txt")),
    ("data/pages/bible/revelation/14.txt", include_str!("starter/bible/revelation/14.txt")),
    ("data/pages/bible/revelation/15.txt", include_str!("starter/bible/revelation/15.txt")),
    ("data/pages/bible/revelation/16.txt", include_str!("starter/bible/revelation/16.txt")),
    ("data/pages/bible/revelation/17.txt", include_str!("starter/bible/revelation/17.txt")),
    ("data/pages/bible/revelation/18.txt", include_str!("starter/bible/revelation/18.txt")),
    ("data/pages/bible/revelation/19.txt", include_str!("starter/bible/revelation/19.txt")),
    ("data/pages/bible/revelation/20.txt", include_str!("starter/bible/revelation/20.txt")),
    ("data/pages/bible/revelation/21.txt", include_str!("starter/bible/revelation/21.txt")),
    ("data/pages/bible/revelation/22.txt", include_str!("starter/bible/revelation/22.txt")),
    ("data/pages/bible/revelation/start.txt", include_str!("starter/bible/revelation/start.txt")),
    ("data/pages/bible/start.txt", include_str!("starter/bible/start.txt")),
    ("data/pages/bible/notes/start.txt", include_str!("starter/bible/notes/start.txt")),
    ("data/pages/bible/notes/_template.txt", include_str!("starter/bible/notes/_template.txt")),
    ("data/pages/bible/notes/topics.txt", include_str!("starter/bible/notes/topics.txt")),
    ("data/pages/bible/notes/structured.txt", include_str!("starter/bible/notes/structured.txt")),
    ("data/pages/bible/notes/setup.txt", include_str!("starter/bible/notes/setup.txt")),
    ("data/pages/bible/notes/entry/_template.txt", include_str!("starter/bible/notes/entry/_template.txt")),
    ("data/media/wiki/bible_study_schema.json", include_str!("starter/bible/study_schema.json")),
    ("data/pages/bible/genesis/1.txt", include_str!("starter/bible/genesis/1.txt")),
    ("data/pages/bible/genesis/2.txt", include_str!("starter/bible/genesis/2.txt")),
    ("data/pages/bible/genesis/3.txt", include_str!("starter/bible/genesis/3.txt")),
    ("data/pages/bible/genesis/4.txt", include_str!("starter/bible/genesis/4.txt")),
    ("data/pages/bible/genesis/5.txt", include_str!("starter/bible/genesis/5.txt")),
    ("data/pages/bible/genesis/6.txt", include_str!("starter/bible/genesis/6.txt")),
    ("data/pages/bible/genesis/7.txt", include_str!("starter/bible/genesis/7.txt")),
    ("data/pages/bible/genesis/8.txt", include_str!("starter/bible/genesis/8.txt")),
    ("data/pages/bible/genesis/9.txt", include_str!("starter/bible/genesis/9.txt")),
    ("data/pages/bible/genesis/10.txt", include_str!("starter/bible/genesis/10.txt")),
    ("data/pages/bible/genesis/11.txt", include_str!("starter/bible/genesis/11.txt")),
    ("data/pages/bible/genesis/12.txt", include_str!("starter/bible/genesis/12.txt")),
    ("data/pages/bible/genesis/13.txt", include_str!("starter/bible/genesis/13.txt")),
    ("data/pages/bible/genesis/14.txt", include_str!("starter/bible/genesis/14.txt")),
    ("data/pages/bible/genesis/15.txt", include_str!("starter/bible/genesis/15.txt")),
    ("data/pages/bible/genesis/16.txt", include_str!("starter/bible/genesis/16.txt")),
    ("data/pages/bible/genesis/17.txt", include_str!("starter/bible/genesis/17.txt")),
    ("data/pages/bible/genesis/18.txt", include_str!("starter/bible/genesis/18.txt")),
    ("data/pages/bible/genesis/19.txt", include_str!("starter/bible/genesis/19.txt")),
    ("data/pages/bible/genesis/20.txt", include_str!("starter/bible/genesis/20.txt")),
    ("data/pages/bible/genesis/21.txt", include_str!("starter/bible/genesis/21.txt")),
    ("data/pages/bible/genesis/22.txt", include_str!("starter/bible/genesis/22.txt")),
    ("data/pages/bible/genesis/23.txt", include_str!("starter/bible/genesis/23.txt")),
    ("data/pages/bible/genesis/24.txt", include_str!("starter/bible/genesis/24.txt")),
    ("data/pages/bible/genesis/25.txt", include_str!("starter/bible/genesis/25.txt")),
    ("data/pages/bible/genesis/26.txt", include_str!("starter/bible/genesis/26.txt")),
    ("data/pages/bible/genesis/27.txt", include_str!("starter/bible/genesis/27.txt")),
    ("data/pages/bible/genesis/28.txt", include_str!("starter/bible/genesis/28.txt")),
    ("data/pages/bible/genesis/29.txt", include_str!("starter/bible/genesis/29.txt")),
    ("data/pages/bible/genesis/30.txt", include_str!("starter/bible/genesis/30.txt")),
    ("data/pages/bible/genesis/31.txt", include_str!("starter/bible/genesis/31.txt")),
    ("data/pages/bible/genesis/32.txt", include_str!("starter/bible/genesis/32.txt")),
    ("data/pages/bible/genesis/33.txt", include_str!("starter/bible/genesis/33.txt")),
    ("data/pages/bible/genesis/34.txt", include_str!("starter/bible/genesis/34.txt")),
    ("data/pages/bible/genesis/35.txt", include_str!("starter/bible/genesis/35.txt")),
    ("data/pages/bible/genesis/36.txt", include_str!("starter/bible/genesis/36.txt")),
    ("data/pages/bible/genesis/37.txt", include_str!("starter/bible/genesis/37.txt")),
    ("data/pages/bible/genesis/38.txt", include_str!("starter/bible/genesis/38.txt")),
    ("data/pages/bible/genesis/39.txt", include_str!("starter/bible/genesis/39.txt")),
    ("data/pages/bible/genesis/40.txt", include_str!("starter/bible/genesis/40.txt")),
    ("data/pages/bible/genesis/41.txt", include_str!("starter/bible/genesis/41.txt")),
    ("data/pages/bible/genesis/42.txt", include_str!("starter/bible/genesis/42.txt")),
    ("data/pages/bible/genesis/43.txt", include_str!("starter/bible/genesis/43.txt")),
    ("data/pages/bible/genesis/44.txt", include_str!("starter/bible/genesis/44.txt")),
    ("data/pages/bible/genesis/45.txt", include_str!("starter/bible/genesis/45.txt")),
    ("data/pages/bible/genesis/46.txt", include_str!("starter/bible/genesis/46.txt")),
    ("data/pages/bible/genesis/47.txt", include_str!("starter/bible/genesis/47.txt")),
    ("data/pages/bible/genesis/48.txt", include_str!("starter/bible/genesis/48.txt")),
    ("data/pages/bible/genesis/49.txt", include_str!("starter/bible/genesis/49.txt")),
    ("data/pages/bible/genesis/50.txt", include_str!("starter/bible/genesis/50.txt")),
    ("data/pages/bible/genesis/start.txt", include_str!("starter/bible/genesis/start.txt")),
    ("data/pages/bible/exodus/1.txt", include_str!("starter/bible/exodus/1.txt")),
    ("data/pages/bible/exodus/2.txt", include_str!("starter/bible/exodus/2.txt")),
    ("data/pages/bible/exodus/3.txt", include_str!("starter/bible/exodus/3.txt")),
    ("data/pages/bible/exodus/4.txt", include_str!("starter/bible/exodus/4.txt")),
    ("data/pages/bible/exodus/5.txt", include_str!("starter/bible/exodus/5.txt")),
    ("data/pages/bible/exodus/6.txt", include_str!("starter/bible/exodus/6.txt")),
    ("data/pages/bible/exodus/7.txt", include_str!("starter/bible/exodus/7.txt")),
    ("data/pages/bible/exodus/8.txt", include_str!("starter/bible/exodus/8.txt")),
    ("data/pages/bible/exodus/9.txt", include_str!("starter/bible/exodus/9.txt")),
    ("data/pages/bible/exodus/10.txt", include_str!("starter/bible/exodus/10.txt")),
    ("data/pages/bible/exodus/11.txt", include_str!("starter/bible/exodus/11.txt")),
    ("data/pages/bible/exodus/12.txt", include_str!("starter/bible/exodus/12.txt")),
    ("data/pages/bible/exodus/13.txt", include_str!("starter/bible/exodus/13.txt")),
    ("data/pages/bible/exodus/14.txt", include_str!("starter/bible/exodus/14.txt")),
    ("data/pages/bible/exodus/15.txt", include_str!("starter/bible/exodus/15.txt")),
    ("data/pages/bible/exodus/16.txt", include_str!("starter/bible/exodus/16.txt")),
    ("data/pages/bible/exodus/17.txt", include_str!("starter/bible/exodus/17.txt")),
    ("data/pages/bible/exodus/18.txt", include_str!("starter/bible/exodus/18.txt")),
    ("data/pages/bible/exodus/19.txt", include_str!("starter/bible/exodus/19.txt")),
    ("data/pages/bible/exodus/20.txt", include_str!("starter/bible/exodus/20.txt")),
    ("data/pages/bible/exodus/21.txt", include_str!("starter/bible/exodus/21.txt")),
    ("data/pages/bible/exodus/22.txt", include_str!("starter/bible/exodus/22.txt")),
    ("data/pages/bible/exodus/23.txt", include_str!("starter/bible/exodus/23.txt")),
    ("data/pages/bible/exodus/24.txt", include_str!("starter/bible/exodus/24.txt")),
    ("data/pages/bible/exodus/25.txt", include_str!("starter/bible/exodus/25.txt")),
    ("data/pages/bible/exodus/26.txt", include_str!("starter/bible/exodus/26.txt")),
    ("data/pages/bible/exodus/27.txt", include_str!("starter/bible/exodus/27.txt")),
    ("data/pages/bible/exodus/28.txt", include_str!("starter/bible/exodus/28.txt")),
    ("data/pages/bible/exodus/29.txt", include_str!("starter/bible/exodus/29.txt")),
    ("data/pages/bible/exodus/30.txt", include_str!("starter/bible/exodus/30.txt")),
    ("data/pages/bible/exodus/31.txt", include_str!("starter/bible/exodus/31.txt")),
    ("data/pages/bible/exodus/32.txt", include_str!("starter/bible/exodus/32.txt")),
    ("data/pages/bible/exodus/33.txt", include_str!("starter/bible/exodus/33.txt")),
    ("data/pages/bible/exodus/34.txt", include_str!("starter/bible/exodus/34.txt")),
    ("data/pages/bible/exodus/35.txt", include_str!("starter/bible/exodus/35.txt")),
    ("data/pages/bible/exodus/36.txt", include_str!("starter/bible/exodus/36.txt")),
    ("data/pages/bible/exodus/37.txt", include_str!("starter/bible/exodus/37.txt")),
    ("data/pages/bible/exodus/38.txt", include_str!("starter/bible/exodus/38.txt")),
    ("data/pages/bible/exodus/39.txt", include_str!("starter/bible/exodus/39.txt")),
    ("data/pages/bible/exodus/40.txt", include_str!("starter/bible/exodus/40.txt")),
    ("data/pages/bible/exodus/start.txt", include_str!("starter/bible/exodus/start.txt")),
    ("data/pages/bible/leviticus/1.txt", include_str!("starter/bible/leviticus/1.txt")),
    ("data/pages/bible/leviticus/2.txt", include_str!("starter/bible/leviticus/2.txt")),
    ("data/pages/bible/leviticus/3.txt", include_str!("starter/bible/leviticus/3.txt")),
    ("data/pages/bible/leviticus/4.txt", include_str!("starter/bible/leviticus/4.txt")),
    ("data/pages/bible/leviticus/5.txt", include_str!("starter/bible/leviticus/5.txt")),
    ("data/pages/bible/leviticus/6.txt", include_str!("starter/bible/leviticus/6.txt")),
    ("data/pages/bible/leviticus/7.txt", include_str!("starter/bible/leviticus/7.txt")),
    ("data/pages/bible/leviticus/8.txt", include_str!("starter/bible/leviticus/8.txt")),
    ("data/pages/bible/leviticus/9.txt", include_str!("starter/bible/leviticus/9.txt")),
    ("data/pages/bible/leviticus/10.txt", include_str!("starter/bible/leviticus/10.txt")),
    ("data/pages/bible/leviticus/11.txt", include_str!("starter/bible/leviticus/11.txt")),
    ("data/pages/bible/leviticus/12.txt", include_str!("starter/bible/leviticus/12.txt")),
    ("data/pages/bible/leviticus/13.txt", include_str!("starter/bible/leviticus/13.txt")),
    ("data/pages/bible/leviticus/14.txt", include_str!("starter/bible/leviticus/14.txt")),
    ("data/pages/bible/leviticus/15.txt", include_str!("starter/bible/leviticus/15.txt")),
    ("data/pages/bible/leviticus/16.txt", include_str!("starter/bible/leviticus/16.txt")),
    ("data/pages/bible/leviticus/17.txt", include_str!("starter/bible/leviticus/17.txt")),
    ("data/pages/bible/leviticus/18.txt", include_str!("starter/bible/leviticus/18.txt")),
    ("data/pages/bible/leviticus/19.txt", include_str!("starter/bible/leviticus/19.txt")),
    ("data/pages/bible/leviticus/20.txt", include_str!("starter/bible/leviticus/20.txt")),
    ("data/pages/bible/leviticus/21.txt", include_str!("starter/bible/leviticus/21.txt")),
    ("data/pages/bible/leviticus/22.txt", include_str!("starter/bible/leviticus/22.txt")),
    ("data/pages/bible/leviticus/23.txt", include_str!("starter/bible/leviticus/23.txt")),
    ("data/pages/bible/leviticus/24.txt", include_str!("starter/bible/leviticus/24.txt")),
    ("data/pages/bible/leviticus/25.txt", include_str!("starter/bible/leviticus/25.txt")),
    ("data/pages/bible/leviticus/26.txt", include_str!("starter/bible/leviticus/26.txt")),
    ("data/pages/bible/leviticus/27.txt", include_str!("starter/bible/leviticus/27.txt")),
    ("data/pages/bible/leviticus/start.txt", include_str!("starter/bible/leviticus/start.txt")),
    ("data/pages/bible/numbers/1.txt", include_str!("starter/bible/numbers/1.txt")),
    ("data/pages/bible/numbers/2.txt", include_str!("starter/bible/numbers/2.txt")),
    ("data/pages/bible/numbers/3.txt", include_str!("starter/bible/numbers/3.txt")),
    ("data/pages/bible/numbers/4.txt", include_str!("starter/bible/numbers/4.txt")),
    ("data/pages/bible/numbers/5.txt", include_str!("starter/bible/numbers/5.txt")),
    ("data/pages/bible/numbers/6.txt", include_str!("starter/bible/numbers/6.txt")),
    ("data/pages/bible/numbers/7.txt", include_str!("starter/bible/numbers/7.txt")),
    ("data/pages/bible/numbers/8.txt", include_str!("starter/bible/numbers/8.txt")),
    ("data/pages/bible/numbers/9.txt", include_str!("starter/bible/numbers/9.txt")),
    ("data/pages/bible/numbers/10.txt", include_str!("starter/bible/numbers/10.txt")),
    ("data/pages/bible/numbers/11.txt", include_str!("starter/bible/numbers/11.txt")),
    ("data/pages/bible/numbers/12.txt", include_str!("starter/bible/numbers/12.txt")),
    ("data/pages/bible/numbers/13.txt", include_str!("starter/bible/numbers/13.txt")),
    ("data/pages/bible/numbers/14.txt", include_str!("starter/bible/numbers/14.txt")),
    ("data/pages/bible/numbers/15.txt", include_str!("starter/bible/numbers/15.txt")),
    ("data/pages/bible/numbers/16.txt", include_str!("starter/bible/numbers/16.txt")),
    ("data/pages/bible/numbers/17.txt", include_str!("starter/bible/numbers/17.txt")),
    ("data/pages/bible/numbers/18.txt", include_str!("starter/bible/numbers/18.txt")),
    ("data/pages/bible/numbers/19.txt", include_str!("starter/bible/numbers/19.txt")),
    ("data/pages/bible/numbers/20.txt", include_str!("starter/bible/numbers/20.txt")),
    ("data/pages/bible/numbers/21.txt", include_str!("starter/bible/numbers/21.txt")),
    ("data/pages/bible/numbers/22.txt", include_str!("starter/bible/numbers/22.txt")),
    ("data/pages/bible/numbers/23.txt", include_str!("starter/bible/numbers/23.txt")),
    ("data/pages/bible/numbers/24.txt", include_str!("starter/bible/numbers/24.txt")),
    ("data/pages/bible/numbers/25.txt", include_str!("starter/bible/numbers/25.txt")),
    ("data/pages/bible/numbers/26.txt", include_str!("starter/bible/numbers/26.txt")),
    ("data/pages/bible/numbers/27.txt", include_str!("starter/bible/numbers/27.txt")),
    ("data/pages/bible/numbers/28.txt", include_str!("starter/bible/numbers/28.txt")),
    ("data/pages/bible/numbers/29.txt", include_str!("starter/bible/numbers/29.txt")),
    ("data/pages/bible/numbers/30.txt", include_str!("starter/bible/numbers/30.txt")),
    ("data/pages/bible/numbers/31.txt", include_str!("starter/bible/numbers/31.txt")),
    ("data/pages/bible/numbers/32.txt", include_str!("starter/bible/numbers/32.txt")),
    ("data/pages/bible/numbers/33.txt", include_str!("starter/bible/numbers/33.txt")),
    ("data/pages/bible/numbers/34.txt", include_str!("starter/bible/numbers/34.txt")),
    ("data/pages/bible/numbers/35.txt", include_str!("starter/bible/numbers/35.txt")),
    ("data/pages/bible/numbers/36.txt", include_str!("starter/bible/numbers/36.txt")),
    ("data/pages/bible/numbers/start.txt", include_str!("starter/bible/numbers/start.txt")),
    ("data/pages/bible/deuteronomy/1.txt", include_str!("starter/bible/deuteronomy/1.txt")),
    ("data/pages/bible/deuteronomy/2.txt", include_str!("starter/bible/deuteronomy/2.txt")),
    ("data/pages/bible/deuteronomy/3.txt", include_str!("starter/bible/deuteronomy/3.txt")),
    ("data/pages/bible/deuteronomy/4.txt", include_str!("starter/bible/deuteronomy/4.txt")),
    ("data/pages/bible/deuteronomy/5.txt", include_str!("starter/bible/deuteronomy/5.txt")),
    ("data/pages/bible/deuteronomy/6.txt", include_str!("starter/bible/deuteronomy/6.txt")),
    ("data/pages/bible/deuteronomy/7.txt", include_str!("starter/bible/deuteronomy/7.txt")),
    ("data/pages/bible/deuteronomy/8.txt", include_str!("starter/bible/deuteronomy/8.txt")),
    ("data/pages/bible/deuteronomy/9.txt", include_str!("starter/bible/deuteronomy/9.txt")),
    ("data/pages/bible/deuteronomy/10.txt", include_str!("starter/bible/deuteronomy/10.txt")),
    ("data/pages/bible/deuteronomy/11.txt", include_str!("starter/bible/deuteronomy/11.txt")),
    ("data/pages/bible/deuteronomy/12.txt", include_str!("starter/bible/deuteronomy/12.txt")),
    ("data/pages/bible/deuteronomy/13.txt", include_str!("starter/bible/deuteronomy/13.txt")),
    ("data/pages/bible/deuteronomy/14.txt", include_str!("starter/bible/deuteronomy/14.txt")),
    ("data/pages/bible/deuteronomy/15.txt", include_str!("starter/bible/deuteronomy/15.txt")),
    ("data/pages/bible/deuteronomy/16.txt", include_str!("starter/bible/deuteronomy/16.txt")),
    ("data/pages/bible/deuteronomy/17.txt", include_str!("starter/bible/deuteronomy/17.txt")),
    ("data/pages/bible/deuteronomy/18.txt", include_str!("starter/bible/deuteronomy/18.txt")),
    ("data/pages/bible/deuteronomy/19.txt", include_str!("starter/bible/deuteronomy/19.txt")),
    ("data/pages/bible/deuteronomy/20.txt", include_str!("starter/bible/deuteronomy/20.txt")),
    ("data/pages/bible/deuteronomy/21.txt", include_str!("starter/bible/deuteronomy/21.txt")),
    ("data/pages/bible/deuteronomy/22.txt", include_str!("starter/bible/deuteronomy/22.txt")),
    ("data/pages/bible/deuteronomy/23.txt", include_str!("starter/bible/deuteronomy/23.txt")),
    ("data/pages/bible/deuteronomy/24.txt", include_str!("starter/bible/deuteronomy/24.txt")),
    ("data/pages/bible/deuteronomy/25.txt", include_str!("starter/bible/deuteronomy/25.txt")),
    ("data/pages/bible/deuteronomy/26.txt", include_str!("starter/bible/deuteronomy/26.txt")),
    ("data/pages/bible/deuteronomy/27.txt", include_str!("starter/bible/deuteronomy/27.txt")),
    ("data/pages/bible/deuteronomy/28.txt", include_str!("starter/bible/deuteronomy/28.txt")),
    ("data/pages/bible/deuteronomy/29.txt", include_str!("starter/bible/deuteronomy/29.txt")),
    ("data/pages/bible/deuteronomy/30.txt", include_str!("starter/bible/deuteronomy/30.txt")),
    ("data/pages/bible/deuteronomy/31.txt", include_str!("starter/bible/deuteronomy/31.txt")),
    ("data/pages/bible/deuteronomy/32.txt", include_str!("starter/bible/deuteronomy/32.txt")),
    ("data/pages/bible/deuteronomy/33.txt", include_str!("starter/bible/deuteronomy/33.txt")),
    ("data/pages/bible/deuteronomy/34.txt", include_str!("starter/bible/deuteronomy/34.txt")),
    ("data/pages/bible/deuteronomy/start.txt", include_str!("starter/bible/deuteronomy/start.txt")),
    ("data/pages/bible/joshua/1.txt", include_str!("starter/bible/joshua/1.txt")),
    ("data/pages/bible/joshua/2.txt", include_str!("starter/bible/joshua/2.txt")),
    ("data/pages/bible/joshua/3.txt", include_str!("starter/bible/joshua/3.txt")),
    ("data/pages/bible/joshua/4.txt", include_str!("starter/bible/joshua/4.txt")),
    ("data/pages/bible/joshua/5.txt", include_str!("starter/bible/joshua/5.txt")),
    ("data/pages/bible/joshua/6.txt", include_str!("starter/bible/joshua/6.txt")),
    ("data/pages/bible/joshua/7.txt", include_str!("starter/bible/joshua/7.txt")),
    ("data/pages/bible/joshua/8.txt", include_str!("starter/bible/joshua/8.txt")),
    ("data/pages/bible/joshua/9.txt", include_str!("starter/bible/joshua/9.txt")),
    ("data/pages/bible/joshua/10.txt", include_str!("starter/bible/joshua/10.txt")),
    ("data/pages/bible/joshua/11.txt", include_str!("starter/bible/joshua/11.txt")),
    ("data/pages/bible/joshua/12.txt", include_str!("starter/bible/joshua/12.txt")),
    ("data/pages/bible/joshua/13.txt", include_str!("starter/bible/joshua/13.txt")),
    ("data/pages/bible/joshua/14.txt", include_str!("starter/bible/joshua/14.txt")),
    ("data/pages/bible/joshua/15.txt", include_str!("starter/bible/joshua/15.txt")),
    ("data/pages/bible/joshua/16.txt", include_str!("starter/bible/joshua/16.txt")),
    ("data/pages/bible/joshua/17.txt", include_str!("starter/bible/joshua/17.txt")),
    ("data/pages/bible/joshua/18.txt", include_str!("starter/bible/joshua/18.txt")),
    ("data/pages/bible/joshua/19.txt", include_str!("starter/bible/joshua/19.txt")),
    ("data/pages/bible/joshua/20.txt", include_str!("starter/bible/joshua/20.txt")),
    ("data/pages/bible/joshua/21.txt", include_str!("starter/bible/joshua/21.txt")),
    ("data/pages/bible/joshua/22.txt", include_str!("starter/bible/joshua/22.txt")),
    ("data/pages/bible/joshua/23.txt", include_str!("starter/bible/joshua/23.txt")),
    ("data/pages/bible/joshua/24.txt", include_str!("starter/bible/joshua/24.txt")),
    ("data/pages/bible/joshua/start.txt", include_str!("starter/bible/joshua/start.txt")),
    ("data/pages/bible/judges/1.txt", include_str!("starter/bible/judges/1.txt")),
    ("data/pages/bible/judges/2.txt", include_str!("starter/bible/judges/2.txt")),
    ("data/pages/bible/judges/3.txt", include_str!("starter/bible/judges/3.txt")),
    ("data/pages/bible/judges/4.txt", include_str!("starter/bible/judges/4.txt")),
    ("data/pages/bible/judges/5.txt", include_str!("starter/bible/judges/5.txt")),
    ("data/pages/bible/judges/6.txt", include_str!("starter/bible/judges/6.txt")),
    ("data/pages/bible/judges/7.txt", include_str!("starter/bible/judges/7.txt")),
    ("data/pages/bible/judges/8.txt", include_str!("starter/bible/judges/8.txt")),
    ("data/pages/bible/judges/9.txt", include_str!("starter/bible/judges/9.txt")),
    ("data/pages/bible/judges/10.txt", include_str!("starter/bible/judges/10.txt")),
    ("data/pages/bible/judges/11.txt", include_str!("starter/bible/judges/11.txt")),
    ("data/pages/bible/judges/12.txt", include_str!("starter/bible/judges/12.txt")),
    ("data/pages/bible/judges/13.txt", include_str!("starter/bible/judges/13.txt")),
    ("data/pages/bible/judges/14.txt", include_str!("starter/bible/judges/14.txt")),
    ("data/pages/bible/judges/15.txt", include_str!("starter/bible/judges/15.txt")),
    ("data/pages/bible/judges/16.txt", include_str!("starter/bible/judges/16.txt")),
    ("data/pages/bible/judges/17.txt", include_str!("starter/bible/judges/17.txt")),
    ("data/pages/bible/judges/18.txt", include_str!("starter/bible/judges/18.txt")),
    ("data/pages/bible/judges/19.txt", include_str!("starter/bible/judges/19.txt")),
    ("data/pages/bible/judges/20.txt", include_str!("starter/bible/judges/20.txt")),
    ("data/pages/bible/judges/21.txt", include_str!("starter/bible/judges/21.txt")),
    ("data/pages/bible/judges/start.txt", include_str!("starter/bible/judges/start.txt")),
    ("data/pages/bible/ruth/1.txt", include_str!("starter/bible/ruth/1.txt")),
    ("data/pages/bible/ruth/2.txt", include_str!("starter/bible/ruth/2.txt")),
    ("data/pages/bible/ruth/3.txt", include_str!("starter/bible/ruth/3.txt")),
    ("data/pages/bible/ruth/4.txt", include_str!("starter/bible/ruth/4.txt")),
    ("data/pages/bible/ruth/start.txt", include_str!("starter/bible/ruth/start.txt")),
    ("data/pages/bible/1_samuel/1.txt", include_str!("starter/bible/1_samuel/1.txt")),
    ("data/pages/bible/1_samuel/2.txt", include_str!("starter/bible/1_samuel/2.txt")),
    ("data/pages/bible/1_samuel/3.txt", include_str!("starter/bible/1_samuel/3.txt")),
    ("data/pages/bible/1_samuel/4.txt", include_str!("starter/bible/1_samuel/4.txt")),
    ("data/pages/bible/1_samuel/5.txt", include_str!("starter/bible/1_samuel/5.txt")),
    ("data/pages/bible/1_samuel/6.txt", include_str!("starter/bible/1_samuel/6.txt")),
    ("data/pages/bible/1_samuel/7.txt", include_str!("starter/bible/1_samuel/7.txt")),
    ("data/pages/bible/1_samuel/8.txt", include_str!("starter/bible/1_samuel/8.txt")),
    ("data/pages/bible/1_samuel/9.txt", include_str!("starter/bible/1_samuel/9.txt")),
    ("data/pages/bible/1_samuel/10.txt", include_str!("starter/bible/1_samuel/10.txt")),
    ("data/pages/bible/1_samuel/11.txt", include_str!("starter/bible/1_samuel/11.txt")),
    ("data/pages/bible/1_samuel/12.txt", include_str!("starter/bible/1_samuel/12.txt")),
    ("data/pages/bible/1_samuel/13.txt", include_str!("starter/bible/1_samuel/13.txt")),
    ("data/pages/bible/1_samuel/14.txt", include_str!("starter/bible/1_samuel/14.txt")),
    ("data/pages/bible/1_samuel/15.txt", include_str!("starter/bible/1_samuel/15.txt")),
    ("data/pages/bible/1_samuel/16.txt", include_str!("starter/bible/1_samuel/16.txt")),
    ("data/pages/bible/1_samuel/17.txt", include_str!("starter/bible/1_samuel/17.txt")),
    ("data/pages/bible/1_samuel/18.txt", include_str!("starter/bible/1_samuel/18.txt")),
    ("data/pages/bible/1_samuel/19.txt", include_str!("starter/bible/1_samuel/19.txt")),
    ("data/pages/bible/1_samuel/20.txt", include_str!("starter/bible/1_samuel/20.txt")),
    ("data/pages/bible/1_samuel/21.txt", include_str!("starter/bible/1_samuel/21.txt")),
    ("data/pages/bible/1_samuel/22.txt", include_str!("starter/bible/1_samuel/22.txt")),
    ("data/pages/bible/1_samuel/23.txt", include_str!("starter/bible/1_samuel/23.txt")),
    ("data/pages/bible/1_samuel/24.txt", include_str!("starter/bible/1_samuel/24.txt")),
    ("data/pages/bible/1_samuel/25.txt", include_str!("starter/bible/1_samuel/25.txt")),
    ("data/pages/bible/1_samuel/26.txt", include_str!("starter/bible/1_samuel/26.txt")),
    ("data/pages/bible/1_samuel/27.txt", include_str!("starter/bible/1_samuel/27.txt")),
    ("data/pages/bible/1_samuel/28.txt", include_str!("starter/bible/1_samuel/28.txt")),
    ("data/pages/bible/1_samuel/29.txt", include_str!("starter/bible/1_samuel/29.txt")),
    ("data/pages/bible/1_samuel/30.txt", include_str!("starter/bible/1_samuel/30.txt")),
    ("data/pages/bible/1_samuel/31.txt", include_str!("starter/bible/1_samuel/31.txt")),
    ("data/pages/bible/1_samuel/start.txt", include_str!("starter/bible/1_samuel/start.txt")),
    ("data/pages/bible/2_samuel/1.txt", include_str!("starter/bible/2_samuel/1.txt")),
    ("data/pages/bible/2_samuel/2.txt", include_str!("starter/bible/2_samuel/2.txt")),
    ("data/pages/bible/2_samuel/3.txt", include_str!("starter/bible/2_samuel/3.txt")),
    ("data/pages/bible/2_samuel/4.txt", include_str!("starter/bible/2_samuel/4.txt")),
    ("data/pages/bible/2_samuel/5.txt", include_str!("starter/bible/2_samuel/5.txt")),
    ("data/pages/bible/2_samuel/6.txt", include_str!("starter/bible/2_samuel/6.txt")),
    ("data/pages/bible/2_samuel/7.txt", include_str!("starter/bible/2_samuel/7.txt")),
    ("data/pages/bible/2_samuel/8.txt", include_str!("starter/bible/2_samuel/8.txt")),
    ("data/pages/bible/2_samuel/9.txt", include_str!("starter/bible/2_samuel/9.txt")),
    ("data/pages/bible/2_samuel/10.txt", include_str!("starter/bible/2_samuel/10.txt")),
    ("data/pages/bible/2_samuel/11.txt", include_str!("starter/bible/2_samuel/11.txt")),
    ("data/pages/bible/2_samuel/12.txt", include_str!("starter/bible/2_samuel/12.txt")),
    ("data/pages/bible/2_samuel/13.txt", include_str!("starter/bible/2_samuel/13.txt")),
    ("data/pages/bible/2_samuel/14.txt", include_str!("starter/bible/2_samuel/14.txt")),
    ("data/pages/bible/2_samuel/15.txt", include_str!("starter/bible/2_samuel/15.txt")),
    ("data/pages/bible/2_samuel/16.txt", include_str!("starter/bible/2_samuel/16.txt")),
    ("data/pages/bible/2_samuel/17.txt", include_str!("starter/bible/2_samuel/17.txt")),
    ("data/pages/bible/2_samuel/18.txt", include_str!("starter/bible/2_samuel/18.txt")),
    ("data/pages/bible/2_samuel/19.txt", include_str!("starter/bible/2_samuel/19.txt")),
    ("data/pages/bible/2_samuel/20.txt", include_str!("starter/bible/2_samuel/20.txt")),
    ("data/pages/bible/2_samuel/21.txt", include_str!("starter/bible/2_samuel/21.txt")),
    ("data/pages/bible/2_samuel/22.txt", include_str!("starter/bible/2_samuel/22.txt")),
    ("data/pages/bible/2_samuel/23.txt", include_str!("starter/bible/2_samuel/23.txt")),
    ("data/pages/bible/2_samuel/24.txt", include_str!("starter/bible/2_samuel/24.txt")),
    ("data/pages/bible/2_samuel/start.txt", include_str!("starter/bible/2_samuel/start.txt")),
    ("data/pages/bible/1_kings/1.txt", include_str!("starter/bible/1_kings/1.txt")),
    ("data/pages/bible/1_kings/2.txt", include_str!("starter/bible/1_kings/2.txt")),
    ("data/pages/bible/1_kings/3.txt", include_str!("starter/bible/1_kings/3.txt")),
    ("data/pages/bible/1_kings/4.txt", include_str!("starter/bible/1_kings/4.txt")),
    ("data/pages/bible/1_kings/5.txt", include_str!("starter/bible/1_kings/5.txt")),
    ("data/pages/bible/1_kings/6.txt", include_str!("starter/bible/1_kings/6.txt")),
    ("data/pages/bible/1_kings/7.txt", include_str!("starter/bible/1_kings/7.txt")),
    ("data/pages/bible/1_kings/8.txt", include_str!("starter/bible/1_kings/8.txt")),
    ("data/pages/bible/1_kings/9.txt", include_str!("starter/bible/1_kings/9.txt")),
    ("data/pages/bible/1_kings/10.txt", include_str!("starter/bible/1_kings/10.txt")),
    ("data/pages/bible/1_kings/11.txt", include_str!("starter/bible/1_kings/11.txt")),
    ("data/pages/bible/1_kings/12.txt", include_str!("starter/bible/1_kings/12.txt")),
    ("data/pages/bible/1_kings/13.txt", include_str!("starter/bible/1_kings/13.txt")),
    ("data/pages/bible/1_kings/14.txt", include_str!("starter/bible/1_kings/14.txt")),
    ("data/pages/bible/1_kings/15.txt", include_str!("starter/bible/1_kings/15.txt")),
    ("data/pages/bible/1_kings/16.txt", include_str!("starter/bible/1_kings/16.txt")),
    ("data/pages/bible/1_kings/17.txt", include_str!("starter/bible/1_kings/17.txt")),
    ("data/pages/bible/1_kings/18.txt", include_str!("starter/bible/1_kings/18.txt")),
    ("data/pages/bible/1_kings/19.txt", include_str!("starter/bible/1_kings/19.txt")),
    ("data/pages/bible/1_kings/20.txt", include_str!("starter/bible/1_kings/20.txt")),
    ("data/pages/bible/1_kings/21.txt", include_str!("starter/bible/1_kings/21.txt")),
    ("data/pages/bible/1_kings/22.txt", include_str!("starter/bible/1_kings/22.txt")),
    ("data/pages/bible/1_kings/start.txt", include_str!("starter/bible/1_kings/start.txt")),
    ("data/pages/bible/2_kings/1.txt", include_str!("starter/bible/2_kings/1.txt")),
    ("data/pages/bible/2_kings/2.txt", include_str!("starter/bible/2_kings/2.txt")),
    ("data/pages/bible/2_kings/3.txt", include_str!("starter/bible/2_kings/3.txt")),
    ("data/pages/bible/2_kings/4.txt", include_str!("starter/bible/2_kings/4.txt")),
    ("data/pages/bible/2_kings/5.txt", include_str!("starter/bible/2_kings/5.txt")),
    ("data/pages/bible/2_kings/6.txt", include_str!("starter/bible/2_kings/6.txt")),
    ("data/pages/bible/2_kings/7.txt", include_str!("starter/bible/2_kings/7.txt")),
    ("data/pages/bible/2_kings/8.txt", include_str!("starter/bible/2_kings/8.txt")),
    ("data/pages/bible/2_kings/9.txt", include_str!("starter/bible/2_kings/9.txt")),
    ("data/pages/bible/2_kings/10.txt", include_str!("starter/bible/2_kings/10.txt")),
    ("data/pages/bible/2_kings/11.txt", include_str!("starter/bible/2_kings/11.txt")),
    ("data/pages/bible/2_kings/12.txt", include_str!("starter/bible/2_kings/12.txt")),
    ("data/pages/bible/2_kings/13.txt", include_str!("starter/bible/2_kings/13.txt")),
    ("data/pages/bible/2_kings/14.txt", include_str!("starter/bible/2_kings/14.txt")),
    ("data/pages/bible/2_kings/15.txt", include_str!("starter/bible/2_kings/15.txt")),
    ("data/pages/bible/2_kings/16.txt", include_str!("starter/bible/2_kings/16.txt")),
    ("data/pages/bible/2_kings/17.txt", include_str!("starter/bible/2_kings/17.txt")),
    ("data/pages/bible/2_kings/18.txt", include_str!("starter/bible/2_kings/18.txt")),
    ("data/pages/bible/2_kings/19.txt", include_str!("starter/bible/2_kings/19.txt")),
    ("data/pages/bible/2_kings/20.txt", include_str!("starter/bible/2_kings/20.txt")),
    ("data/pages/bible/2_kings/21.txt", include_str!("starter/bible/2_kings/21.txt")),
    ("data/pages/bible/2_kings/22.txt", include_str!("starter/bible/2_kings/22.txt")),
    ("data/pages/bible/2_kings/23.txt", include_str!("starter/bible/2_kings/23.txt")),
    ("data/pages/bible/2_kings/24.txt", include_str!("starter/bible/2_kings/24.txt")),
    ("data/pages/bible/2_kings/25.txt", include_str!("starter/bible/2_kings/25.txt")),
    ("data/pages/bible/2_kings/start.txt", include_str!("starter/bible/2_kings/start.txt")),
    ("data/pages/bible/1_chronicles/1.txt", include_str!("starter/bible/1_chronicles/1.txt")),
    ("data/pages/bible/1_chronicles/2.txt", include_str!("starter/bible/1_chronicles/2.txt")),
    ("data/pages/bible/1_chronicles/3.txt", include_str!("starter/bible/1_chronicles/3.txt")),
    ("data/pages/bible/1_chronicles/4.txt", include_str!("starter/bible/1_chronicles/4.txt")),
    ("data/pages/bible/1_chronicles/5.txt", include_str!("starter/bible/1_chronicles/5.txt")),
    ("data/pages/bible/1_chronicles/6.txt", include_str!("starter/bible/1_chronicles/6.txt")),
    ("data/pages/bible/1_chronicles/7.txt", include_str!("starter/bible/1_chronicles/7.txt")),
    ("data/pages/bible/1_chronicles/8.txt", include_str!("starter/bible/1_chronicles/8.txt")),
    ("data/pages/bible/1_chronicles/9.txt", include_str!("starter/bible/1_chronicles/9.txt")),
    ("data/pages/bible/1_chronicles/10.txt", include_str!("starter/bible/1_chronicles/10.txt")),
    ("data/pages/bible/1_chronicles/11.txt", include_str!("starter/bible/1_chronicles/11.txt")),
    ("data/pages/bible/1_chronicles/12.txt", include_str!("starter/bible/1_chronicles/12.txt")),
    ("data/pages/bible/1_chronicles/13.txt", include_str!("starter/bible/1_chronicles/13.txt")),
    ("data/pages/bible/1_chronicles/14.txt", include_str!("starter/bible/1_chronicles/14.txt")),
    ("data/pages/bible/1_chronicles/15.txt", include_str!("starter/bible/1_chronicles/15.txt")),
    ("data/pages/bible/1_chronicles/16.txt", include_str!("starter/bible/1_chronicles/16.txt")),
    ("data/pages/bible/1_chronicles/17.txt", include_str!("starter/bible/1_chronicles/17.txt")),
    ("data/pages/bible/1_chronicles/18.txt", include_str!("starter/bible/1_chronicles/18.txt")),
    ("data/pages/bible/1_chronicles/19.txt", include_str!("starter/bible/1_chronicles/19.txt")),
    ("data/pages/bible/1_chronicles/20.txt", include_str!("starter/bible/1_chronicles/20.txt")),
    ("data/pages/bible/1_chronicles/21.txt", include_str!("starter/bible/1_chronicles/21.txt")),
    ("data/pages/bible/1_chronicles/22.txt", include_str!("starter/bible/1_chronicles/22.txt")),
    ("data/pages/bible/1_chronicles/23.txt", include_str!("starter/bible/1_chronicles/23.txt")),
    ("data/pages/bible/1_chronicles/24.txt", include_str!("starter/bible/1_chronicles/24.txt")),
    ("data/pages/bible/1_chronicles/25.txt", include_str!("starter/bible/1_chronicles/25.txt")),
    ("data/pages/bible/1_chronicles/26.txt", include_str!("starter/bible/1_chronicles/26.txt")),
    ("data/pages/bible/1_chronicles/27.txt", include_str!("starter/bible/1_chronicles/27.txt")),
    ("data/pages/bible/1_chronicles/28.txt", include_str!("starter/bible/1_chronicles/28.txt")),
    ("data/pages/bible/1_chronicles/29.txt", include_str!("starter/bible/1_chronicles/29.txt")),
    ("data/pages/bible/1_chronicles/start.txt", include_str!("starter/bible/1_chronicles/start.txt")),
    ("data/pages/bible/2_chronicles/1.txt", include_str!("starter/bible/2_chronicles/1.txt")),
    ("data/pages/bible/2_chronicles/2.txt", include_str!("starter/bible/2_chronicles/2.txt")),
    ("data/pages/bible/2_chronicles/3.txt", include_str!("starter/bible/2_chronicles/3.txt")),
    ("data/pages/bible/2_chronicles/4.txt", include_str!("starter/bible/2_chronicles/4.txt")),
    ("data/pages/bible/2_chronicles/5.txt", include_str!("starter/bible/2_chronicles/5.txt")),
    ("data/pages/bible/2_chronicles/6.txt", include_str!("starter/bible/2_chronicles/6.txt")),
    ("data/pages/bible/2_chronicles/7.txt", include_str!("starter/bible/2_chronicles/7.txt")),
    ("data/pages/bible/2_chronicles/8.txt", include_str!("starter/bible/2_chronicles/8.txt")),
    ("data/pages/bible/2_chronicles/9.txt", include_str!("starter/bible/2_chronicles/9.txt")),
    ("data/pages/bible/2_chronicles/10.txt", include_str!("starter/bible/2_chronicles/10.txt")),
    ("data/pages/bible/2_chronicles/11.txt", include_str!("starter/bible/2_chronicles/11.txt")),
    ("data/pages/bible/2_chronicles/12.txt", include_str!("starter/bible/2_chronicles/12.txt")),
    ("data/pages/bible/2_chronicles/13.txt", include_str!("starter/bible/2_chronicles/13.txt")),
    ("data/pages/bible/2_chronicles/14.txt", include_str!("starter/bible/2_chronicles/14.txt")),
    ("data/pages/bible/2_chronicles/15.txt", include_str!("starter/bible/2_chronicles/15.txt")),
    ("data/pages/bible/2_chronicles/16.txt", include_str!("starter/bible/2_chronicles/16.txt")),
    ("data/pages/bible/2_chronicles/17.txt", include_str!("starter/bible/2_chronicles/17.txt")),
    ("data/pages/bible/2_chronicles/18.txt", include_str!("starter/bible/2_chronicles/18.txt")),
    ("data/pages/bible/2_chronicles/19.txt", include_str!("starter/bible/2_chronicles/19.txt")),
    ("data/pages/bible/2_chronicles/20.txt", include_str!("starter/bible/2_chronicles/20.txt")),
    ("data/pages/bible/2_chronicles/21.txt", include_str!("starter/bible/2_chronicles/21.txt")),
    ("data/pages/bible/2_chronicles/22.txt", include_str!("starter/bible/2_chronicles/22.txt")),
    ("data/pages/bible/2_chronicles/23.txt", include_str!("starter/bible/2_chronicles/23.txt")),
    ("data/pages/bible/2_chronicles/24.txt", include_str!("starter/bible/2_chronicles/24.txt")),
    ("data/pages/bible/2_chronicles/25.txt", include_str!("starter/bible/2_chronicles/25.txt")),
    ("data/pages/bible/2_chronicles/26.txt", include_str!("starter/bible/2_chronicles/26.txt")),
    ("data/pages/bible/2_chronicles/27.txt", include_str!("starter/bible/2_chronicles/27.txt")),
    ("data/pages/bible/2_chronicles/28.txt", include_str!("starter/bible/2_chronicles/28.txt")),
    ("data/pages/bible/2_chronicles/29.txt", include_str!("starter/bible/2_chronicles/29.txt")),
    ("data/pages/bible/2_chronicles/30.txt", include_str!("starter/bible/2_chronicles/30.txt")),
    ("data/pages/bible/2_chronicles/31.txt", include_str!("starter/bible/2_chronicles/31.txt")),
    ("data/pages/bible/2_chronicles/32.txt", include_str!("starter/bible/2_chronicles/32.txt")),
    ("data/pages/bible/2_chronicles/33.txt", include_str!("starter/bible/2_chronicles/33.txt")),
    ("data/pages/bible/2_chronicles/34.txt", include_str!("starter/bible/2_chronicles/34.txt")),
    ("data/pages/bible/2_chronicles/35.txt", include_str!("starter/bible/2_chronicles/35.txt")),
    ("data/pages/bible/2_chronicles/36.txt", include_str!("starter/bible/2_chronicles/36.txt")),
    ("data/pages/bible/2_chronicles/start.txt", include_str!("starter/bible/2_chronicles/start.txt")),
    ("data/pages/bible/ezra/1.txt", include_str!("starter/bible/ezra/1.txt")),
    ("data/pages/bible/ezra/2.txt", include_str!("starter/bible/ezra/2.txt")),
    ("data/pages/bible/ezra/3.txt", include_str!("starter/bible/ezra/3.txt")),
    ("data/pages/bible/ezra/4.txt", include_str!("starter/bible/ezra/4.txt")),
    ("data/pages/bible/ezra/5.txt", include_str!("starter/bible/ezra/5.txt")),
    ("data/pages/bible/ezra/6.txt", include_str!("starter/bible/ezra/6.txt")),
    ("data/pages/bible/ezra/7.txt", include_str!("starter/bible/ezra/7.txt")),
    ("data/pages/bible/ezra/8.txt", include_str!("starter/bible/ezra/8.txt")),
    ("data/pages/bible/ezra/9.txt", include_str!("starter/bible/ezra/9.txt")),
    ("data/pages/bible/ezra/10.txt", include_str!("starter/bible/ezra/10.txt")),
    ("data/pages/bible/ezra/start.txt", include_str!("starter/bible/ezra/start.txt")),
    ("data/pages/bible/nehemiah/1.txt", include_str!("starter/bible/nehemiah/1.txt")),
    ("data/pages/bible/nehemiah/2.txt", include_str!("starter/bible/nehemiah/2.txt")),
    ("data/pages/bible/nehemiah/3.txt", include_str!("starter/bible/nehemiah/3.txt")),
    ("data/pages/bible/nehemiah/4.txt", include_str!("starter/bible/nehemiah/4.txt")),
    ("data/pages/bible/nehemiah/5.txt", include_str!("starter/bible/nehemiah/5.txt")),
    ("data/pages/bible/nehemiah/6.txt", include_str!("starter/bible/nehemiah/6.txt")),
    ("data/pages/bible/nehemiah/7.txt", include_str!("starter/bible/nehemiah/7.txt")),
    ("data/pages/bible/nehemiah/8.txt", include_str!("starter/bible/nehemiah/8.txt")),
    ("data/pages/bible/nehemiah/9.txt", include_str!("starter/bible/nehemiah/9.txt")),
    ("data/pages/bible/nehemiah/10.txt", include_str!("starter/bible/nehemiah/10.txt")),
    ("data/pages/bible/nehemiah/11.txt", include_str!("starter/bible/nehemiah/11.txt")),
    ("data/pages/bible/nehemiah/12.txt", include_str!("starter/bible/nehemiah/12.txt")),
    ("data/pages/bible/nehemiah/13.txt", include_str!("starter/bible/nehemiah/13.txt")),
    ("data/pages/bible/nehemiah/start.txt", include_str!("starter/bible/nehemiah/start.txt")),
    ("data/pages/bible/esther/1.txt", include_str!("starter/bible/esther/1.txt")),
    ("data/pages/bible/esther/2.txt", include_str!("starter/bible/esther/2.txt")),
    ("data/pages/bible/esther/3.txt", include_str!("starter/bible/esther/3.txt")),
    ("data/pages/bible/esther/4.txt", include_str!("starter/bible/esther/4.txt")),
    ("data/pages/bible/esther/5.txt", include_str!("starter/bible/esther/5.txt")),
    ("data/pages/bible/esther/6.txt", include_str!("starter/bible/esther/6.txt")),
    ("data/pages/bible/esther/7.txt", include_str!("starter/bible/esther/7.txt")),
    ("data/pages/bible/esther/8.txt", include_str!("starter/bible/esther/8.txt")),
    ("data/pages/bible/esther/9.txt", include_str!("starter/bible/esther/9.txt")),
    ("data/pages/bible/esther/10.txt", include_str!("starter/bible/esther/10.txt")),
    ("data/pages/bible/esther/start.txt", include_str!("starter/bible/esther/start.txt")),
    ("data/pages/bible/job/1.txt", include_str!("starter/bible/job/1.txt")),
    ("data/pages/bible/job/2.txt", include_str!("starter/bible/job/2.txt")),
    ("data/pages/bible/job/3.txt", include_str!("starter/bible/job/3.txt")),
    ("data/pages/bible/job/4.txt", include_str!("starter/bible/job/4.txt")),
    ("data/pages/bible/job/5.txt", include_str!("starter/bible/job/5.txt")),
    ("data/pages/bible/job/6.txt", include_str!("starter/bible/job/6.txt")),
    ("data/pages/bible/job/7.txt", include_str!("starter/bible/job/7.txt")),
    ("data/pages/bible/job/8.txt", include_str!("starter/bible/job/8.txt")),
    ("data/pages/bible/job/9.txt", include_str!("starter/bible/job/9.txt")),
    ("data/pages/bible/job/10.txt", include_str!("starter/bible/job/10.txt")),
    ("data/pages/bible/job/11.txt", include_str!("starter/bible/job/11.txt")),
    ("data/pages/bible/job/12.txt", include_str!("starter/bible/job/12.txt")),
    ("data/pages/bible/job/13.txt", include_str!("starter/bible/job/13.txt")),
    ("data/pages/bible/job/14.txt", include_str!("starter/bible/job/14.txt")),
    ("data/pages/bible/job/15.txt", include_str!("starter/bible/job/15.txt")),
    ("data/pages/bible/job/16.txt", include_str!("starter/bible/job/16.txt")),
    ("data/pages/bible/job/17.txt", include_str!("starter/bible/job/17.txt")),
    ("data/pages/bible/job/18.txt", include_str!("starter/bible/job/18.txt")),
    ("data/pages/bible/job/19.txt", include_str!("starter/bible/job/19.txt")),
    ("data/pages/bible/job/20.txt", include_str!("starter/bible/job/20.txt")),
    ("data/pages/bible/job/21.txt", include_str!("starter/bible/job/21.txt")),
    ("data/pages/bible/job/22.txt", include_str!("starter/bible/job/22.txt")),
    ("data/pages/bible/job/23.txt", include_str!("starter/bible/job/23.txt")),
    ("data/pages/bible/job/24.txt", include_str!("starter/bible/job/24.txt")),
    ("data/pages/bible/job/25.txt", include_str!("starter/bible/job/25.txt")),
    ("data/pages/bible/job/26.txt", include_str!("starter/bible/job/26.txt")),
    ("data/pages/bible/job/27.txt", include_str!("starter/bible/job/27.txt")),
    ("data/pages/bible/job/28.txt", include_str!("starter/bible/job/28.txt")),
    ("data/pages/bible/job/29.txt", include_str!("starter/bible/job/29.txt")),
    ("data/pages/bible/job/30.txt", include_str!("starter/bible/job/30.txt")),
    ("data/pages/bible/job/31.txt", include_str!("starter/bible/job/31.txt")),
    ("data/pages/bible/job/32.txt", include_str!("starter/bible/job/32.txt")),
    ("data/pages/bible/job/33.txt", include_str!("starter/bible/job/33.txt")),
    ("data/pages/bible/job/34.txt", include_str!("starter/bible/job/34.txt")),
    ("data/pages/bible/job/35.txt", include_str!("starter/bible/job/35.txt")),
    ("data/pages/bible/job/36.txt", include_str!("starter/bible/job/36.txt")),
    ("data/pages/bible/job/37.txt", include_str!("starter/bible/job/37.txt")),
    ("data/pages/bible/job/38.txt", include_str!("starter/bible/job/38.txt")),
    ("data/pages/bible/job/39.txt", include_str!("starter/bible/job/39.txt")),
    ("data/pages/bible/job/40.txt", include_str!("starter/bible/job/40.txt")),
    ("data/pages/bible/job/41.txt", include_str!("starter/bible/job/41.txt")),
    ("data/pages/bible/job/42.txt", include_str!("starter/bible/job/42.txt")),
    ("data/pages/bible/job/start.txt", include_str!("starter/bible/job/start.txt")),
    ("data/pages/bible/psalms/1.txt", include_str!("starter/bible/psalms/1.txt")),
    ("data/pages/bible/psalms/2.txt", include_str!("starter/bible/psalms/2.txt")),
    ("data/pages/bible/psalms/3.txt", include_str!("starter/bible/psalms/3.txt")),
    ("data/pages/bible/psalms/4.txt", include_str!("starter/bible/psalms/4.txt")),
    ("data/pages/bible/psalms/5.txt", include_str!("starter/bible/psalms/5.txt")),
    ("data/pages/bible/psalms/6.txt", include_str!("starter/bible/psalms/6.txt")),
    ("data/pages/bible/psalms/7.txt", include_str!("starter/bible/psalms/7.txt")),
    ("data/pages/bible/psalms/8.txt", include_str!("starter/bible/psalms/8.txt")),
    ("data/pages/bible/psalms/9.txt", include_str!("starter/bible/psalms/9.txt")),
    ("data/pages/bible/psalms/10.txt", include_str!("starter/bible/psalms/10.txt")),
    ("data/pages/bible/psalms/11.txt", include_str!("starter/bible/psalms/11.txt")),
    ("data/pages/bible/psalms/12.txt", include_str!("starter/bible/psalms/12.txt")),
    ("data/pages/bible/psalms/13.txt", include_str!("starter/bible/psalms/13.txt")),
    ("data/pages/bible/psalms/14.txt", include_str!("starter/bible/psalms/14.txt")),
    ("data/pages/bible/psalms/15.txt", include_str!("starter/bible/psalms/15.txt")),
    ("data/pages/bible/psalms/16.txt", include_str!("starter/bible/psalms/16.txt")),
    ("data/pages/bible/psalms/17.txt", include_str!("starter/bible/psalms/17.txt")),
    ("data/pages/bible/psalms/18.txt", include_str!("starter/bible/psalms/18.txt")),
    ("data/pages/bible/psalms/19.txt", include_str!("starter/bible/psalms/19.txt")),
    ("data/pages/bible/psalms/20.txt", include_str!("starter/bible/psalms/20.txt")),
    ("data/pages/bible/psalms/21.txt", include_str!("starter/bible/psalms/21.txt")),
    ("data/pages/bible/psalms/22.txt", include_str!("starter/bible/psalms/22.txt")),
    ("data/pages/bible/psalms/23.txt", include_str!("starter/bible/psalms/23.txt")),
    ("data/pages/bible/psalms/24.txt", include_str!("starter/bible/psalms/24.txt")),
    ("data/pages/bible/psalms/25.txt", include_str!("starter/bible/psalms/25.txt")),
    ("data/pages/bible/psalms/26.txt", include_str!("starter/bible/psalms/26.txt")),
    ("data/pages/bible/psalms/27.txt", include_str!("starter/bible/psalms/27.txt")),
    ("data/pages/bible/psalms/28.txt", include_str!("starter/bible/psalms/28.txt")),
    ("data/pages/bible/psalms/29.txt", include_str!("starter/bible/psalms/29.txt")),
    ("data/pages/bible/psalms/30.txt", include_str!("starter/bible/psalms/30.txt")),
    ("data/pages/bible/psalms/31.txt", include_str!("starter/bible/psalms/31.txt")),
    ("data/pages/bible/psalms/32.txt", include_str!("starter/bible/psalms/32.txt")),
    ("data/pages/bible/psalms/33.txt", include_str!("starter/bible/psalms/33.txt")),
    ("data/pages/bible/psalms/34.txt", include_str!("starter/bible/psalms/34.txt")),
    ("data/pages/bible/psalms/35.txt", include_str!("starter/bible/psalms/35.txt")),
    ("data/pages/bible/psalms/36.txt", include_str!("starter/bible/psalms/36.txt")),
    ("data/pages/bible/psalms/37.txt", include_str!("starter/bible/psalms/37.txt")),
    ("data/pages/bible/psalms/38.txt", include_str!("starter/bible/psalms/38.txt")),
    ("data/pages/bible/psalms/39.txt", include_str!("starter/bible/psalms/39.txt")),
    ("data/pages/bible/psalms/40.txt", include_str!("starter/bible/psalms/40.txt")),
    ("data/pages/bible/psalms/41.txt", include_str!("starter/bible/psalms/41.txt")),
    ("data/pages/bible/psalms/42.txt", include_str!("starter/bible/psalms/42.txt")),
    ("data/pages/bible/psalms/43.txt", include_str!("starter/bible/psalms/43.txt")),
    ("data/pages/bible/psalms/44.txt", include_str!("starter/bible/psalms/44.txt")),
    ("data/pages/bible/psalms/45.txt", include_str!("starter/bible/psalms/45.txt")),
    ("data/pages/bible/psalms/46.txt", include_str!("starter/bible/psalms/46.txt")),
    ("data/pages/bible/psalms/47.txt", include_str!("starter/bible/psalms/47.txt")),
    ("data/pages/bible/psalms/48.txt", include_str!("starter/bible/psalms/48.txt")),
    ("data/pages/bible/psalms/49.txt", include_str!("starter/bible/psalms/49.txt")),
    ("data/pages/bible/psalms/50.txt", include_str!("starter/bible/psalms/50.txt")),
    ("data/pages/bible/psalms/51.txt", include_str!("starter/bible/psalms/51.txt")),
    ("data/pages/bible/psalms/52.txt", include_str!("starter/bible/psalms/52.txt")),
    ("data/pages/bible/psalms/53.txt", include_str!("starter/bible/psalms/53.txt")),
    ("data/pages/bible/psalms/54.txt", include_str!("starter/bible/psalms/54.txt")),
    ("data/pages/bible/psalms/55.txt", include_str!("starter/bible/psalms/55.txt")),
    ("data/pages/bible/psalms/56.txt", include_str!("starter/bible/psalms/56.txt")),
    ("data/pages/bible/psalms/57.txt", include_str!("starter/bible/psalms/57.txt")),
    ("data/pages/bible/psalms/58.txt", include_str!("starter/bible/psalms/58.txt")),
    ("data/pages/bible/psalms/59.txt", include_str!("starter/bible/psalms/59.txt")),
    ("data/pages/bible/psalms/60.txt", include_str!("starter/bible/psalms/60.txt")),
    ("data/pages/bible/psalms/61.txt", include_str!("starter/bible/psalms/61.txt")),
    ("data/pages/bible/psalms/62.txt", include_str!("starter/bible/psalms/62.txt")),
    ("data/pages/bible/psalms/63.txt", include_str!("starter/bible/psalms/63.txt")),
    ("data/pages/bible/psalms/64.txt", include_str!("starter/bible/psalms/64.txt")),
    ("data/pages/bible/psalms/65.txt", include_str!("starter/bible/psalms/65.txt")),
    ("data/pages/bible/psalms/66.txt", include_str!("starter/bible/psalms/66.txt")),
    ("data/pages/bible/psalms/67.txt", include_str!("starter/bible/psalms/67.txt")),
    ("data/pages/bible/psalms/68.txt", include_str!("starter/bible/psalms/68.txt")),
    ("data/pages/bible/psalms/69.txt", include_str!("starter/bible/psalms/69.txt")),
    ("data/pages/bible/psalms/70.txt", include_str!("starter/bible/psalms/70.txt")),
    ("data/pages/bible/psalms/71.txt", include_str!("starter/bible/psalms/71.txt")),
    ("data/pages/bible/psalms/72.txt", include_str!("starter/bible/psalms/72.txt")),
    ("data/pages/bible/psalms/73.txt", include_str!("starter/bible/psalms/73.txt")),
    ("data/pages/bible/psalms/74.txt", include_str!("starter/bible/psalms/74.txt")),
    ("data/pages/bible/psalms/75.txt", include_str!("starter/bible/psalms/75.txt")),
    ("data/pages/bible/psalms/76.txt", include_str!("starter/bible/psalms/76.txt")),
    ("data/pages/bible/psalms/77.txt", include_str!("starter/bible/psalms/77.txt")),
    ("data/pages/bible/psalms/78.txt", include_str!("starter/bible/psalms/78.txt")),
    ("data/pages/bible/psalms/79.txt", include_str!("starter/bible/psalms/79.txt")),
    ("data/pages/bible/psalms/80.txt", include_str!("starter/bible/psalms/80.txt")),
    ("data/pages/bible/psalms/81.txt", include_str!("starter/bible/psalms/81.txt")),
    ("data/pages/bible/psalms/82.txt", include_str!("starter/bible/psalms/82.txt")),
    ("data/pages/bible/psalms/83.txt", include_str!("starter/bible/psalms/83.txt")),
    ("data/pages/bible/psalms/84.txt", include_str!("starter/bible/psalms/84.txt")),
    ("data/pages/bible/psalms/85.txt", include_str!("starter/bible/psalms/85.txt")),
    ("data/pages/bible/psalms/86.txt", include_str!("starter/bible/psalms/86.txt")),
    ("data/pages/bible/psalms/87.txt", include_str!("starter/bible/psalms/87.txt")),
    ("data/pages/bible/psalms/88.txt", include_str!("starter/bible/psalms/88.txt")),
    ("data/pages/bible/psalms/89.txt", include_str!("starter/bible/psalms/89.txt")),
    ("data/pages/bible/psalms/90.txt", include_str!("starter/bible/psalms/90.txt")),
    ("data/pages/bible/psalms/91.txt", include_str!("starter/bible/psalms/91.txt")),
    ("data/pages/bible/psalms/92.txt", include_str!("starter/bible/psalms/92.txt")),
    ("data/pages/bible/psalms/93.txt", include_str!("starter/bible/psalms/93.txt")),
    ("data/pages/bible/psalms/94.txt", include_str!("starter/bible/psalms/94.txt")),
    ("data/pages/bible/psalms/95.txt", include_str!("starter/bible/psalms/95.txt")),
    ("data/pages/bible/psalms/96.txt", include_str!("starter/bible/psalms/96.txt")),
    ("data/pages/bible/psalms/97.txt", include_str!("starter/bible/psalms/97.txt")),
    ("data/pages/bible/psalms/98.txt", include_str!("starter/bible/psalms/98.txt")),
    ("data/pages/bible/psalms/99.txt", include_str!("starter/bible/psalms/99.txt")),
    ("data/pages/bible/psalms/100.txt", include_str!("starter/bible/psalms/100.txt")),
    ("data/pages/bible/psalms/101.txt", include_str!("starter/bible/psalms/101.txt")),
    ("data/pages/bible/psalms/102.txt", include_str!("starter/bible/psalms/102.txt")),
    ("data/pages/bible/psalms/103.txt", include_str!("starter/bible/psalms/103.txt")),
    ("data/pages/bible/psalms/104.txt", include_str!("starter/bible/psalms/104.txt")),
    ("data/pages/bible/psalms/105.txt", include_str!("starter/bible/psalms/105.txt")),
    ("data/pages/bible/psalms/106.txt", include_str!("starter/bible/psalms/106.txt")),
    ("data/pages/bible/psalms/107.txt", include_str!("starter/bible/psalms/107.txt")),
    ("data/pages/bible/psalms/108.txt", include_str!("starter/bible/psalms/108.txt")),
    ("data/pages/bible/psalms/109.txt", include_str!("starter/bible/psalms/109.txt")),
    ("data/pages/bible/psalms/110.txt", include_str!("starter/bible/psalms/110.txt")),
    ("data/pages/bible/psalms/111.txt", include_str!("starter/bible/psalms/111.txt")),
    ("data/pages/bible/psalms/112.txt", include_str!("starter/bible/psalms/112.txt")),
    ("data/pages/bible/psalms/113.txt", include_str!("starter/bible/psalms/113.txt")),
    ("data/pages/bible/psalms/114.txt", include_str!("starter/bible/psalms/114.txt")),
    ("data/pages/bible/psalms/115.txt", include_str!("starter/bible/psalms/115.txt")),
    ("data/pages/bible/psalms/116.txt", include_str!("starter/bible/psalms/116.txt")),
    ("data/pages/bible/psalms/117.txt", include_str!("starter/bible/psalms/117.txt")),
    ("data/pages/bible/psalms/118.txt", include_str!("starter/bible/psalms/118.txt")),
    ("data/pages/bible/psalms/119.txt", include_str!("starter/bible/psalms/119.txt")),
    ("data/pages/bible/psalms/120.txt", include_str!("starter/bible/psalms/120.txt")),
    ("data/pages/bible/psalms/121.txt", include_str!("starter/bible/psalms/121.txt")),
    ("data/pages/bible/psalms/122.txt", include_str!("starter/bible/psalms/122.txt")),
    ("data/pages/bible/psalms/123.txt", include_str!("starter/bible/psalms/123.txt")),
    ("data/pages/bible/psalms/124.txt", include_str!("starter/bible/psalms/124.txt")),
    ("data/pages/bible/psalms/125.txt", include_str!("starter/bible/psalms/125.txt")),
    ("data/pages/bible/psalms/126.txt", include_str!("starter/bible/psalms/126.txt")),
    ("data/pages/bible/psalms/127.txt", include_str!("starter/bible/psalms/127.txt")),
    ("data/pages/bible/psalms/128.txt", include_str!("starter/bible/psalms/128.txt")),
    ("data/pages/bible/psalms/129.txt", include_str!("starter/bible/psalms/129.txt")),
    ("data/pages/bible/psalms/130.txt", include_str!("starter/bible/psalms/130.txt")),
    ("data/pages/bible/psalms/131.txt", include_str!("starter/bible/psalms/131.txt")),
    ("data/pages/bible/psalms/132.txt", include_str!("starter/bible/psalms/132.txt")),
    ("data/pages/bible/psalms/133.txt", include_str!("starter/bible/psalms/133.txt")),
    ("data/pages/bible/psalms/134.txt", include_str!("starter/bible/psalms/134.txt")),
    ("data/pages/bible/psalms/135.txt", include_str!("starter/bible/psalms/135.txt")),
    ("data/pages/bible/psalms/136.txt", include_str!("starter/bible/psalms/136.txt")),
    ("data/pages/bible/psalms/137.txt", include_str!("starter/bible/psalms/137.txt")),
    ("data/pages/bible/psalms/138.txt", include_str!("starter/bible/psalms/138.txt")),
    ("data/pages/bible/psalms/139.txt", include_str!("starter/bible/psalms/139.txt")),
    ("data/pages/bible/psalms/140.txt", include_str!("starter/bible/psalms/140.txt")),
    ("data/pages/bible/psalms/141.txt", include_str!("starter/bible/psalms/141.txt")),
    ("data/pages/bible/psalms/142.txt", include_str!("starter/bible/psalms/142.txt")),
    ("data/pages/bible/psalms/143.txt", include_str!("starter/bible/psalms/143.txt")),
    ("data/pages/bible/psalms/144.txt", include_str!("starter/bible/psalms/144.txt")),
    ("data/pages/bible/psalms/145.txt", include_str!("starter/bible/psalms/145.txt")),
    ("data/pages/bible/psalms/146.txt", include_str!("starter/bible/psalms/146.txt")),
    ("data/pages/bible/psalms/147.txt", include_str!("starter/bible/psalms/147.txt")),
    ("data/pages/bible/psalms/148.txt", include_str!("starter/bible/psalms/148.txt")),
    ("data/pages/bible/psalms/149.txt", include_str!("starter/bible/psalms/149.txt")),
    ("data/pages/bible/psalms/150.txt", include_str!("starter/bible/psalms/150.txt")),
    ("data/pages/bible/psalms/start.txt", include_str!("starter/bible/psalms/start.txt")),
    ("data/pages/bible/proverbs/1.txt", include_str!("starter/bible/proverbs/1.txt")),
    ("data/pages/bible/proverbs/2.txt", include_str!("starter/bible/proverbs/2.txt")),
    ("data/pages/bible/proverbs/3.txt", include_str!("starter/bible/proverbs/3.txt")),
    ("data/pages/bible/proverbs/4.txt", include_str!("starter/bible/proverbs/4.txt")),
    ("data/pages/bible/proverbs/5.txt", include_str!("starter/bible/proverbs/5.txt")),
    ("data/pages/bible/proverbs/6.txt", include_str!("starter/bible/proverbs/6.txt")),
    ("data/pages/bible/proverbs/7.txt", include_str!("starter/bible/proverbs/7.txt")),
    ("data/pages/bible/proverbs/8.txt", include_str!("starter/bible/proverbs/8.txt")),
    ("data/pages/bible/proverbs/9.txt", include_str!("starter/bible/proverbs/9.txt")),
    ("data/pages/bible/proverbs/10.txt", include_str!("starter/bible/proverbs/10.txt")),
    ("data/pages/bible/proverbs/11.txt", include_str!("starter/bible/proverbs/11.txt")),
    ("data/pages/bible/proverbs/12.txt", include_str!("starter/bible/proverbs/12.txt")),
    ("data/pages/bible/proverbs/13.txt", include_str!("starter/bible/proverbs/13.txt")),
    ("data/pages/bible/proverbs/14.txt", include_str!("starter/bible/proverbs/14.txt")),
    ("data/pages/bible/proverbs/15.txt", include_str!("starter/bible/proverbs/15.txt")),
    ("data/pages/bible/proverbs/16.txt", include_str!("starter/bible/proverbs/16.txt")),
    ("data/pages/bible/proverbs/17.txt", include_str!("starter/bible/proverbs/17.txt")),
    ("data/pages/bible/proverbs/18.txt", include_str!("starter/bible/proverbs/18.txt")),
    ("data/pages/bible/proverbs/19.txt", include_str!("starter/bible/proverbs/19.txt")),
    ("data/pages/bible/proverbs/20.txt", include_str!("starter/bible/proverbs/20.txt")),
    ("data/pages/bible/proverbs/21.txt", include_str!("starter/bible/proverbs/21.txt")),
    ("data/pages/bible/proverbs/22.txt", include_str!("starter/bible/proverbs/22.txt")),
    ("data/pages/bible/proverbs/23.txt", include_str!("starter/bible/proverbs/23.txt")),
    ("data/pages/bible/proverbs/24.txt", include_str!("starter/bible/proverbs/24.txt")),
    ("data/pages/bible/proverbs/25.txt", include_str!("starter/bible/proverbs/25.txt")),
    ("data/pages/bible/proverbs/26.txt", include_str!("starter/bible/proverbs/26.txt")),
    ("data/pages/bible/proverbs/27.txt", include_str!("starter/bible/proverbs/27.txt")),
    ("data/pages/bible/proverbs/28.txt", include_str!("starter/bible/proverbs/28.txt")),
    ("data/pages/bible/proverbs/29.txt", include_str!("starter/bible/proverbs/29.txt")),
    ("data/pages/bible/proverbs/30.txt", include_str!("starter/bible/proverbs/30.txt")),
    ("data/pages/bible/proverbs/31.txt", include_str!("starter/bible/proverbs/31.txt")),
    ("data/pages/bible/proverbs/start.txt", include_str!("starter/bible/proverbs/start.txt")),
    ("data/pages/bible/ecclesiastes/1.txt", include_str!("starter/bible/ecclesiastes/1.txt")),
    ("data/pages/bible/ecclesiastes/2.txt", include_str!("starter/bible/ecclesiastes/2.txt")),
    ("data/pages/bible/ecclesiastes/3.txt", include_str!("starter/bible/ecclesiastes/3.txt")),
    ("data/pages/bible/ecclesiastes/4.txt", include_str!("starter/bible/ecclesiastes/4.txt")),
    ("data/pages/bible/ecclesiastes/5.txt", include_str!("starter/bible/ecclesiastes/5.txt")),
    ("data/pages/bible/ecclesiastes/6.txt", include_str!("starter/bible/ecclesiastes/6.txt")),
    ("data/pages/bible/ecclesiastes/7.txt", include_str!("starter/bible/ecclesiastes/7.txt")),
    ("data/pages/bible/ecclesiastes/8.txt", include_str!("starter/bible/ecclesiastes/8.txt")),
    ("data/pages/bible/ecclesiastes/9.txt", include_str!("starter/bible/ecclesiastes/9.txt")),
    ("data/pages/bible/ecclesiastes/10.txt", include_str!("starter/bible/ecclesiastes/10.txt")),
    ("data/pages/bible/ecclesiastes/11.txt", include_str!("starter/bible/ecclesiastes/11.txt")),
    ("data/pages/bible/ecclesiastes/12.txt", include_str!("starter/bible/ecclesiastes/12.txt")),
    ("data/pages/bible/ecclesiastes/start.txt", include_str!("starter/bible/ecclesiastes/start.txt")),
    ("data/pages/bible/song_of_solomon/1.txt", include_str!("starter/bible/song_of_solomon/1.txt")),
    ("data/pages/bible/song_of_solomon/2.txt", include_str!("starter/bible/song_of_solomon/2.txt")),
    ("data/pages/bible/song_of_solomon/3.txt", include_str!("starter/bible/song_of_solomon/3.txt")),
    ("data/pages/bible/song_of_solomon/4.txt", include_str!("starter/bible/song_of_solomon/4.txt")),
    ("data/pages/bible/song_of_solomon/5.txt", include_str!("starter/bible/song_of_solomon/5.txt")),
    ("data/pages/bible/song_of_solomon/6.txt", include_str!("starter/bible/song_of_solomon/6.txt")),
    ("data/pages/bible/song_of_solomon/7.txt", include_str!("starter/bible/song_of_solomon/7.txt")),
    ("data/pages/bible/song_of_solomon/8.txt", include_str!("starter/bible/song_of_solomon/8.txt")),
    ("data/pages/bible/song_of_solomon/start.txt", include_str!("starter/bible/song_of_solomon/start.txt")),
    ("data/pages/bible/isaiah/1.txt", include_str!("starter/bible/isaiah/1.txt")),
    ("data/pages/bible/isaiah/2.txt", include_str!("starter/bible/isaiah/2.txt")),
    ("data/pages/bible/isaiah/3.txt", include_str!("starter/bible/isaiah/3.txt")),
    ("data/pages/bible/isaiah/4.txt", include_str!("starter/bible/isaiah/4.txt")),
    ("data/pages/bible/isaiah/5.txt", include_str!("starter/bible/isaiah/5.txt")),
    ("data/pages/bible/isaiah/6.txt", include_str!("starter/bible/isaiah/6.txt")),
    ("data/pages/bible/isaiah/7.txt", include_str!("starter/bible/isaiah/7.txt")),
    ("data/pages/bible/isaiah/8.txt", include_str!("starter/bible/isaiah/8.txt")),
    ("data/pages/bible/isaiah/9.txt", include_str!("starter/bible/isaiah/9.txt")),
    ("data/pages/bible/isaiah/10.txt", include_str!("starter/bible/isaiah/10.txt")),
    ("data/pages/bible/isaiah/11.txt", include_str!("starter/bible/isaiah/11.txt")),
    ("data/pages/bible/isaiah/12.txt", include_str!("starter/bible/isaiah/12.txt")),
    ("data/pages/bible/isaiah/13.txt", include_str!("starter/bible/isaiah/13.txt")),
    ("data/pages/bible/isaiah/14.txt", include_str!("starter/bible/isaiah/14.txt")),
    ("data/pages/bible/isaiah/15.txt", include_str!("starter/bible/isaiah/15.txt")),
    ("data/pages/bible/isaiah/16.txt", include_str!("starter/bible/isaiah/16.txt")),
    ("data/pages/bible/isaiah/17.txt", include_str!("starter/bible/isaiah/17.txt")),
    ("data/pages/bible/isaiah/18.txt", include_str!("starter/bible/isaiah/18.txt")),
    ("data/pages/bible/isaiah/19.txt", include_str!("starter/bible/isaiah/19.txt")),
    ("data/pages/bible/isaiah/20.txt", include_str!("starter/bible/isaiah/20.txt")),
    ("data/pages/bible/isaiah/21.txt", include_str!("starter/bible/isaiah/21.txt")),
    ("data/pages/bible/isaiah/22.txt", include_str!("starter/bible/isaiah/22.txt")),
    ("data/pages/bible/isaiah/23.txt", include_str!("starter/bible/isaiah/23.txt")),
    ("data/pages/bible/isaiah/24.txt", include_str!("starter/bible/isaiah/24.txt")),
    ("data/pages/bible/isaiah/25.txt", include_str!("starter/bible/isaiah/25.txt")),
    ("data/pages/bible/isaiah/26.txt", include_str!("starter/bible/isaiah/26.txt")),
    ("data/pages/bible/isaiah/27.txt", include_str!("starter/bible/isaiah/27.txt")),
    ("data/pages/bible/isaiah/28.txt", include_str!("starter/bible/isaiah/28.txt")),
    ("data/pages/bible/isaiah/29.txt", include_str!("starter/bible/isaiah/29.txt")),
    ("data/pages/bible/isaiah/30.txt", include_str!("starter/bible/isaiah/30.txt")),
    ("data/pages/bible/isaiah/31.txt", include_str!("starter/bible/isaiah/31.txt")),
    ("data/pages/bible/isaiah/32.txt", include_str!("starter/bible/isaiah/32.txt")),
    ("data/pages/bible/isaiah/33.txt", include_str!("starter/bible/isaiah/33.txt")),
    ("data/pages/bible/isaiah/34.txt", include_str!("starter/bible/isaiah/34.txt")),
    ("data/pages/bible/isaiah/35.txt", include_str!("starter/bible/isaiah/35.txt")),
    ("data/pages/bible/isaiah/36.txt", include_str!("starter/bible/isaiah/36.txt")),
    ("data/pages/bible/isaiah/37.txt", include_str!("starter/bible/isaiah/37.txt")),
    ("data/pages/bible/isaiah/38.txt", include_str!("starter/bible/isaiah/38.txt")),
    ("data/pages/bible/isaiah/39.txt", include_str!("starter/bible/isaiah/39.txt")),
    ("data/pages/bible/isaiah/40.txt", include_str!("starter/bible/isaiah/40.txt")),
    ("data/pages/bible/isaiah/41.txt", include_str!("starter/bible/isaiah/41.txt")),
    ("data/pages/bible/isaiah/42.txt", include_str!("starter/bible/isaiah/42.txt")),
    ("data/pages/bible/isaiah/43.txt", include_str!("starter/bible/isaiah/43.txt")),
    ("data/pages/bible/isaiah/44.txt", include_str!("starter/bible/isaiah/44.txt")),
    ("data/pages/bible/isaiah/45.txt", include_str!("starter/bible/isaiah/45.txt")),
    ("data/pages/bible/isaiah/46.txt", include_str!("starter/bible/isaiah/46.txt")),
    ("data/pages/bible/isaiah/47.txt", include_str!("starter/bible/isaiah/47.txt")),
    ("data/pages/bible/isaiah/48.txt", include_str!("starter/bible/isaiah/48.txt")),
    ("data/pages/bible/isaiah/49.txt", include_str!("starter/bible/isaiah/49.txt")),
    ("data/pages/bible/isaiah/50.txt", include_str!("starter/bible/isaiah/50.txt")),
    ("data/pages/bible/isaiah/51.txt", include_str!("starter/bible/isaiah/51.txt")),
    ("data/pages/bible/isaiah/52.txt", include_str!("starter/bible/isaiah/52.txt")),
    ("data/pages/bible/isaiah/53.txt", include_str!("starter/bible/isaiah/53.txt")),
    ("data/pages/bible/isaiah/54.txt", include_str!("starter/bible/isaiah/54.txt")),
    ("data/pages/bible/isaiah/55.txt", include_str!("starter/bible/isaiah/55.txt")),
    ("data/pages/bible/isaiah/56.txt", include_str!("starter/bible/isaiah/56.txt")),
    ("data/pages/bible/isaiah/57.txt", include_str!("starter/bible/isaiah/57.txt")),
    ("data/pages/bible/isaiah/58.txt", include_str!("starter/bible/isaiah/58.txt")),
    ("data/pages/bible/isaiah/59.txt", include_str!("starter/bible/isaiah/59.txt")),
    ("data/pages/bible/isaiah/60.txt", include_str!("starter/bible/isaiah/60.txt")),
    ("data/pages/bible/isaiah/61.txt", include_str!("starter/bible/isaiah/61.txt")),
    ("data/pages/bible/isaiah/62.txt", include_str!("starter/bible/isaiah/62.txt")),
    ("data/pages/bible/isaiah/63.txt", include_str!("starter/bible/isaiah/63.txt")),
    ("data/pages/bible/isaiah/64.txt", include_str!("starter/bible/isaiah/64.txt")),
    ("data/pages/bible/isaiah/65.txt", include_str!("starter/bible/isaiah/65.txt")),
    ("data/pages/bible/isaiah/66.txt", include_str!("starter/bible/isaiah/66.txt")),
    ("data/pages/bible/isaiah/start.txt", include_str!("starter/bible/isaiah/start.txt")),
    ("data/pages/bible/jeremiah/1.txt", include_str!("starter/bible/jeremiah/1.txt")),
    ("data/pages/bible/jeremiah/2.txt", include_str!("starter/bible/jeremiah/2.txt")),
    ("data/pages/bible/jeremiah/3.txt", include_str!("starter/bible/jeremiah/3.txt")),
    ("data/pages/bible/jeremiah/4.txt", include_str!("starter/bible/jeremiah/4.txt")),
    ("data/pages/bible/jeremiah/5.txt", include_str!("starter/bible/jeremiah/5.txt")),
    ("data/pages/bible/jeremiah/6.txt", include_str!("starter/bible/jeremiah/6.txt")),
    ("data/pages/bible/jeremiah/7.txt", include_str!("starter/bible/jeremiah/7.txt")),
    ("data/pages/bible/jeremiah/8.txt", include_str!("starter/bible/jeremiah/8.txt")),
    ("data/pages/bible/jeremiah/9.txt", include_str!("starter/bible/jeremiah/9.txt")),
    ("data/pages/bible/jeremiah/10.txt", include_str!("starter/bible/jeremiah/10.txt")),
    ("data/pages/bible/jeremiah/11.txt", include_str!("starter/bible/jeremiah/11.txt")),
    ("data/pages/bible/jeremiah/12.txt", include_str!("starter/bible/jeremiah/12.txt")),
    ("data/pages/bible/jeremiah/13.txt", include_str!("starter/bible/jeremiah/13.txt")),
    ("data/pages/bible/jeremiah/14.txt", include_str!("starter/bible/jeremiah/14.txt")),
    ("data/pages/bible/jeremiah/15.txt", include_str!("starter/bible/jeremiah/15.txt")),
    ("data/pages/bible/jeremiah/16.txt", include_str!("starter/bible/jeremiah/16.txt")),
    ("data/pages/bible/jeremiah/17.txt", include_str!("starter/bible/jeremiah/17.txt")),
    ("data/pages/bible/jeremiah/18.txt", include_str!("starter/bible/jeremiah/18.txt")),
    ("data/pages/bible/jeremiah/19.txt", include_str!("starter/bible/jeremiah/19.txt")),
    ("data/pages/bible/jeremiah/20.txt", include_str!("starter/bible/jeremiah/20.txt")),
    ("data/pages/bible/jeremiah/21.txt", include_str!("starter/bible/jeremiah/21.txt")),
    ("data/pages/bible/jeremiah/22.txt", include_str!("starter/bible/jeremiah/22.txt")),
    ("data/pages/bible/jeremiah/23.txt", include_str!("starter/bible/jeremiah/23.txt")),
    ("data/pages/bible/jeremiah/24.txt", include_str!("starter/bible/jeremiah/24.txt")),
    ("data/pages/bible/jeremiah/25.txt", include_str!("starter/bible/jeremiah/25.txt")),
    ("data/pages/bible/jeremiah/26.txt", include_str!("starter/bible/jeremiah/26.txt")),
    ("data/pages/bible/jeremiah/27.txt", include_str!("starter/bible/jeremiah/27.txt")),
    ("data/pages/bible/jeremiah/28.txt", include_str!("starter/bible/jeremiah/28.txt")),
    ("data/pages/bible/jeremiah/29.txt", include_str!("starter/bible/jeremiah/29.txt")),
    ("data/pages/bible/jeremiah/30.txt", include_str!("starter/bible/jeremiah/30.txt")),
    ("data/pages/bible/jeremiah/31.txt", include_str!("starter/bible/jeremiah/31.txt")),
    ("data/pages/bible/jeremiah/32.txt", include_str!("starter/bible/jeremiah/32.txt")),
    ("data/pages/bible/jeremiah/33.txt", include_str!("starter/bible/jeremiah/33.txt")),
    ("data/pages/bible/jeremiah/34.txt", include_str!("starter/bible/jeremiah/34.txt")),
    ("data/pages/bible/jeremiah/35.txt", include_str!("starter/bible/jeremiah/35.txt")),
    ("data/pages/bible/jeremiah/36.txt", include_str!("starter/bible/jeremiah/36.txt")),
    ("data/pages/bible/jeremiah/37.txt", include_str!("starter/bible/jeremiah/37.txt")),
    ("data/pages/bible/jeremiah/38.txt", include_str!("starter/bible/jeremiah/38.txt")),
    ("data/pages/bible/jeremiah/39.txt", include_str!("starter/bible/jeremiah/39.txt")),
    ("data/pages/bible/jeremiah/40.txt", include_str!("starter/bible/jeremiah/40.txt")),
    ("data/pages/bible/jeremiah/41.txt", include_str!("starter/bible/jeremiah/41.txt")),
    ("data/pages/bible/jeremiah/42.txt", include_str!("starter/bible/jeremiah/42.txt")),
    ("data/pages/bible/jeremiah/43.txt", include_str!("starter/bible/jeremiah/43.txt")),
    ("data/pages/bible/jeremiah/44.txt", include_str!("starter/bible/jeremiah/44.txt")),
    ("data/pages/bible/jeremiah/45.txt", include_str!("starter/bible/jeremiah/45.txt")),
    ("data/pages/bible/jeremiah/46.txt", include_str!("starter/bible/jeremiah/46.txt")),
    ("data/pages/bible/jeremiah/47.txt", include_str!("starter/bible/jeremiah/47.txt")),
    ("data/pages/bible/jeremiah/48.txt", include_str!("starter/bible/jeremiah/48.txt")),
    ("data/pages/bible/jeremiah/49.txt", include_str!("starter/bible/jeremiah/49.txt")),
    ("data/pages/bible/jeremiah/50.txt", include_str!("starter/bible/jeremiah/50.txt")),
    ("data/pages/bible/jeremiah/51.txt", include_str!("starter/bible/jeremiah/51.txt")),
    ("data/pages/bible/jeremiah/52.txt", include_str!("starter/bible/jeremiah/52.txt")),
    ("data/pages/bible/jeremiah/start.txt", include_str!("starter/bible/jeremiah/start.txt")),
    ("data/pages/bible/lamentations/1.txt", include_str!("starter/bible/lamentations/1.txt")),
    ("data/pages/bible/lamentations/2.txt", include_str!("starter/bible/lamentations/2.txt")),
    ("data/pages/bible/lamentations/3.txt", include_str!("starter/bible/lamentations/3.txt")),
    ("data/pages/bible/lamentations/4.txt", include_str!("starter/bible/lamentations/4.txt")),
    ("data/pages/bible/lamentations/5.txt", include_str!("starter/bible/lamentations/5.txt")),
    ("data/pages/bible/lamentations/start.txt", include_str!("starter/bible/lamentations/start.txt")),
    ("data/pages/bible/ezekiel/1.txt", include_str!("starter/bible/ezekiel/1.txt")),
    ("data/pages/bible/ezekiel/2.txt", include_str!("starter/bible/ezekiel/2.txt")),
    ("data/pages/bible/ezekiel/3.txt", include_str!("starter/bible/ezekiel/3.txt")),
    ("data/pages/bible/ezekiel/4.txt", include_str!("starter/bible/ezekiel/4.txt")),
    ("data/pages/bible/ezekiel/5.txt", include_str!("starter/bible/ezekiel/5.txt")),
    ("data/pages/bible/ezekiel/6.txt", include_str!("starter/bible/ezekiel/6.txt")),
    ("data/pages/bible/ezekiel/7.txt", include_str!("starter/bible/ezekiel/7.txt")),
    ("data/pages/bible/ezekiel/8.txt", include_str!("starter/bible/ezekiel/8.txt")),
    ("data/pages/bible/ezekiel/9.txt", include_str!("starter/bible/ezekiel/9.txt")),
    ("data/pages/bible/ezekiel/10.txt", include_str!("starter/bible/ezekiel/10.txt")),
    ("data/pages/bible/ezekiel/11.txt", include_str!("starter/bible/ezekiel/11.txt")),
    ("data/pages/bible/ezekiel/12.txt", include_str!("starter/bible/ezekiel/12.txt")),
    ("data/pages/bible/ezekiel/13.txt", include_str!("starter/bible/ezekiel/13.txt")),
    ("data/pages/bible/ezekiel/14.txt", include_str!("starter/bible/ezekiel/14.txt")),
    ("data/pages/bible/ezekiel/15.txt", include_str!("starter/bible/ezekiel/15.txt")),
    ("data/pages/bible/ezekiel/16.txt", include_str!("starter/bible/ezekiel/16.txt")),
    ("data/pages/bible/ezekiel/17.txt", include_str!("starter/bible/ezekiel/17.txt")),
    ("data/pages/bible/ezekiel/18.txt", include_str!("starter/bible/ezekiel/18.txt")),
    ("data/pages/bible/ezekiel/19.txt", include_str!("starter/bible/ezekiel/19.txt")),
    ("data/pages/bible/ezekiel/20.txt", include_str!("starter/bible/ezekiel/20.txt")),
    ("data/pages/bible/ezekiel/21.txt", include_str!("starter/bible/ezekiel/21.txt")),
    ("data/pages/bible/ezekiel/22.txt", include_str!("starter/bible/ezekiel/22.txt")),
    ("data/pages/bible/ezekiel/23.txt", include_str!("starter/bible/ezekiel/23.txt")),
    ("data/pages/bible/ezekiel/24.txt", include_str!("starter/bible/ezekiel/24.txt")),
    ("data/pages/bible/ezekiel/25.txt", include_str!("starter/bible/ezekiel/25.txt")),
    ("data/pages/bible/ezekiel/26.txt", include_str!("starter/bible/ezekiel/26.txt")),
    ("data/pages/bible/ezekiel/27.txt", include_str!("starter/bible/ezekiel/27.txt")),
    ("data/pages/bible/ezekiel/28.txt", include_str!("starter/bible/ezekiel/28.txt")),
    ("data/pages/bible/ezekiel/29.txt", include_str!("starter/bible/ezekiel/29.txt")),
    ("data/pages/bible/ezekiel/30.txt", include_str!("starter/bible/ezekiel/30.txt")),
    ("data/pages/bible/ezekiel/31.txt", include_str!("starter/bible/ezekiel/31.txt")),
    ("data/pages/bible/ezekiel/32.txt", include_str!("starter/bible/ezekiel/32.txt")),
    ("data/pages/bible/ezekiel/33.txt", include_str!("starter/bible/ezekiel/33.txt")),
    ("data/pages/bible/ezekiel/34.txt", include_str!("starter/bible/ezekiel/34.txt")),
    ("data/pages/bible/ezekiel/35.txt", include_str!("starter/bible/ezekiel/35.txt")),
    ("data/pages/bible/ezekiel/36.txt", include_str!("starter/bible/ezekiel/36.txt")),
    ("data/pages/bible/ezekiel/37.txt", include_str!("starter/bible/ezekiel/37.txt")),
    ("data/pages/bible/ezekiel/38.txt", include_str!("starter/bible/ezekiel/38.txt")),
    ("data/pages/bible/ezekiel/39.txt", include_str!("starter/bible/ezekiel/39.txt")),
    ("data/pages/bible/ezekiel/40.txt", include_str!("starter/bible/ezekiel/40.txt")),
    ("data/pages/bible/ezekiel/41.txt", include_str!("starter/bible/ezekiel/41.txt")),
    ("data/pages/bible/ezekiel/42.txt", include_str!("starter/bible/ezekiel/42.txt")),
    ("data/pages/bible/ezekiel/43.txt", include_str!("starter/bible/ezekiel/43.txt")),
    ("data/pages/bible/ezekiel/44.txt", include_str!("starter/bible/ezekiel/44.txt")),
    ("data/pages/bible/ezekiel/45.txt", include_str!("starter/bible/ezekiel/45.txt")),
    ("data/pages/bible/ezekiel/46.txt", include_str!("starter/bible/ezekiel/46.txt")),
    ("data/pages/bible/ezekiel/47.txt", include_str!("starter/bible/ezekiel/47.txt")),
    ("data/pages/bible/ezekiel/48.txt", include_str!("starter/bible/ezekiel/48.txt")),
    ("data/pages/bible/ezekiel/start.txt", include_str!("starter/bible/ezekiel/start.txt")),
    ("data/pages/bible/daniel/1.txt", include_str!("starter/bible/daniel/1.txt")),
    ("data/pages/bible/daniel/2.txt", include_str!("starter/bible/daniel/2.txt")),
    ("data/pages/bible/daniel/3.txt", include_str!("starter/bible/daniel/3.txt")),
    ("data/pages/bible/daniel/4.txt", include_str!("starter/bible/daniel/4.txt")),
    ("data/pages/bible/daniel/5.txt", include_str!("starter/bible/daniel/5.txt")),
    ("data/pages/bible/daniel/6.txt", include_str!("starter/bible/daniel/6.txt")),
    ("data/pages/bible/daniel/7.txt", include_str!("starter/bible/daniel/7.txt")),
    ("data/pages/bible/daniel/8.txt", include_str!("starter/bible/daniel/8.txt")),
    ("data/pages/bible/daniel/9.txt", include_str!("starter/bible/daniel/9.txt")),
    ("data/pages/bible/daniel/10.txt", include_str!("starter/bible/daniel/10.txt")),
    ("data/pages/bible/daniel/11.txt", include_str!("starter/bible/daniel/11.txt")),
    ("data/pages/bible/daniel/12.txt", include_str!("starter/bible/daniel/12.txt")),
    ("data/pages/bible/daniel/start.txt", include_str!("starter/bible/daniel/start.txt")),
    ("data/pages/bible/hosea/1.txt", include_str!("starter/bible/hosea/1.txt")),
    ("data/pages/bible/hosea/2.txt", include_str!("starter/bible/hosea/2.txt")),
    ("data/pages/bible/hosea/3.txt", include_str!("starter/bible/hosea/3.txt")),
    ("data/pages/bible/hosea/4.txt", include_str!("starter/bible/hosea/4.txt")),
    ("data/pages/bible/hosea/5.txt", include_str!("starter/bible/hosea/5.txt")),
    ("data/pages/bible/hosea/6.txt", include_str!("starter/bible/hosea/6.txt")),
    ("data/pages/bible/hosea/7.txt", include_str!("starter/bible/hosea/7.txt")),
    ("data/pages/bible/hosea/8.txt", include_str!("starter/bible/hosea/8.txt")),
    ("data/pages/bible/hosea/9.txt", include_str!("starter/bible/hosea/9.txt")),
    ("data/pages/bible/hosea/10.txt", include_str!("starter/bible/hosea/10.txt")),
    ("data/pages/bible/hosea/11.txt", include_str!("starter/bible/hosea/11.txt")),
    ("data/pages/bible/hosea/12.txt", include_str!("starter/bible/hosea/12.txt")),
    ("data/pages/bible/hosea/13.txt", include_str!("starter/bible/hosea/13.txt")),
    ("data/pages/bible/hosea/14.txt", include_str!("starter/bible/hosea/14.txt")),
    ("data/pages/bible/hosea/start.txt", include_str!("starter/bible/hosea/start.txt")),
    ("data/pages/bible/joel/1.txt", include_str!("starter/bible/joel/1.txt")),
    ("data/pages/bible/joel/2.txt", include_str!("starter/bible/joel/2.txt")),
    ("data/pages/bible/joel/3.txt", include_str!("starter/bible/joel/3.txt")),
    ("data/pages/bible/joel/start.txt", include_str!("starter/bible/joel/start.txt")),
    ("data/pages/bible/amos/1.txt", include_str!("starter/bible/amos/1.txt")),
    ("data/pages/bible/amos/2.txt", include_str!("starter/bible/amos/2.txt")),
    ("data/pages/bible/amos/3.txt", include_str!("starter/bible/amos/3.txt")),
    ("data/pages/bible/amos/4.txt", include_str!("starter/bible/amos/4.txt")),
    ("data/pages/bible/amos/5.txt", include_str!("starter/bible/amos/5.txt")),
    ("data/pages/bible/amos/6.txt", include_str!("starter/bible/amos/6.txt")),
    ("data/pages/bible/amos/7.txt", include_str!("starter/bible/amos/7.txt")),
    ("data/pages/bible/amos/8.txt", include_str!("starter/bible/amos/8.txt")),
    ("data/pages/bible/amos/9.txt", include_str!("starter/bible/amos/9.txt")),
    ("data/pages/bible/amos/start.txt", include_str!("starter/bible/amos/start.txt")),
    ("data/pages/bible/obadiah/1.txt", include_str!("starter/bible/obadiah/1.txt")),
    ("data/pages/bible/obadiah/start.txt", include_str!("starter/bible/obadiah/start.txt")),
    ("data/pages/bible/jonah/1.txt", include_str!("starter/bible/jonah/1.txt")),
    ("data/pages/bible/jonah/2.txt", include_str!("starter/bible/jonah/2.txt")),
    ("data/pages/bible/jonah/3.txt", include_str!("starter/bible/jonah/3.txt")),
    ("data/pages/bible/jonah/4.txt", include_str!("starter/bible/jonah/4.txt")),
    ("data/pages/bible/jonah/start.txt", include_str!("starter/bible/jonah/start.txt")),
    ("data/pages/bible/micah/1.txt", include_str!("starter/bible/micah/1.txt")),
    ("data/pages/bible/micah/2.txt", include_str!("starter/bible/micah/2.txt")),
    ("data/pages/bible/micah/3.txt", include_str!("starter/bible/micah/3.txt")),
    ("data/pages/bible/micah/4.txt", include_str!("starter/bible/micah/4.txt")),
    ("data/pages/bible/micah/5.txt", include_str!("starter/bible/micah/5.txt")),
    ("data/pages/bible/micah/6.txt", include_str!("starter/bible/micah/6.txt")),
    ("data/pages/bible/micah/7.txt", include_str!("starter/bible/micah/7.txt")),
    ("data/pages/bible/micah/start.txt", include_str!("starter/bible/micah/start.txt")),
    ("data/pages/bible/nahum/1.txt", include_str!("starter/bible/nahum/1.txt")),
    ("data/pages/bible/nahum/2.txt", include_str!("starter/bible/nahum/2.txt")),
    ("data/pages/bible/nahum/3.txt", include_str!("starter/bible/nahum/3.txt")),
    ("data/pages/bible/nahum/start.txt", include_str!("starter/bible/nahum/start.txt")),
    ("data/pages/bible/habakkuk/1.txt", include_str!("starter/bible/habakkuk/1.txt")),
    ("data/pages/bible/habakkuk/2.txt", include_str!("starter/bible/habakkuk/2.txt")),
    ("data/pages/bible/habakkuk/3.txt", include_str!("starter/bible/habakkuk/3.txt")),
    ("data/pages/bible/habakkuk/start.txt", include_str!("starter/bible/habakkuk/start.txt")),
    ("data/pages/bible/zephaniah/1.txt", include_str!("starter/bible/zephaniah/1.txt")),
    ("data/pages/bible/zephaniah/2.txt", include_str!("starter/bible/zephaniah/2.txt")),
    ("data/pages/bible/zephaniah/3.txt", include_str!("starter/bible/zephaniah/3.txt")),
    ("data/pages/bible/zephaniah/start.txt", include_str!("starter/bible/zephaniah/start.txt")),
    ("data/pages/bible/haggai/1.txt", include_str!("starter/bible/haggai/1.txt")),
    ("data/pages/bible/haggai/2.txt", include_str!("starter/bible/haggai/2.txt")),
    ("data/pages/bible/haggai/start.txt", include_str!("starter/bible/haggai/start.txt")),
    ("data/pages/bible/zechariah/1.txt", include_str!("starter/bible/zechariah/1.txt")),
    ("data/pages/bible/zechariah/2.txt", include_str!("starter/bible/zechariah/2.txt")),
    ("data/pages/bible/zechariah/3.txt", include_str!("starter/bible/zechariah/3.txt")),
    ("data/pages/bible/zechariah/4.txt", include_str!("starter/bible/zechariah/4.txt")),
    ("data/pages/bible/zechariah/5.txt", include_str!("starter/bible/zechariah/5.txt")),
    ("data/pages/bible/zechariah/6.txt", include_str!("starter/bible/zechariah/6.txt")),
    ("data/pages/bible/zechariah/7.txt", include_str!("starter/bible/zechariah/7.txt")),
    ("data/pages/bible/zechariah/8.txt", include_str!("starter/bible/zechariah/8.txt")),
    ("data/pages/bible/zechariah/9.txt", include_str!("starter/bible/zechariah/9.txt")),
    ("data/pages/bible/zechariah/10.txt", include_str!("starter/bible/zechariah/10.txt")),
    ("data/pages/bible/zechariah/11.txt", include_str!("starter/bible/zechariah/11.txt")),
    ("data/pages/bible/zechariah/12.txt", include_str!("starter/bible/zechariah/12.txt")),
    ("data/pages/bible/zechariah/13.txt", include_str!("starter/bible/zechariah/13.txt")),
    ("data/pages/bible/zechariah/14.txt", include_str!("starter/bible/zechariah/14.txt")),
    ("data/pages/bible/zechariah/start.txt", include_str!("starter/bible/zechariah/start.txt")),
    ("data/pages/bible/malachi/1.txt", include_str!("starter/bible/malachi/1.txt")),
    ("data/pages/bible/malachi/2.txt", include_str!("starter/bible/malachi/2.txt")),
    ("data/pages/bible/malachi/3.txt", include_str!("starter/bible/malachi/3.txt")),
    ("data/pages/bible/malachi/4.txt", include_str!("starter/bible/malachi/4.txt")),
    ("data/pages/bible/malachi/start.txt", include_str!("starter/bible/malachi/start.txt")),
    ("data/pages/bible/matthew/1.txt", include_str!("starter/bible/matthew/1.txt")),
    ("data/pages/bible/matthew/2.txt", include_str!("starter/bible/matthew/2.txt")),
    ("data/pages/bible/matthew/3.txt", include_str!("starter/bible/matthew/3.txt")),
    ("data/pages/bible/matthew/4.txt", include_str!("starter/bible/matthew/4.txt")),
    ("data/pages/bible/matthew/5.txt", include_str!("starter/bible/matthew/5.txt")),
    ("data/pages/bible/matthew/6.txt", include_str!("starter/bible/matthew/6.txt")),
    ("data/pages/bible/matthew/7.txt", include_str!("starter/bible/matthew/7.txt")),
    ("data/pages/bible/matthew/8.txt", include_str!("starter/bible/matthew/8.txt")),
    ("data/pages/bible/matthew/9.txt", include_str!("starter/bible/matthew/9.txt")),
    ("data/pages/bible/matthew/10.txt", include_str!("starter/bible/matthew/10.txt")),
    ("data/pages/bible/matthew/11.txt", include_str!("starter/bible/matthew/11.txt")),
    ("data/pages/bible/matthew/12.txt", include_str!("starter/bible/matthew/12.txt")),
    ("data/pages/bible/matthew/13.txt", include_str!("starter/bible/matthew/13.txt")),
    ("data/pages/bible/matthew/14.txt", include_str!("starter/bible/matthew/14.txt")),
    ("data/pages/bible/matthew/15.txt", include_str!("starter/bible/matthew/15.txt")),
    ("data/pages/bible/matthew/16.txt", include_str!("starter/bible/matthew/16.txt")),
    ("data/pages/bible/matthew/17.txt", include_str!("starter/bible/matthew/17.txt")),
    ("data/pages/bible/matthew/18.txt", include_str!("starter/bible/matthew/18.txt")),
    ("data/pages/bible/matthew/19.txt", include_str!("starter/bible/matthew/19.txt")),
    ("data/pages/bible/matthew/20.txt", include_str!("starter/bible/matthew/20.txt")),
    ("data/pages/bible/matthew/21.txt", include_str!("starter/bible/matthew/21.txt")),
    ("data/pages/bible/matthew/22.txt", include_str!("starter/bible/matthew/22.txt")),
    ("data/pages/bible/matthew/23.txt", include_str!("starter/bible/matthew/23.txt")),
    ("data/pages/bible/matthew/24.txt", include_str!("starter/bible/matthew/24.txt")),
    ("data/pages/bible/matthew/25.txt", include_str!("starter/bible/matthew/25.txt")),
    ("data/pages/bible/matthew/26.txt", include_str!("starter/bible/matthew/26.txt")),
    ("data/pages/bible/matthew/27.txt", include_str!("starter/bible/matthew/27.txt")),
    ("data/pages/bible/matthew/28.txt", include_str!("starter/bible/matthew/28.txt")),
    ("data/pages/bible/matthew/start.txt", include_str!("starter/bible/matthew/start.txt")),
    ("data/pages/bible/mark/1.txt", include_str!("starter/bible/mark/1.txt")),
    ("data/pages/bible/mark/2.txt", include_str!("starter/bible/mark/2.txt")),
    ("data/pages/bible/mark/3.txt", include_str!("starter/bible/mark/3.txt")),
    ("data/pages/bible/mark/4.txt", include_str!("starter/bible/mark/4.txt")),
    ("data/pages/bible/mark/5.txt", include_str!("starter/bible/mark/5.txt")),
    ("data/pages/bible/mark/6.txt", include_str!("starter/bible/mark/6.txt")),
    ("data/pages/bible/mark/7.txt", include_str!("starter/bible/mark/7.txt")),
    ("data/pages/bible/mark/8.txt", include_str!("starter/bible/mark/8.txt")),
    ("data/pages/bible/mark/9.txt", include_str!("starter/bible/mark/9.txt")),
    ("data/pages/bible/mark/10.txt", include_str!("starter/bible/mark/10.txt")),
    ("data/pages/bible/mark/11.txt", include_str!("starter/bible/mark/11.txt")),
    ("data/pages/bible/mark/12.txt", include_str!("starter/bible/mark/12.txt")),
    ("data/pages/bible/mark/13.txt", include_str!("starter/bible/mark/13.txt")),
    ("data/pages/bible/mark/14.txt", include_str!("starter/bible/mark/14.txt")),
    ("data/pages/bible/mark/15.txt", include_str!("starter/bible/mark/15.txt")),
    ("data/pages/bible/mark/16.txt", include_str!("starter/bible/mark/16.txt")),
    ("data/pages/bible/mark/start.txt", include_str!("starter/bible/mark/start.txt")),
    ("data/pages/bible/luke/1.txt", include_str!("starter/bible/luke/1.txt")),
    ("data/pages/bible/luke/2.txt", include_str!("starter/bible/luke/2.txt")),
    ("data/pages/bible/luke/3.txt", include_str!("starter/bible/luke/3.txt")),
    ("data/pages/bible/luke/4.txt", include_str!("starter/bible/luke/4.txt")),
    ("data/pages/bible/luke/5.txt", include_str!("starter/bible/luke/5.txt")),
    ("data/pages/bible/luke/6.txt", include_str!("starter/bible/luke/6.txt")),
    ("data/pages/bible/luke/7.txt", include_str!("starter/bible/luke/7.txt")),
    ("data/pages/bible/luke/8.txt", include_str!("starter/bible/luke/8.txt")),
    ("data/pages/bible/luke/9.txt", include_str!("starter/bible/luke/9.txt")),
    ("data/pages/bible/luke/10.txt", include_str!("starter/bible/luke/10.txt")),
    ("data/pages/bible/luke/11.txt", include_str!("starter/bible/luke/11.txt")),
    ("data/pages/bible/luke/12.txt", include_str!("starter/bible/luke/12.txt")),
    ("data/pages/bible/luke/13.txt", include_str!("starter/bible/luke/13.txt")),
    ("data/pages/bible/luke/14.txt", include_str!("starter/bible/luke/14.txt")),
    ("data/pages/bible/luke/15.txt", include_str!("starter/bible/luke/15.txt")),
    ("data/pages/bible/luke/16.txt", include_str!("starter/bible/luke/16.txt")),
    ("data/pages/bible/luke/17.txt", include_str!("starter/bible/luke/17.txt")),
    ("data/pages/bible/luke/18.txt", include_str!("starter/bible/luke/18.txt")),
    ("data/pages/bible/luke/19.txt", include_str!("starter/bible/luke/19.txt")),
    ("data/pages/bible/luke/20.txt", include_str!("starter/bible/luke/20.txt")),
    ("data/pages/bible/luke/21.txt", include_str!("starter/bible/luke/21.txt")),
    ("data/pages/bible/luke/22.txt", include_str!("starter/bible/luke/22.txt")),
    ("data/pages/bible/luke/23.txt", include_str!("starter/bible/luke/23.txt")),
    ("data/pages/bible/luke/24.txt", include_str!("starter/bible/luke/24.txt")),
    ("data/pages/bible/luke/start.txt", include_str!("starter/bible/luke/start.txt")),
    ("data/pages/bible/john/1.txt", include_str!("starter/bible/john/1.txt")),
    ("data/pages/bible/john/2.txt", include_str!("starter/bible/john/2.txt")),
    ("data/pages/bible/john/3.txt", include_str!("starter/bible/john/3.txt")),
    ("data/pages/bible/john/4.txt", include_str!("starter/bible/john/4.txt")),
    ("data/pages/bible/john/5.txt", include_str!("starter/bible/john/5.txt")),
    ("data/pages/bible/john/6.txt", include_str!("starter/bible/john/6.txt")),
    ("data/pages/bible/john/7.txt", include_str!("starter/bible/john/7.txt")),
    ("data/pages/bible/john/8.txt", include_str!("starter/bible/john/8.txt")),
    ("data/pages/bible/john/9.txt", include_str!("starter/bible/john/9.txt")),
    ("data/pages/bible/john/10.txt", include_str!("starter/bible/john/10.txt")),
    ("data/pages/bible/john/11.txt", include_str!("starter/bible/john/11.txt")),
    ("data/pages/bible/john/12.txt", include_str!("starter/bible/john/12.txt")),
    ("data/pages/bible/john/13.txt", include_str!("starter/bible/john/13.txt")),
    ("data/pages/bible/john/14.txt", include_str!("starter/bible/john/14.txt")),
    ("data/pages/bible/john/15.txt", include_str!("starter/bible/john/15.txt")),
    ("data/pages/bible/john/16.txt", include_str!("starter/bible/john/16.txt")),
    ("data/pages/bible/john/17.txt", include_str!("starter/bible/john/17.txt")),
    ("data/pages/bible/john/18.txt", include_str!("starter/bible/john/18.txt")),
    ("data/pages/bible/john/19.txt", include_str!("starter/bible/john/19.txt")),
    ("data/pages/bible/john/20.txt", include_str!("starter/bible/john/20.txt")),
    ("data/pages/bible/john/21.txt", include_str!("starter/bible/john/21.txt")),
    ("data/pages/bible/john/start.txt", include_str!("starter/bible/john/start.txt")),
    ("data/pages/bible/acts/1.txt", include_str!("starter/bible/acts/1.txt")),
    ("data/pages/bible/acts/2.txt", include_str!("starter/bible/acts/2.txt")),
    ("data/pages/bible/acts/3.txt", include_str!("starter/bible/acts/3.txt")),
    ("data/pages/bible/acts/4.txt", include_str!("starter/bible/acts/4.txt")),
    ("data/pages/bible/acts/5.txt", include_str!("starter/bible/acts/5.txt")),
    ("data/pages/bible/acts/6.txt", include_str!("starter/bible/acts/6.txt")),
    ("data/pages/bible/acts/7.txt", include_str!("starter/bible/acts/7.txt")),
    ("data/pages/bible/acts/8.txt", include_str!("starter/bible/acts/8.txt")),
    ("data/pages/bible/acts/9.txt", include_str!("starter/bible/acts/9.txt")),
    ("data/pages/bible/acts/10.txt", include_str!("starter/bible/acts/10.txt")),
    ("data/pages/bible/acts/11.txt", include_str!("starter/bible/acts/11.txt")),
    ("data/pages/bible/acts/12.txt", include_str!("starter/bible/acts/12.txt")),
    ("data/pages/bible/acts/13.txt", include_str!("starter/bible/acts/13.txt")),
    ("data/pages/bible/acts/14.txt", include_str!("starter/bible/acts/14.txt")),
    ("data/pages/bible/acts/15.txt", include_str!("starter/bible/acts/15.txt")),
    ("data/pages/bible/acts/16.txt", include_str!("starter/bible/acts/16.txt")),
    ("data/pages/bible/acts/17.txt", include_str!("starter/bible/acts/17.txt")),
    ("data/pages/bible/acts/18.txt", include_str!("starter/bible/acts/18.txt")),
    ("data/pages/bible/acts/19.txt", include_str!("starter/bible/acts/19.txt")),
    ("data/pages/bible/acts/20.txt", include_str!("starter/bible/acts/20.txt")),
    ("data/pages/bible/acts/21.txt", include_str!("starter/bible/acts/21.txt")),
    ("data/pages/bible/acts/22.txt", include_str!("starter/bible/acts/22.txt")),
    ("data/pages/bible/acts/23.txt", include_str!("starter/bible/acts/23.txt")),
    ("data/pages/bible/acts/24.txt", include_str!("starter/bible/acts/24.txt")),
    ("data/pages/bible/acts/25.txt", include_str!("starter/bible/acts/25.txt")),
    ("data/pages/bible/acts/26.txt", include_str!("starter/bible/acts/26.txt")),
    ("data/pages/bible/acts/27.txt", include_str!("starter/bible/acts/27.txt")),
    ("data/pages/bible/acts/28.txt", include_str!("starter/bible/acts/28.txt")),
    ("data/pages/bible/acts/start.txt", include_str!("starter/bible/acts/start.txt")),
    ("data/pages/bible/romans/1.txt", include_str!("starter/bible/romans/1.txt")),
    ("data/pages/bible/romans/2.txt", include_str!("starter/bible/romans/2.txt")),
    ("data/pages/bible/romans/3.txt", include_str!("starter/bible/romans/3.txt")),
    ("data/pages/bible/romans/4.txt", include_str!("starter/bible/romans/4.txt")),
    ("data/pages/bible/romans/5.txt", include_str!("starter/bible/romans/5.txt")),
    ("data/pages/bible/romans/6.txt", include_str!("starter/bible/romans/6.txt")),
    ("data/pages/bible/romans/7.txt", include_str!("starter/bible/romans/7.txt")),
    ("data/pages/bible/romans/8.txt", include_str!("starter/bible/romans/8.txt")),
    ("data/pages/bible/romans/9.txt", include_str!("starter/bible/romans/9.txt")),
    ("data/pages/bible/romans/10.txt", include_str!("starter/bible/romans/10.txt")),
    ("data/pages/bible/romans/11.txt", include_str!("starter/bible/romans/11.txt")),
    ("data/pages/bible/romans/12.txt", include_str!("starter/bible/romans/12.txt")),
    ("data/pages/bible/romans/13.txt", include_str!("starter/bible/romans/13.txt")),
    ("data/pages/bible/romans/14.txt", include_str!("starter/bible/romans/14.txt")),
    ("data/pages/bible/romans/15.txt", include_str!("starter/bible/romans/15.txt")),
    ("data/pages/bible/romans/16.txt", include_str!("starter/bible/romans/16.txt")),
    ("data/pages/bible/romans/start.txt", include_str!("starter/bible/romans/start.txt")),
    ("data/pages/bible/1_corinthians/1.txt", include_str!("starter/bible/1_corinthians/1.txt")),
    ("data/pages/bible/1_corinthians/2.txt", include_str!("starter/bible/1_corinthians/2.txt")),
    ("data/pages/bible/1_corinthians/3.txt", include_str!("starter/bible/1_corinthians/3.txt")),
    ("data/pages/bible/1_corinthians/4.txt", include_str!("starter/bible/1_corinthians/4.txt")),
    ("data/pages/bible/1_corinthians/5.txt", include_str!("starter/bible/1_corinthians/5.txt")),
    ("data/pages/bible/1_corinthians/6.txt", include_str!("starter/bible/1_corinthians/6.txt")),
    ("data/pages/bible/1_corinthians/7.txt", include_str!("starter/bible/1_corinthians/7.txt")),
    ("data/pages/bible/1_corinthians/8.txt", include_str!("starter/bible/1_corinthians/8.txt")),
    ("data/pages/bible/1_corinthians/9.txt", include_str!("starter/bible/1_corinthians/9.txt")),
    ("data/pages/bible/1_corinthians/10.txt", include_str!("starter/bible/1_corinthians/10.txt")),
    ("data/pages/bible/1_corinthians/11.txt", include_str!("starter/bible/1_corinthians/11.txt")),
    ("data/pages/bible/1_corinthians/12.txt", include_str!("starter/bible/1_corinthians/12.txt")),
    ("data/pages/bible/1_corinthians/13.txt", include_str!("starter/bible/1_corinthians/13.txt")),
    ("data/pages/bible/1_corinthians/14.txt", include_str!("starter/bible/1_corinthians/14.txt")),
    ("data/pages/bible/1_corinthians/15.txt", include_str!("starter/bible/1_corinthians/15.txt")),
    ("data/pages/bible/1_corinthians/16.txt", include_str!("starter/bible/1_corinthians/16.txt")),
    ("data/pages/bible/1_corinthians/start.txt", include_str!("starter/bible/1_corinthians/start.txt")),
    ("data/pages/bible/2_corinthians/1.txt", include_str!("starter/bible/2_corinthians/1.txt")),
    ("data/pages/bible/2_corinthians/2.txt", include_str!("starter/bible/2_corinthians/2.txt")),
    ("data/pages/bible/2_corinthians/3.txt", include_str!("starter/bible/2_corinthians/3.txt")),
    ("data/pages/bible/2_corinthians/4.txt", include_str!("starter/bible/2_corinthians/4.txt")),
    ("data/pages/bible/2_corinthians/5.txt", include_str!("starter/bible/2_corinthians/5.txt")),
    ("data/pages/bible/2_corinthians/6.txt", include_str!("starter/bible/2_corinthians/6.txt")),
    ("data/pages/bible/2_corinthians/7.txt", include_str!("starter/bible/2_corinthians/7.txt")),
    ("data/pages/bible/2_corinthians/8.txt", include_str!("starter/bible/2_corinthians/8.txt")),
    ("data/pages/bible/2_corinthians/9.txt", include_str!("starter/bible/2_corinthians/9.txt")),
    ("data/pages/bible/2_corinthians/10.txt", include_str!("starter/bible/2_corinthians/10.txt")),
    ("data/pages/bible/2_corinthians/11.txt", include_str!("starter/bible/2_corinthians/11.txt")),
    ("data/pages/bible/2_corinthians/12.txt", include_str!("starter/bible/2_corinthians/12.txt")),
    ("data/pages/bible/2_corinthians/13.txt", include_str!("starter/bible/2_corinthians/13.txt")),
    ("data/pages/bible/2_corinthians/start.txt", include_str!("starter/bible/2_corinthians/start.txt")),
    ("data/pages/bible/galatians/1.txt", include_str!("starter/bible/galatians/1.txt")),
    ("data/pages/bible/galatians/2.txt", include_str!("starter/bible/galatians/2.txt")),
    ("data/pages/bible/galatians/3.txt", include_str!("starter/bible/galatians/3.txt")),
    ("data/pages/bible/galatians/4.txt", include_str!("starter/bible/galatians/4.txt")),
    ("data/pages/bible/galatians/5.txt", include_str!("starter/bible/galatians/5.txt")),
    ("data/pages/bible/galatians/6.txt", include_str!("starter/bible/galatians/6.txt")),
    ("data/pages/bible/galatians/start.txt", include_str!("starter/bible/galatians/start.txt")),
    ("data/pages/bible/ephesians/1.txt", include_str!("starter/bible/ephesians/1.txt")),
    ("data/pages/bible/ephesians/2.txt", include_str!("starter/bible/ephesians/2.txt")),
    ("data/pages/bible/ephesians/3.txt", include_str!("starter/bible/ephesians/3.txt")),
    ("data/pages/bible/ephesians/4.txt", include_str!("starter/bible/ephesians/4.txt")),
    ("data/pages/bible/ephesians/5.txt", include_str!("starter/bible/ephesians/5.txt")),
    ("data/pages/bible/ephesians/6.txt", include_str!("starter/bible/ephesians/6.txt")),
    ("data/pages/bible/ephesians/start.txt", include_str!("starter/bible/ephesians/start.txt")),
    ("data/pages/bible/philippians/1.txt", include_str!("starter/bible/philippians/1.txt")),
    ("data/pages/bible/philippians/2.txt", include_str!("starter/bible/philippians/2.txt")),
    ("data/pages/bible/philippians/3.txt", include_str!("starter/bible/philippians/3.txt")),
    ("data/pages/bible/philippians/4.txt", include_str!("starter/bible/philippians/4.txt")),
    ("data/pages/bible/philippians/start.txt", include_str!("starter/bible/philippians/start.txt")),
    ("data/pages/bible/colossians/1.txt", include_str!("starter/bible/colossians/1.txt")),
    ("data/pages/bible/colossians/2.txt", include_str!("starter/bible/colossians/2.txt")),
    ("data/pages/bible/colossians/3.txt", include_str!("starter/bible/colossians/3.txt")),
    ("data/pages/bible/colossians/4.txt", include_str!("starter/bible/colossians/4.txt")),
    ("data/pages/bible/colossians/start.txt", include_str!("starter/bible/colossians/start.txt")),
    ("data/pages/bible/1_thessalonians/1.txt", include_str!("starter/bible/1_thessalonians/1.txt")),
    ("data/pages/bible/1_thessalonians/2.txt", include_str!("starter/bible/1_thessalonians/2.txt")),
    ("data/pages/bible/1_thessalonians/3.txt", include_str!("starter/bible/1_thessalonians/3.txt")),
    ("data/pages/bible/1_thessalonians/4.txt", include_str!("starter/bible/1_thessalonians/4.txt")),
    ("data/pages/bible/1_thessalonians/5.txt", include_str!("starter/bible/1_thessalonians/5.txt")),
    ("data/pages/bible/1_thessalonians/start.txt", include_str!("starter/bible/1_thessalonians/start.txt")),
    ("data/pages/bible/2_thessalonians/1.txt", include_str!("starter/bible/2_thessalonians/1.txt")),
    ("data/pages/bible/2_thessalonians/2.txt", include_str!("starter/bible/2_thessalonians/2.txt")),
    ("data/pages/bible/2_thessalonians/3.txt", include_str!("starter/bible/2_thessalonians/3.txt")),
    ("data/pages/bible/2_thessalonians/start.txt", include_str!("starter/bible/2_thessalonians/start.txt")),
    ("data/pages/bible/1_timothy/1.txt", include_str!("starter/bible/1_timothy/1.txt")),
    ("data/pages/bible/1_timothy/2.txt", include_str!("starter/bible/1_timothy/2.txt")),
    ("data/pages/bible/1_timothy/3.txt", include_str!("starter/bible/1_timothy/3.txt")),
    ("data/pages/bible/1_timothy/4.txt", include_str!("starter/bible/1_timothy/4.txt")),
    ("data/pages/bible/1_timothy/5.txt", include_str!("starter/bible/1_timothy/5.txt")),
    ("data/pages/bible/1_timothy/6.txt", include_str!("starter/bible/1_timothy/6.txt")),
    ("data/pages/bible/1_timothy/start.txt", include_str!("starter/bible/1_timothy/start.txt")),
    ("data/pages/bible/2_timothy/1.txt", include_str!("starter/bible/2_timothy/1.txt")),
    ("data/pages/bible/2_timothy/2.txt", include_str!("starter/bible/2_timothy/2.txt")),
    ("data/pages/bible/2_timothy/3.txt", include_str!("starter/bible/2_timothy/3.txt")),
    ("data/pages/bible/2_timothy/4.txt", include_str!("starter/bible/2_timothy/4.txt")),
    ("data/pages/bible/2_timothy/start.txt", include_str!("starter/bible/2_timothy/start.txt")),
    ("data/pages/bible/titus/1.txt", include_str!("starter/bible/titus/1.txt")),
    ("data/pages/bible/titus/2.txt", include_str!("starter/bible/titus/2.txt")),
    ("data/pages/bible/titus/3.txt", include_str!("starter/bible/titus/3.txt")),
    ("data/pages/bible/titus/start.txt", include_str!("starter/bible/titus/start.txt")),
    ("data/pages/bible/philemon/1.txt", include_str!("starter/bible/philemon/1.txt")),
    ("data/pages/bible/philemon/start.txt", include_str!("starter/bible/philemon/start.txt")),
    ("data/pages/bible/hebrews/1.txt", include_str!("starter/bible/hebrews/1.txt")),
    ("data/pages/bible/hebrews/2.txt", include_str!("starter/bible/hebrews/2.txt")),
    ("data/pages/bible/hebrews/3.txt", include_str!("starter/bible/hebrews/3.txt")),
    ("data/pages/bible/hebrews/4.txt", include_str!("starter/bible/hebrews/4.txt")),
    ("data/pages/bible/hebrews/5.txt", include_str!("starter/bible/hebrews/5.txt")),
    ("data/pages/bible/hebrews/6.txt", include_str!("starter/bible/hebrews/6.txt")),
    ("data/pages/bible/hebrews/7.txt", include_str!("starter/bible/hebrews/7.txt")),
    ("data/pages/bible/hebrews/8.txt", include_str!("starter/bible/hebrews/8.txt")),
    ("data/pages/bible/hebrews/9.txt", include_str!("starter/bible/hebrews/9.txt")),
    ("data/pages/bible/hebrews/10.txt", include_str!("starter/bible/hebrews/10.txt")),
    ("data/pages/bible/hebrews/11.txt", include_str!("starter/bible/hebrews/11.txt")),
    ("data/pages/bible/hebrews/12.txt", include_str!("starter/bible/hebrews/12.txt")),
    ("data/pages/bible/hebrews/13.txt", include_str!("starter/bible/hebrews/13.txt")),
    ("data/pages/bible/hebrews/start.txt", include_str!("starter/bible/hebrews/start.txt")),
    ("data/pages/bible/james/1.txt", include_str!("starter/bible/james/1.txt")),
    ("data/pages/bible/james/2.txt", include_str!("starter/bible/james/2.txt")),
    ("data/pages/bible/james/3.txt", include_str!("starter/bible/james/3.txt")),
    ("data/pages/bible/james/4.txt", include_str!("starter/bible/james/4.txt")),
    ("data/pages/bible/james/5.txt", include_str!("starter/bible/james/5.txt")),
    ("data/pages/bible/james/start.txt", include_str!("starter/bible/james/start.txt")),
    ("data/pages/bible/1_peter/1.txt", include_str!("starter/bible/1_peter/1.txt")),
    ("data/pages/bible/1_peter/2.txt", include_str!("starter/bible/1_peter/2.txt")),
    ("data/pages/bible/1_peter/3.txt", include_str!("starter/bible/1_peter/3.txt")),
    ("data/pages/bible/1_peter/4.txt", include_str!("starter/bible/1_peter/4.txt")),
    ("data/pages/bible/1_peter/5.txt", include_str!("starter/bible/1_peter/5.txt")),
    ("data/pages/bible/1_peter/start.txt", include_str!("starter/bible/1_peter/start.txt")),
    ("data/pages/bible/2_peter/1.txt", include_str!("starter/bible/2_peter/1.txt")),
    ("data/pages/bible/2_peter/2.txt", include_str!("starter/bible/2_peter/2.txt")),
    ("data/pages/bible/2_peter/3.txt", include_str!("starter/bible/2_peter/3.txt")),
    ("data/pages/bible/2_peter/start.txt", include_str!("starter/bible/2_peter/start.txt")),
    ("data/pages/bible/1_john/1.txt", include_str!("starter/bible/1_john/1.txt")),
    ("data/pages/bible/1_john/2.txt", include_str!("starter/bible/1_john/2.txt")),
    ("data/pages/bible/1_john/3.txt", include_str!("starter/bible/1_john/3.txt")),
    ("data/pages/bible/1_john/4.txt", include_str!("starter/bible/1_john/4.txt")),
    ("data/pages/bible/1_john/5.txt", include_str!("starter/bible/1_john/5.txt")),
    ("data/pages/bible/1_john/start.txt", include_str!("starter/bible/1_john/start.txt")),
    ("data/pages/bible/2_john/1.txt", include_str!("starter/bible/2_john/1.txt")),
    ("data/pages/bible/2_john/start.txt", include_str!("starter/bible/2_john/start.txt")),
    ("data/pages/bible/3_john/1.txt", include_str!("starter/bible/3_john/1.txt")),
    ("data/pages/bible/3_john/start.txt", include_str!("starter/bible/3_john/start.txt")),
    ("data/pages/bible/jude/1.txt", include_str!("starter/bible/jude/1.txt")),
    ("data/pages/bible/jude/start.txt", include_str!("starter/bible/jude/start.txt")),
    ("data/pages/bible/revelation/1.txt", include_str!("starter/bible/revelation/1.txt")),
    ("data/pages/bible/revelation/2.txt", include_str!("starter/bible/revelation/2.txt")),
    ("data/pages/bible/revelation/3.txt", include_str!("starter/bible/revelation/3.txt")),
    ("data/pages/bible/revelation/4.txt", include_str!("starter/bible/revelation/4.txt")),
    ("data/pages/bible/revelation/5.txt", include_str!("starter/bible/revelation/5.txt")),
    ("data/pages/bible/revelation/6.txt", include_str!("starter/bible/revelation/6.txt")),
    ("data/pages/bible/revelation/7.txt", include_str!("starter/bible/revelation/7.txt")),
    ("data/pages/bible/revelation/8.txt", include_str!("starter/bible/revelation/8.txt")),
    ("data/pages/bible/revelation/9.txt", include_str!("starter/bible/revelation/9.txt")),
    ("data/pages/bible/revelation/10.txt", include_str!("starter/bible/revelation/10.txt")),
    ("data/pages/bible/revelation/11.txt", include_str!("starter/bible/revelation/11.txt")),
    ("data/pages/bible/revelation/12.txt", include_str!("starter/bible/revelation/12.txt")),
    ("data/pages/bible/revelation/13.txt", include_str!("starter/bible/revelation/13.txt")),
    ("data/pages/bible/revelation/14.txt", include_str!("starter/bible/revelation/14.txt")),
    ("data/pages/bible/revelation/15.txt", include_str!("starter/bible/revelation/15.txt")),
    ("data/pages/bible/revelation/16.txt", include_str!("starter/bible/revelation/16.txt")),
    ("data/pages/bible/revelation/17.txt", include_str!("starter/bible/revelation/17.txt")),
    ("data/pages/bible/revelation/18.txt", include_str!("starter/bible/revelation/18.txt")),
    ("data/pages/bible/revelation/19.txt", include_str!("starter/bible/revelation/19.txt")),
    ("data/pages/bible/revelation/20.txt", include_str!("starter/bible/revelation/20.txt")),
    ("data/pages/bible/revelation/21.txt", include_str!("starter/bible/revelation/21.txt")),
    ("data/pages/bible/revelation/22.txt", include_str!("starter/bible/revelation/22.txt")),
    ("data/pages/bible/revelation/start.txt", include_str!("starter/bible/revelation/start.txt")),
    ("conf/lang/en/newpage.txt", include_str!("starter/newpage.txt")),
    ("conf/tpl/dokuwiki/style.ini", include_str!("starter/style.ini")),
];

// Starter files shipped by earlier versions. When upgrading, each is removed only if it is still exactly as shipped
// (an edited page is never touched), and namespace folders that end up empty are tidied away.
const LEGACY: &[(&str, &str)] = &[
    ("data/pages/start.txt", include_str!("starter/legacy/start.txt")),
    ("data/pages/sidebar.txt", include_str!("starter/legacy/sidebar.txt")),
    ("data/pages/inbox/start.txt", include_str!("starter/legacy/inbox_start.txt")),
    ("data/pages/inbox/_template.txt", include_str!("starter/legacy/inbox_template.txt")),
    ("data/pages/people/start.txt", include_str!("starter/legacy/people_start.txt")),
    ("data/pages/people/_template.txt", include_str!("starter/legacy/people_template.txt")),
    ("data/pages/records/start.txt", include_str!("starter/legacy/records_start.txt")),
    ("data/pages/records/residential.txt", include_str!("starter/legacy/records_residential.txt")),
    ("data/pages/records/employment.txt", include_str!("starter/legacy/records_employment.txt")),
    ("data/pages/records/credentials.txt", include_str!("starter/legacy/records_credentials.txt")),
    ("data/pages/fieldmanual/start.txt", include_str!("starter/legacy/fieldmanual_start.txt")),
    ("data/pages/genealogy/start.txt", include_str!("starter/legacy/genealogy_start_v4.txt")),
    ("data/pages/genealogy/_template.txt", include_str!("starter/legacy/genealogy_template_v4.txt")),
    ("data/pages/genealogy/start.txt", include_str!("starter/legacy/genealogy_start_v5.txt")),
    ("data/pages/genealogy/chart.txt", include_str!("starter/legacy/genealogy_chart_v5.txt")),
    ("data/pages/genealogy/chart.txt", include_str!("starter/genealogy_chart.txt")),
    ("data/pages/genealogy/chart_blank.txt", include_str!("starter/genealogy_chart_blank.txt")),
];

// Automatic backups: at most one per day, the newest N are kept.
const AUTO_BACKUP_INTERVAL_SECS: u64 = 24 * 60 * 60;
const AUTO_BACKUP_KEEP: usize = 10;

// Update source. VERSION on the stable branch is tiny and reliable; the tarball is the official release build.
const VERSION_URL: &str = "https://raw.githubusercontent.com/dokuwiki/dokuwiki/stable/VERSION";
const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;
// PHP builds come from this project's own GitHub Releases (made by the "Build PHP" workflow, which includes
// pdo_sqlite). Updates stay within the installed minor line (8.3.x). The repository must be public.
const PHP_REPO: &str = "nemcmxciii/archivewiki";

fn php_list_url() -> String {
    format!("https://github.com/{PHP_REPO}/releases.atom")
}

fn php_download_url(ver: &str) -> String {
    format!("https://github.com/{PHP_REPO}/releases/download/php-{ver}/php-{ver}-cli-macos-aarch64.tar.gz")
}

fn release_asset_sha256(repository: &str, tag: &str, asset_name: &str) -> Result<String> {
    let url = format!("https://api.github.com/repos/{repository}/releases/tags/{tag}");
    let body = curl_text(&url).context("could not retrieve the release's integrity metadata")?;
    release_asset_sha256_from_json(&body, asset_name)
}

fn release_asset_sha256_from_json(body: &str, asset_name: &str) -> Result<String> {
    let release: serde_json::Value = serde_json::from_str(body)
        .context("GitHub returned invalid release metadata")?;
    let assets = release["assets"]
        .as_array()
        .context("GitHub release metadata has no asset list")?;
    let asset = assets
        .iter()
        .find(|asset| asset["name"].as_str() == Some(asset_name))
        .with_context(|| format!("GitHub release is missing {asset_name}"))?;
    let digest = asset["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .with_context(|| format!("GitHub has no SHA-256 digest for {asset_name}"))?;
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("GitHub returned an invalid SHA-256 digest for {asset_name}");
    }
    Ok(digest.to_ascii_lowercase())
}

#[derive(Debug)]
enum UserEvent {
    Menu(MenuEvent),
    CloseWindow,
    DraftCheck { ticket: u64, saved: bool },
    StartupAction(String),
    StartupWikiCreated(Result<WikiProfile, String>),
    /// The user chose a backup zip to restore (already validated and confirmed).
    RestoreBackup { profile_id: String, zip: PathBuf },
    RestoreSelected { profile_id: String, result: Result<Option<PathBuf>, String> },
    RestoreProgress(String),
    RestoreFinished(Result<(Server, Result<PathBuf, String>), String>),
    ManualBackupFinished(Result<PathBuf, String>),
    FileActivityRefresh(String),
    FileActivityDismiss(String),
    FileActivityReveal(String),
    FileActivityRevealFailed(String),
    /// A new or imported wiki has been prepared and is ready to open.
    WikiCreated(Result<WikiProfile, String>),
    /// Lock the app now (menu, inactivity or wake from sleep).
    LockNow,
    /// The user authenticated (or chose to continue without).
    Unlocked,
    /// The user chose to quit from the lock prompt.
    QuitApp,
    /// Result of the test authentication when turning the lock on.
    LockSetup(bool),
    /// Open the editor on a new, timestamped note page in the Journal (menu or global shortcut).
    QuickNote,
    /// Open today's journal page in the editor.
    TodayJournal,
    /// Focus the Home page's title-based create/open form.
    FocusNewPage,
    /// Focus DokuWiki's search box, or open its search page when unavailable.
    SearchArchive,
    /// A verified PHP build has been downloaded; main thread swaps it in (with automatic rollback).
    ApplyPhp { staged: PathBuf, version: String },
    /// A verified update has been downloaded + backed up; main thread applies it.
    ApplyUpdate { profile_id: String, staging: PathBuf, version: String },
}

#[derive(Clone, Debug)]
struct WikiProfile {
    id: String,
    name: String,
    root: PathBuf,
    wiki: PathBuf,
}

const DEFAULT_WIKI_ID: &str = "default";
const DEFAULT_WIKI_NAME: &str = "Default Wiki";

#[derive(Clone)]
struct Layout {
    php: PathBuf,        // installed copy (Application Support/runtime/php) — what actually runs
    bundle_php: PathBuf, // pristine copy inside the .app
    runtime: PathBuf,
    bundle_wiki: PathBuf,
    wiki: PathBuf,
    session_preload: Option<PathBuf>,
    router: PathBuf,
    log: PathBuf,
    pidfile: PathBuf,
    bundle_auth: PathBuf, // pristine auth helper inside the .app
    bundle_plugins: PathBuf, // curated DokuWiki plugins shipped inside the .app
    auth_helper: PathBuf, // locally prepared copy that actually runs
    updates: PathBuf,
    php_updates: PathBuf,
    update_candidate: PathBuf,
    support: PathBuf,
    profile_root: PathBuf,
    profile_id: String,
    profile_name: String,
    token: String, // per-launch secret: only the app window can talk to the local wiki server
}

impl Layout {
    fn discover() -> Result<Self> {
        let res = resource_dir()?;
        let support = dirs::data_dir()
            .ok_or_else(|| anyhow!("Cannot locate ~/Library/Application Support"))?
            .join(APP_NAME);
        #[cfg(debug_assertions)]
        let support = std::env::var_os("DWA_TEST_SUPPORT").map_or(support, PathBuf::from);
        fs::create_dir_all(&support)?;
        let profile = active_wiki_profile(&support)?;
        let profile_root = profile.root.clone();
        let update_candidate = profile.wiki.with_file_name("wiki-update-next");
        Ok(Self {
            php: support.join("runtime").join("php"),
            bundle_php: res.join("php"),
            runtime: support.join("runtime"),
            bundle_wiki: res.join("dokuwiki"),
            wiki: profile.wiki,
            session_preload: (profile.id != DEFAULT_WIKI_ID).then(|| profile_root.join("session.php")),
            router: support.join("router.php"),
            log: support.join("php-server.log"),
            pidfile: support.join("php.pid"),
            bundle_auth: res.join("auth-helper"),
            bundle_plugins: res.join("plugins"),
            auth_helper: support.join("runtime").join("auth-helper"),
            updates: profile_root.join("updates"),
            php_updates: support.join("php-updates"),
            update_candidate,
            support,
            profile_root,
            profile_id: profile.id,
            profile_name: profile.name,
            token: random_token(),
        })
    }

    fn for_profile(&self, profile: &WikiProfile) -> Self {
        let mut layout = self.clone();
        layout.wiki = profile.wiki.clone();
        layout.session_preload = (profile.id != DEFAULT_WIKI_ID).then(|| profile.root.join("session.php"));
        layout.updates = profile.root.join("updates");
        layout.update_candidate = profile.wiki.with_file_name("wiki-update-next");
        layout.profile_root = profile.root.clone();
        layout.profile_id = profile.id.clone();
        layout.profile_name = profile.name.clone();
        layout.token = random_token();
        layout
    }
}

fn install_profile_session(l: &Layout) -> Result<()> {
    let Some(path) = &l.session_preload else { return Ok(()) };
    let name = profile_session_name(&l.profile_id)?.ok_or_else(|| anyhow!("The default wiki should not need a session preload."))?;
    let script = format!("<?php\nif (!defined('DOKU_SESSION_NAME')) define('DOKU_SESSION_NAME', '{name}');\n");
    fs::write(path, script)?;
    Ok(())
}

fn profile_session_name(profile_id: &str) -> Result<Option<String>> {
    if profile_id == DEFAULT_WIKI_ID {
        return Ok(None);
    }
    let id = profile_id
        .strip_prefix("wiki-")
        .filter(|_| valid_wiki_profile_id(profile_id))
        .ok_or_else(|| anyhow!("The wiki profile has an invalid session identifier."))?;
    Ok(Some(format!("ArchiveWiki_{id}")))
}

fn validate_wiki_name(name: &str) -> Result<String> {
    let name = name.trim();
    let length = name.chars().count();
    if length == 0
        || length > 64
        || name.len() > 200
        || name == "."
        || name == ".."
        || name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
    {
        bail!("Choose a wiki name of 1–64 characters that fits in a folder name and contains no slashes or control characters.");
    }
    Ok(name.to_owned())
}

fn valid_wiki_profile_id(id: &str) -> bool {
    id.strip_prefix("wiki-")
        .map(|suffix| suffix.len() == 32 && suffix.bytes().all(|b| b.is_ascii_hexdigit()))
        .unwrap_or(false)
}

fn wiki_profiles(support: &Path) -> Result<Vec<WikiProfile>> {
    let profiles_root = support.join("wikis");
    fs::create_dir_all(&profiles_root)?;
    let default_root = profiles_root.join(DEFAULT_WIKI_ID);
    fs::create_dir_all(&default_root)?;
    let default_name_file = default_root.join("name");
    if !default_name_file.exists() {
        fs::write(&default_name_file, DEFAULT_WIKI_NAME)?;
    }
    for file in ["backup-auto-off", "last-auto-backup", "update-skipped"] {
        let legacy = support.join(file);
        let current = default_root.join(file);
        if !current.exists() && legacy.is_file() && fs::rename(&legacy, &current).is_err() {
            fs::copy(&legacy, &current)?;
            fs::remove_file(legacy)?;
        }
    }
    for directory in ["updates", "wiki-rollback", "restore-stage", "restore-previous", "restore-failed", "snapshot-staging", "snapshot-verify"] {
        let legacy = support.join(directory);
        let current = default_root.join(directory);
        if !current.exists() && legacy.is_dir() {
            fs::rename(legacy, current)?;
        }
    }
    let default_name = validate_wiki_name(&fs::read_to_string(default_name_file)?)?;
    let mut profiles = vec![WikiProfile {
        id: DEFAULT_WIKI_ID.to_owned(),
        name: default_name,
        root: default_root,
        wiki: support.join("wiki"),
    }];

    for entry in fs::read_dir(&profiles_root)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().into_owned();
        if !valid_wiki_profile_id(&id) {
            continue;
        }
        let root = entry.path();
        let wiki = root.join("wiki");
        if !wiki.join("doku.php").is_file() {
            continue;
        }
        let name_file = root.join("name");
        if !name_file.is_file() {
            continue;
        }
        profiles.push(WikiProfile {
            id,
            name: validate_wiki_name(&fs::read_to_string(name_file)?)?,
            root,
            wiki,
        });
    }
    profiles.sort_by_key(|profile| profile.name.to_lowercase());
    Ok(profiles)
}

fn active_wiki_profile(support: &Path) -> Result<WikiProfile> {
    let profiles = wiki_profiles(support)?;
    let active_file = support.join("active-wiki");
    let active_id = match fs::read_to_string(&active_file) {
        Ok(id) => id.trim().to_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => DEFAULT_WIKI_ID.to_owned(),
        Err(e) => return Err(e.into()),
    };
    if let Some(profile) = profiles.iter().find(|profile| profile.id == active_id) {
        return Ok(profile.clone());
    }
    profiles
        .into_iter()
        .find(|profile| profile.id == DEFAULT_WIKI_ID)
        .ok_or_else(|| anyhow!("The default wiki profile is unavailable."))
}

fn write_profile_name(profile: &WikiProfile, name: &str) -> Result<()> {
    let temp = profile.root.join(format!(".name-{}", random_token()));
    let result = (|| -> Result<()> {
        fs::write(&temp, name)?;
        fs::rename(&temp, profile.root.join("name"))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn move_backup_directory(old: &Path, new: &Path) -> Result<()> {
    if !old.exists() || fs::canonicalize(old).ok() == fs::canonicalize(new).ok() {
        return Ok(());
    }
    if !new.exists() {
        fs::rename(old, new).context("could not update the wiki's backup folder name")?;
        return Ok(());
    }
    if !old.is_dir() || !new.is_dir() {
        bail!("A wiki backup folder exists at an unexpected path.");
    }

    let mut entries = fs::read_dir(old)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    if entries.iter().any(|entry| !entry.file_type().map(|kind| kind.is_file()).unwrap_or(false)) {
        bail!("The wiki backup folder contains an unexpected subfolder or file type and cannot be safely renamed.");
    }

    // Checksums name their exact ZIP. Never rename one member of a verified
    // pair independently when an older folder with the same name already exists.
    for entry in &entries {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let zip = if name.ends_with(".zip") {
            name
        } else if let Some(zip) = name.strip_suffix(".sha256").filter(|zip| zip.ends_with(".zip")) {
            zip
        } else {
            continue;
        };
        let checksum = format!("{zip}.sha256");
        let exists = |path: &Path| fs::symlink_metadata(path).is_ok();
        if (exists(&old.join(&checksum)) || exists(&new.join(&checksum)))
            && (exists(&new.join(zip)) || exists(&new.join(&checksum))) {
            bail!("A backup or checksum in the destination folder already has the same name. Choose a different wiki name to keep both verified backup pairs intact.");
        }
    }

    let mut moved = Vec::new();
    for entry in entries {
        let source = entry.path();
        let destination = unique_path(new.join(entry.file_name()));
        if let Err(error) = fs::rename(&source, &destination) {
            let rollback_errors = moved
                .iter()
                .filter_map(|(from, to): &(PathBuf, PathBuf)| fs::rename(to, from).err())
                .collect::<Vec<_>>();
            if rollback_errors.is_empty() {
                return Err(error).context("could not move the wiki's existing backups");
            }
            bail!("Could not move the wiki's existing backups ({error}); some files could not be moved back: {}", rollback_errors[0]);
        }
        moved.push((source, destination));
    }
    if let Err(error) = fs::remove_dir(old) {
        let rollback_errors = moved
            .iter()
            .filter_map(|(from, to): &(PathBuf, PathBuf)| fs::rename(to, from).err())
            .collect::<Vec<_>>();
        if rollback_errors.is_empty() {
            return Err(error).context("could not remove the old wiki backup folder");
        }
        bail!("Could not remove the old wiki backup folder ({error}); some backups could not be moved back: {}", rollback_errors[0]);
    }
    Ok(())
}

fn rename_wiki_profile(
    support: &Path,
    profile_id: &str,
    new_name: &str,
    backups_root: Option<&Path>,
) -> Result<WikiProfile> {
    let new_name = validate_wiki_name(new_name)?;
    let mut profiles = wiki_profiles(support)?;
    let index = profiles
        .iter()
        .position(|profile| profile.id == profile_id)
        .ok_or_else(|| anyhow!("The selected wiki could not be found."))?;
    let profile = profiles[index].clone();
    if profiles.iter().any(|other| other.id != profile.id && other.name.eq_ignore_ascii_case(&new_name)) {
        bail!("A wiki named \"{new_name}\" already exists. Choose a different name.");
    }
    if profile.name == new_name {
        return Ok(profile);
    }

    let _guard = WIKI_IO_LOCK.lock().map_err(|_| anyhow!("Wiki file operation lock is poisoned"))?;
    write_profile_name(&profile, &new_name)?;
    if profile.id != DEFAULT_WIKI_ID {
        let migration = (|| -> Result<()> {
            let root = backups_root.ok_or_else(|| anyhow!("Cannot locate the wiki backup folder."))?;
            let old = root.join(profile_folder_name_for(&profile.name, &profile.id));
            let new = root.join(profile_folder_name_for(&new_name, &profile.id));
            move_backup_directory(&old, &new)
        })();
        if let Err(error) = migration {
            let rollback = write_profile_name(&profile, &profile.name);
            return match rollback {
                Ok(()) => Err(error),
                Err(rollback_error) => bail!(
                    "The wiki was renamed, but its backup folder could not be updated ({error}) and the old name could not be restored ({rollback_error})."
                ),
            };
        }
    }
    profiles[index].name = new_name;
    Ok(profiles.remove(index))
}

fn delete_wiki_profile(support: &Path, profile_id: &str, active_profile_id: &str) -> Result<()> {
    if profile_id == DEFAULT_WIKI_ID {
        bail!("The built-in Default Wiki is protected and cannot be deleted.");
    }
    if profile_id == active_profile_id {
        bail!("Switch to another wiki before deleting this one.");
    }
    if !valid_wiki_profile_id(profile_id) {
        bail!("The selected wiki has an invalid profile identifier.");
    }
    let root = support.join("wikis").join(profile_id);
    let profiles = wiki_profiles(support)?;
    let profile = profiles
        .iter()
        .find(|profile| profile.id == profile_id)
        .ok_or_else(|| anyhow!("The selected wiki could not be found."))?;
    if profile.root != root || profile.wiki != root.join("wiki") {
        bail!("The selected wiki profile is not stored in its expected location.");
    }

    let _guard = WIKI_IO_LOCK.lock().map_err(|_| anyhow!("Wiki file operation lock is poisoned"))?;
    fs::remove_dir_all(root).context("could not delete the selected wiki")
}

fn resource_dir() -> Result<PathBuf> {
    if let Ok(p) = std::env::var("DWA_RESOURCES") {
        return Ok(p.into());
    }
    let exe = std::env::current_exe()?;
    if let Some(contents) = exe.parent().and_then(|p| p.parent()) {
        let r = contents.join("Resources");
        if r.join("php").exists() {
            return Ok(r);
        }
    }
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources");
    if dev.join("php").exists() {
        return Ok(dev);
    }
    bail!("Bundled PHP runtime not found. Run scripts/fetch-deps.sh first.")
}

/// The guide has no wiki data and is part of the signed app resources. For a
/// debug source checkout only, use the checked-in, reproducibly generated guide.
fn user_guide_path(resources: &Path, source_guide: Option<&Path>) -> Result<PathBuf> {
    let bundled = resources.join("ArchiveWiki User Guide.html");
    for candidate in std::iter::once(bundled.as_path()).chain(source_guide) {
        if fs::symlink_metadata(candidate).is_ok_and(|metadata| metadata.is_file() && metadata.len() > 0) {
            return Ok(candidate.to_owned());
        }
    }
    bail!("The offline user guide could not be found. Reinstall ArchiveWiki from a verified release, or regenerate the guide in a development checkout.")
}

fn open_user_guide() -> Result<()> {
    let resources = resource_dir()?;
    #[cfg(debug_assertions)]
    let source_guide = Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/USER_GUIDE.html"));
    #[cfg(not(debug_assertions))]
    let source_guide = None::<PathBuf>;
    let guide = user_guide_path(&resources, source_guide.as_deref())?;
    // Open the local static document in the default HTML viewer; do not navigate
    // away from the current Wiki WebView or initiate a network request.
    if !Command::new("/usr/bin/open").arg(guide).status().context("could not open the offline user guide")?.success() {
        bail!("macOS could not open the offline user guide. Check the default HTML application and try again.");
    }
    Ok(())
}

fn show_user_guide() {
    if let Err(error) = open_user_guide() {
        alert(&format!("The user guide could not be opened.\n\n{error:#}"));
    }
}

// ---------------------------------------------------------------- wiki files

/// A binary copied out of a downloaded app can carry the "downloaded from the internet" flag and an
/// invalid-for-this-location signature, and macOS then kills it on launch (SIGKILL). Clear the flag and
/// re-sign it ad hoc, locally, so it runs like a binary you built yourself.
fn prepare_binary(p: &Path) {
    let _ = Command::new("/usr/bin/xattr").arg("-c").arg(p).status();
    let _ = Command::new("/usr/bin/codesign").args(["--force", "--sign", "-"]).arg(p).status();
}

/// Stage a new PHP binary beside the live runtime, validate it before an atomic
/// replacement, and keep the previous runtime intact if copying or validation fails.
fn replace_bundled_php(
    bundled: &Path,
    installed: &Path,
    validate: impl FnOnce(&Path) -> Result<bool>,
) -> Result<()> {
    let parent = installed.parent().context("PHP runtime folder is unavailable")?;
    fs::create_dir_all(parent)?;
    let stage = parent.join(format!(".php-install-{}", random_token()));
    fs::DirBuilder::new().mode(0o700).create(&stage)?;
    let result = (|| -> Result<()> {
        let candidate = stage.join("php");
        fs::copy(bundled, &candidate).context("staging bundled PHP")?;
        fs::set_permissions(&candidate, fs::Permissions::from_mode(0o755))?;
        if validate(&candidate)? {
            fs::rename(&candidate, installed).context("installing verified bundled PHP")?;
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&stage);
    result
}

/// Keep a writable copy of PHP in Application Support so it can be updated
/// without touching the signed app. Never replace a working newer runtime.
fn sync_php(bundled: &Path, installed: &Path) -> Result<()> {
    if !bundled.is_file() {
        bail!("Bundled PHP is missing at {}", bundled.display());
    }
    let bundled_version = php_version(bundled);
    let bundled_number = bundled_version.as_deref().and_then(parse_ver);
    let installed_number = fs::symlink_metadata(installed)
        .ok()
        .filter(|metadata| metadata.is_file())
        .and_then(|_| php_version(installed))
        .and_then(|version| parse_ver(&version));
    if matches!((installed_number, bundled_number), (Some(installed), Some(bundle)) if installed >= bundle) {
        return Ok(());
    }

    // The app bundle may be quarantined, even when a prepared local copy can
    // run. Validate the staged, locally signed binary before installing it.
    let bundled_modules = php_modules(bundled);
    replace_bundled_php(bundled, installed, |candidate| {
        prepare_binary(candidate);
        let version = php_version(candidate).context("The replacement PHP failed validation; the previous runtime was preserved.")?;
        let number = parse_ver(&version).context("Invalid replacement PHP version")?;
        if bundled_version.as_ref().is_some_and(|expected| expected != &version) {
            bail!("The replacement PHP reports a different version; the previous runtime was preserved.");
        }
        let modules = php_modules(candidate).context("Could not read the replacement PHP extensions")?;
        if bundled_modules.as_ref().is_some_and(|expected| expected != &modules) {
            bail!("The replacement PHP has different extensions; the previous runtime was preserved.");
        }
        Ok(installed_number.is_none_or(|current| current < number))
    })
}

fn bundled_wiki_update_required(bundle: &Path, wiki: &Path) -> bool {
    wiki.join("doku.php").is_file()
        && is_newer(&installed_version(bundle), &installed_version(wiki))
}

/// Install a new wiki or finish migrations on a current wiki. A newer engine
/// must be staged and verified before the live tree is touched.
fn sync_wiki(bundle: &Path, wiki: &Path) -> Result<()> {
    if !bundle.join("doku.php").is_file() {
        bail!("Bundled DokuWiki missing at {}", bundle.display());
    }
    if !wiki.join("doku.php").exists() {
        copy_tree(bundle, wiki, Path::new(""), &[])?;
    } else if bundled_wiki_update_required(bundle, wiki) {
        bail!("The bundled DokuWiki upgrade must be staged before opening this wiki.");
    }
    install_branding(wiki);
    install_starter(wiki)?;

    // Keep the installer during first-run setup. Once configured, remove it
    // and add our offline defaults (once).
    if wiki.join("conf").join("local.php").exists() {
        match fs::remove_file(wiki.join("install.php")) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err).context("removing the completed setup installer"),
        }
        apply_offline_defaults(wiki);
    }
    Ok(())
}

fn create_wiki_profile(l: &Layout, name: &str, import: Option<&Path>) -> Result<WikiProfile> {
    let name = validate_wiki_name(name)?;
    let profiles = wiki_profiles(&l.support)?;
    if profiles.iter().any(|profile| profile.name.eq_ignore_ascii_case(&name)) {
        bail!("A wiki named \"{name}\" already exists. Choose a different name.");
    }
    if let Some(zip) = import {
        validate_backup_zip(zip).context("the selected file isn't a valid ArchiveWiki backup")?;
    }

    let id = format!("wiki-{}", random_token());
    let root = l.support.join("wikis").join(&id);
    fs::create_dir(&root)?;
    let profile = WikiProfile { id, name, wiki: root.join("wiki"), root };
    let result = (|| -> Result<()> {
        fs::write(profile.root.join("name"), &profile.name)?;
        let target = l.for_profile(&profile);
        install_profile_session(&target)?;
        sync_wiki(&target.bundle_wiki, &target.wiki)?;
        install_plugins(&target);
        if let Some(zip) = import {
            restore_backup(&target, zip, false, |_| {}).context("could not import the backup")?;
            sync_wiki(&target.bundle_wiki, &target.wiki)?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_dir_all(&profile.root);
        return Err(e);
    }
    Ok(profile)
}

fn install_branding_asset(path: &Path, bytes: &[u8], previous_sha256: &[&str]) {
    let replace = !path.exists()
        || snapshot::sha256_file(path).is_ok_and(|current| previous_sha256.contains(&current.as_str()));
    if replace {
        let _ = fs::write(path, bytes);
    }
}

/// Put the ArchiveWiki logo/favicon where DokuWiki's template looks for them. Exact prior app assets may be
/// upgraded, while user-provided files remain untouched.
fn install_branding(wiki: &Path) {
    let marker = wiki.join(".archivewiki-branding");
    let have = fs::read_to_string(&marker).ok().and_then(|t| t.trim().parse::<u32>().ok()).unwrap_or(0);
    if have >= BRANDING_VERSION {
        return;
    }
    let dir = wiki.join("data").join("media").join("wiki");
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let logo = dir.join("logo.png");
    // Replace v1 art; otherwise only add a missing logo or upgrade an exact previous ArchiveWiki image.
    if have == 1 || (have == 0 && !logo.exists()) {
        let _ = fs::write(&logo, LOGO_PNG);
    } else {
        install_branding_asset(&logo, LOGO_PNG, PREVIOUS_LOGO_SHA256);
    }
    install_branding_asset(&dir.join("logo_dark.png"), LOGO_DARK_PNG, PREVIOUS_DARK_LOGO_SHA256);
    install_branding_asset(&dir.join("favicon.ico"), FAVICON_ICO, PREVIOUS_FAVICON_SHA256);
    install_branding_asset(&dir.join("apple-touch-icon.png"), TOUCH_ICON_PNG, PREVIOUS_TOUCH_ICON_SHA256);
    let css = wiki.join("conf").join("userstyle.css");
    let _ = fs::create_dir_all(wiki.join("conf"));
    let Ok(mut text) = read_optional_theme_file(&css) else { return };
    if have < 2 {
        text.push_str(BRANDING_CSS);
    }
    text = update_theme_css(&text);
    if fs::write(&css, text).is_err() || update_theme_cache_seed(wiki).is_err() {
        return;
    }
    let _ = fs::write(&marker, BRANDING_VERSION.to_string());
}

fn apply_offline_defaults(wiki: &Path) {
    let marker = wiki.join(".archivewiki-defaults");
    if marker.exists() {
        return;
    }
    let local = wiki.join("conf").join("local.php");
    let Ok(txt) = fs::read_to_string(&local) else { return };
    let t = txt.trim_end();
    let t = t.strip_suffix("?>").unwrap_or(t).trim_end();
    if fs::write(&local, format!("{t}\n{OFFLINE_DEFAULTS}")).is_ok() {
        let _ = fs::write(&marker, "1");
    }
}

fn random_token() -> String {
    use std::io::Read;
    let mut buf = [0u8; 16];
    if let Ok(mut f) = fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut buf);
    }
    let nanos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    for (i, b) in buf.iter_mut().enumerate() {
        *b ^= (nanos >> ((i % 4) * 8)) as u8;
    }
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// Starter pages, namespace templates and the friendly "page not found" text. Pristine shipped pages can be refreshed;
/// customized files are preserved, and missing starter files are added when the starter version changes.
fn install_starter(wiki: &Path) -> Result<()> {
    let marker = wiki.join(".archivewiki-starter");
    let have = fs::read_to_string(&marker).ok().and_then(|t| t.trim().parse::<u32>().ok()).unwrap_or(0);
    if have >= STARTER_VERSION {
        return Ok(());
    }
    if have < 42 {
        install_starter_through_v42(wiki)?;
    }
    starter::replace_if_unchanged(
        wiki,
        &[(
            "data/pages/bible/start.txt",
            include_str!("starter/legacy/bible_study_start_v42.txt"),
            include_str!("starter/bible/start.txt"),
        )],
    );
    rename_stock_bible_labels(wiki)?;
    fs::write(&marker, STARTER_VERSION.to_string())?;
    Ok(())
}

fn rename_stock_bible_labels(wiki: &Path) -> Result<()> {
    const LINKS: &[(&str, &str)] = &[("[[bible:start|WEB Bible]]", "[[bible:start|WEB Study Bible]]")];
    const TITLE: &str = "====== WEB Study Bible ======";
    for &(path, shipped) in STARTER.iter().chain(deuterocanon::PAGES) {
        if path == "data/pages/bible/start.txt" {
            let previous = shipped.replacen(TITLE, "====== World English Bible ======", 1);
            starter::replace_if_unchanged(wiki, &[(path, &previous, shipped)]);
        } else if shipped.contains(LINKS[0].1) {
            // Existing Home and chapter pages can have edits around the stock navigation link.
            starter::replace_exact_text(wiki, path, LINKS)?;
        }
    }
    Ok(())
}

fn install_starter_through_v42(wiki: &Path) -> Result<()> {
    starter::replace_if_unchanged(
        wiki,
        &[
            (
                "data/pages/genealogy/start.txt",
                include_str!("starter/legacy/genealogy_start_v38.txt"),
                include_str!("starter/genealogy_start.txt"),
            ),
            (
                "data/pages/genealogy/_template.txt",
                include_str!("starter/legacy/genealogy_template_v38.txt"),
                include_str!("starter/genealogy_template.txt"),
            ),
            (
                "data/pages/genealogy/families/start.txt",
                include_str!("starter/legacy/genealogy_families_start_v38.txt"),
                include_str!("starter/genealogy_families_start.txt"),
            ),
            (
                "data/pages/genealogy/start.txt",
                include_str!("starter/legacy/genealogy_start_v36.txt"),
                include_str!("starter/genealogy_start.txt"),
            ),
            (
                "data/pages/genealogy/_template.txt",
                GENEALOGY_TEMPLATE_V36,
                include_str!("starter/genealogy_template.txt"),
            ),
            (
                "data/pages/genealogy/families/start.txt",
                include_str!("starter/legacy/genealogy_families_start_v36.txt"),
                include_str!("starter/genealogy_families_start.txt"),
            ),
            (
                "data/pages/start.txt",
                include_str!("starter/legacy/start_v35.txt"),
                include_str!("starter/start.txt"),
            ),
            (
                "data/pages/start.txt",
                include_str!("starter/legacy/start_v29.txt"),
                include_str!("starter/start.txt"),
            ),
            (
                "data/pages/portfolio/start.txt",
                include_str!("starter/legacy/portfolio_start_v30.txt"),
                include_str!("starter/portfolio_start.txt"),
            ),
            (
                "data/pages/portfolio/profile.txt",
                include_str!("starter/legacy/portfolio_profile_v32.txt"),
                include_str!("starter/portfolio_profile.txt"),
            ),
            (
                "data/pages/portfolio/profile.txt",
                include_str!("starter/legacy/portfolio_profile_v31.txt"),
                include_str!("starter/portfolio_profile.txt"),
            ),
            (
                "data/pages/portfolio/profile.txt",
                include_str!("starter/legacy/portfolio_profile_v30.txt"),
                include_str!("starter/portfolio_profile.txt"),
            ),
            (
                "data/pages/portfolio/residential.txt",
                include_str!("starter/legacy/portfolio_residential_v30.txt"),
                include_str!("starter/portfolio_residential.txt"),
            ),
            (
                "data/pages/portfolio/employment.txt",
                include_str!("starter/legacy/portfolio_employment_v30.txt"),
                include_str!("starter/portfolio_employment.txt"),
            ),
            (
                "data/pages/portfolio/credentials.txt",
                include_str!("starter/legacy/portfolio_credentials_v30.txt"),
                include_str!("starter/portfolio_credentials.txt"),
            ),
            (
                "data/pages/portfolio/residential/entry_template.txt",
                include_str!("starter/legacy/portfolio_residential_entry_template_v31.txt"),
                include_str!("starter/portfolio_residential_entry_template.txt"),
            ),
            (
                "data/pages/sidebar.txt",
                include_str!("starter/legacy/sidebar_v29.txt"),
                include_str!("starter/sidebar.txt"),
            ),
            (
                "data/pages/portfolio/start.txt",
                include_str!("starter/legacy/portfolio_start_v29.txt"),
                include_str!("starter/portfolio_start.txt"),
            ),
            (
                "data/pages/start.txt",
                include_str!("starter/legacy/start_v26.txt"),
                include_str!("starter/start.txt"),
            ),
            (
                "data/pages/sidebar.txt",
                include_str!("starter/legacy/sidebar_v26.txt"),
                include_str!("starter/sidebar.txt"),
            ),
            (
                "data/pages/journal/start.txt",
                include_str!("starter/legacy/journal_start_v26.txt"),
                include_str!("starter/journal_start.txt"),
            ),
            (
                "data/pages/genealogy/start.txt",
                include_str!("starter/legacy/genealogy_start_v26.txt"),
                include_str!("starter/genealogy_start.txt"),
            ),
            (
                "data/pages/genealogy/families/start.txt",
                include_str!("starter/legacy/genealogy_families_start_v26.txt"),
                include_str!("starter/genealogy_families_start.txt"),
            ),
            (
                "data/pages/genealogy/families/start.txt",
                include_str!("starter/legacy/genealogy_families_start_v27.txt"),
                include_str!("starter/genealogy_families_start.txt"),
            ),
            (
                "data/pages/genealogy/chart.txt",
                include_str!("starter/legacy/genealogy_chart_v27.txt"),
                include_str!("starter/genealogy_chart.txt"),
            ),
            (
                "data/pages/portfolio/start.txt",
                include_str!("starter/legacy/portfolio_start_v26.txt"),
                include_str!("starter/portfolio_start.txt"),
            ),
            (
                "data/pages/reference/start.txt",
                include_str!("starter/legacy/reference_start_v26.txt"),
                include_str!("starter/reference_start.txt"),
            ),
            (
                "data/pages/start.txt",
                include_str!("starter/legacy/start_v25.txt"),
                include_str!("starter/start.txt"),
            ),
            (
                "data/pages/start.txt",
                include_str!("starter/legacy/start_v24.txt"),
                include_str!("starter/start.txt"),
            ),
            (
                "data/pages/start.txt",
                include_str!("starter/legacy/start_v23.txt"),
                include_str!("starter/start.txt"),
            ),
            (
                "data/pages/start.txt",
                include_str!("starter/legacy/start_v22.txt"),
                include_str!("starter/start.txt"),
            ),
            (
                "data/pages/start.txt",
                include_str!("starter/legacy/start_v6.txt"),
                include_str!("starter/start.txt"),
            ),
            (
                "data/pages/start.txt",
                include_str!("starter/legacy/start_v7.txt"),
                include_str!("starter/start.txt"),
            ),
            (
                "data/pages/sidebar.txt",
                include_str!("starter/legacy/sidebar_v17.txt"),
                include_str!("starter/sidebar.txt"),
            ),
            (
                "data/pages/bible/start.txt",
                include_str!("starter/legacy/bible_start_v18.txt"),
                include_str!("starter/bible/start.txt"),
            ),
            (
                "data/pages/bible/start.txt",
                include_str!("starter/legacy/bible_start_v19.txt"),
                include_str!("starter/bible/start.txt"),
            ),
            (
                "data/pages/bible/start.txt",
                include_str!("starter/legacy/bible_study_start_v41.txt"),
                include_str!("starter/bible/start.txt"),
            ),
            (
                "data/pages/genealogy/start.txt",
                include_str!("starter/legacy/genealogy_start_v20.txt"),
                include_str!("starter/genealogy_start.txt"),
            ),
            (
                "data/pages/genealogy/_template.txt",
                include_str!("starter/legacy/genealogy_template_v20.txt"),
                include_str!("starter/genealogy_template.txt"),
            ),
            (
                "data/pages/genealogy/chart.txt",
                include_str!("starter/legacy/genealogy_chart_v20.txt"),
                include_str!("starter/genealogy_chart.txt"),
            ),
            (
                "data/pages/genealogy/start.txt",
                include_str!("starter/legacy/genealogy_start_v21.txt"),
                include_str!("starter/genealogy_start.txt"),
            ),
            (
                "data/pages/genealogy/_template.txt",
                include_str!("starter/legacy/genealogy_template_v21.txt"),
                include_str!("starter/genealogy_template.txt"),
            ),
            (
                "data/pages/genealogy/chart.txt",
                include_str!("starter/legacy/genealogy_chart_v21.txt"),
                include_str!("starter/genealogy_chart.txt"),
            ),
            (
                "data/pages/bible/notes/start.txt",
                include_str!("starter/legacy/bible_notes_start_v18.txt"),
                include_str!("starter/bible/notes/start.txt"),
            ),
            (
                "data/pages/bible/notes/start.txt",
                include_str!("starter/legacy/bible_study_notes_start_v41.txt"),
                include_str!("starter/bible/notes/start.txt"),
            ),
            (
                "data/pages/bible/notes/_template.txt",
                include_str!("starter/legacy/bible_notes_template_v18.txt"),
                include_str!("starter/bible/notes/_template.txt"),
            ),
            (
                "data/pages/bible/notes/entry/_template.txt",
                include_str!("starter/legacy/bible_notes_entry_template_v40.txt"),
                include_str!("starter/bible/notes/entry/_template.txt"),
            ),
            (
                "data/pages/journal/start.txt",
                include_str!("starter/legacy/journal_start_v7.txt"),
                include_str!("starter/journal_start.txt"),
            ),
            (
                "data/pages/journal/start.txt",
                include_str!("starter/legacy/journal_start_v8.txt"),
                include_str!("starter/journal_start.txt"),
            ),
            (
                "data/pages/journal/start.txt",
                include_str!("starter/legacy/journal_start_v9.txt"),
                include_str!("starter/journal_start.txt"),
            ),
            (
                "data/pages/journal/start.txt",
                include_str!("starter/legacy/journal_start_v10.txt"),
                include_str!("starter/journal_start.txt"),
            ),
            (
                "data/pages/portfolio/start.txt",
                include_str!("starter/legacy/portfolio_start_v1.txt"),
                include_str!("starter/portfolio_start.txt"),
            ),
            (
                "data/pages/portfolio/start.txt",
                include_str!("starter/legacy/portfolio_start_v2.txt"),
                include_str!("starter/portfolio_start.txt"),
            ),
            (
                "data/pages/portfolio/start.txt",
                include_str!("starter/legacy/portfolio_start_v3.txt"),
                include_str!("starter/portfolio_start.txt"),
            ),
            (
                "data/pages/portfolio/residential.txt",
                include_str!("starter/legacy/portfolio_residential_v1.txt"),
                include_str!("starter/portfolio_residential.txt"),
            ),
            (
                "data/pages/portfolio/residential.txt",
                include_str!("starter/legacy/portfolio_residential_v2.txt"),
                include_str!("starter/portfolio_residential.txt"),
            ),
            (
                "data/pages/portfolio/employment.txt",
                include_str!("starter/legacy/portfolio_employment_v1.txt"),
                include_str!("starter/portfolio_employment.txt"),
            ),
            (
                "data/pages/portfolio/employment.txt",
                include_str!("starter/legacy/portfolio_employment_v2.txt"),
                include_str!("starter/portfolio_employment.txt"),
            ),
            (
                "data/pages/portfolio/employment.txt",
                include_str!("starter/legacy/portfolio_employment_v3.txt"),
                include_str!("starter/portfolio_employment.txt"),
            ),
            (
                "data/pages/portfolio/credentials.txt",
                include_str!("starter/legacy/portfolio_credentials_v1.txt"),
                include_str!("starter/portfolio_credentials.txt"),
            ),
            (
                "data/pages/portfolio/credentials.txt",
                include_str!("starter/legacy/portfolio_credentials_v2.txt"),
                include_str!("starter/portfolio_credentials.txt"),
            ),
            (
                "data/pages/portfolio/credentials.txt",
                include_str!("starter/legacy/portfolio_credentials_v3.txt"),
                include_str!("starter/portfolio_credentials.txt"),
            ),
            (
                "data/pages/journal/_template.txt",
                include_str!("starter/legacy/journal_template_v7.txt"),
                include_str!("starter/journal_template.txt"),
            ),
            (
                "data/pages/journal/_template.txt",
                include_str!("starter/legacy/journal_template_v8.txt"),
                include_str!("starter/journal_template.txt"),
            ),
        ],
    );
    starter::replace_exact_text(
        wiki,
        "data/pages/start.txt",
        &[(
            "[[genealogy:start|Family history]]",
            "[[genealogy:start|Genealogy]]",
        )],
    )?;
    starter::replace_exact_text(
        wiki,
        "data/pages/sidebar.txt",
        &[(
            "[[genealogy:start|Family history]]",
            "[[genealogy:start|Genealogy]]",
        )],
    )?;
    starter::replace_exact_text(
        wiki,
        "data/pages/genealogy/start.txt",
        &[
            ("====== Family history ======", "====== Genealogy ======"),
            ("===== Explore family connections =====", "===== Family Group Sheets ====="),
            (
                "  * [[genealogy:families:start|Create a family group]] — record parent or partner roles, children, relationships, and sources on one sheet.",
                "[[genealogy:families:start|Open Family Group Sheets]]",
            ),
            (
                "  * [[genealogy:chart|Build a family tree]] — follow parents and earlier generations, or switch to Descendants to follow children and family groups.",
                "",
            ),
            ("  * [[genealogy:chart_blank|Print a blank family tree]] — fill it in by hand.", ""),
            (
                "  * The ancestor chart focuses on parents; the Descendants view follows children and family groups. Living relatives are marked in the tree, and the redacted view hides their names.",
                "",
            ),
        ],
    )?;
    starter::replace_exact_text(
        wiki,
        "data/pages/genealogy/start.txt",
        &[
            (
                "  * [[genealogy:chart|Build a family tree]] — follow parents and earlier generations one step at a time.\n",
                "",
            ),
            (
                "  * Family trees focus on parents and ancestors. Living relatives are marked in the tree, and the redacted view hides their names.\n",
                "",
            ),
        ],
    )?;
    starter::replace_exact_text(
        wiki,
        "data/pages/genealogy/_template.txt",
        &[
            (
                "Record spouses, children, siblings, and other family links here. The ancestor chart below follows parents.",
                "Use Family Group Sheets to record this person's parents or partners, children, relationship types, and sources. Add other family notes here.",
            ),
            ("===== Ancestor chart =====\n\n{{pedigree>@ID@}}", ""),
        ],
    )?;
    starter::replace_exact_text(
        wiki,
        "data/pages/genealogy/families/start.txt",
        &[
            ("====== Family Groups ======", "====== Family Group Sheets ======"),
            (
                "===== Create a family group =====",
                "===== Create a Family Group Sheet =====",
            ),
            (
                "Choose relationship types for partners and children, and decide whether each parent or partner should appear as a father, mother, or family-only connection in ancestor charts.",
                "",
            ),
            (
                "Saved sheets appear here. Open one to review or update it; its people are linked to their individual pages, ancestor charts, and Descendants view.",
                "Saved sheets appear here. Open one to review or update it; the people on each sheet link to their individual pages. Use a separate sheet for each partnership.",
            ),
        ],
    )?;
    starter::replace_exact_text(
        wiki,
        "data/pages/portfolio/profile.txt",
        &[
            (
                "{{topic>portfolio:employment?employment&table&header&firsthl&date&nouser}}",
                "{{topic>portfolio:employment?employment&table&header&firsthl&date&nouser&desc}}",
            ),
            (
                "{{topic>portfolio:credentials?credential&table&header&firsthl&date&nouser}}",
                "{{topic>portfolio:credentials?credential&table&header&firsthl&date&nouser&desc}}",
            ),
            (
                "{{topic>portfolio:credentials?credential&table&header&firsthl&date&nouser&desc}}",
                "{{awportfolio>credential}}",
            ),
            (
                "Add degrees, licenses, certificates, and relevant training. Saved records appear in a table below this form.",
                "Add degrees, licenses, certificates, and relevant training. The table shows the name, school/issuer, earned/completed date, and expiration/renewal date when present.",
            ),
            (
                "{{topic>portfolio:residential?residence&table&header&firsthl&date&nouser}}",
                "{{topic>portfolio:residential?residence&table&header&firsthl&date&nouser&desc}}",
            ),
            (
                "{{topic>portfolio:residential?residence&table&header&firsthl&date&nouser&desc}}",
                "{{awportfolio>residential}}",
            ),
            (
                "Add address history when it is useful for applications. Saved records appear in a table below this form.",
                "Add address history when it is useful for applications. The table shows each address and its move-in/move-out dates; open a record for its other details.",
            ),
        ],
    )?;
    starter::retire_legacy(wiki, LEGACY);
    let ancestor_chart_page = wiki.join("data/pages/genealogy/chart.txt");
    if let Err(error) = fs::remove_file(&ancestor_chart_page) {
        if error.kind() != std::io::ErrorKind::NotFound {
            return Err(error.into());
        }
    }
    starter::write_missing(wiki, STARTER);
    starter::write_missing(wiki, deuterocanon::PAGES);
    Ok(())
}

/// Curated plugins shipped with the app. Existing plugins are not overwritten, except the prior ArchiveWiki
/// Genealogy build, which is upgraded only after an exact match against its shipped files.
const AWGENEALOGY_V1_FILES: &[(&str, &str)] = &[
    ("action.php", include_str!("starter/legacy/awgenealogy_v1/action.php")),
    ("helper.php", include_str!("starter/legacy/awgenealogy_v1/helper.php")),
    ("plugin.info.txt", include_str!("starter/legacy/awgenealogy_v1/plugin.info.txt")),
    ("print.css", include_str!("starter/legacy/awgenealogy_v1/print.css")),
    ("script.js", include_str!("starter/legacy/awgenealogy_v1/script.js")),
    ("style.css", include_str!("starter/legacy/awgenealogy_v1/style.css")),
    ("syntax/pedigree.php", include_str!("starter/legacy/awgenealogy_v1/syntax/pedigree.php")),
    ("syntax/person.php", include_str!("starter/legacy/awgenealogy_v1/syntax/person.php")),
];
const AWGENEALOGY_V2_HASHES: &[(&str, &str)] = &[
    ("action.php", "7e7e5068db229baa78c04357c5c725f112726fc909303a1fc2d7bc9a8f809e7f"),
    ("helper.php", "0e54b8835fdb672877a8a8f3c2cf3fe811623439373ac06fb20efd6bbe36ed07"),
    ("plugin.info.txt", "0dd36ea60f1bf661b02a3eae079c49f21513d79afa4b7c8314165190e7cd1bc2"),
    ("print.css", "5a93c3b14d911850c3e299b241310f644e7684dab1cbfa60f6af8b239013a471"),
    ("script.js", "b9e548ff885eb081945b3b0f2fd75572bae7d9fa27576ded6f412f77983d753a"),
    ("style.css", "88a16bed4222fce19888adc1eaef9250a5323b92f626aa4c4e0f164f2c22f779"),
    ("syntax/directory.php", "2a4d51bbbc257f9fd590408ffb266a62e80c6a41cdfabcee9df6f8126f630ed9"),
    ("syntax/familygroup.php", "2b3f3c283030574f90461df4bef0eb0206721b9dfa0545d3b827a23c165793c6"),
    ("syntax/newperson.php", "993b11a382f96057887e3803ea6bba03395b6cc17cb8599342ef343b4e93d442"),
    ("syntax/pedigree.php", "3bc5624907770ac3b080655c9d2fcf79d2d05bfad85e645ed96ead9b99da0705"),
    ("syntax/person.php", "f3d1dc8286a2c65d71ef1e252c36ff277960446216bcf95bb93f583a7483129c"),
];
const AWGENEALOGY_V3_HASHES: &[(&str, &str)] = &[
    ("action.php", "7e7e5068db229baa78c04357c5c725f112726fc909303a1fc2d7bc9a8f809e7f"),
    ("helper.php", "67f0b3d10387c40fee241966f8c6d6d1d5a910adbeb1e5e7db6fcde88365c0fa"),
    ("plugin.info.txt", "3b1e4c6623f5b42e3efb29e9f4eb5017cbd63de78f6ce94b3cbd78f8cc233f9a"),
    ("print.css", "5a93c3b14d911850c3e299b241310f644e7684dab1cbfa60f6af8b239013a471"),
    ("script.js", "b9e548ff885eb081945b3b0f2fd75572bae7d9fa27576ded6f412f77983d753a"),
    ("style.css", "bf583915552544f8c6dbdb5d738e274b204f54b1a4d6425d70032e8660f42ec0"),
    ("syntax/directory.php", "2a4d51bbbc257f9fd590408ffb266a62e80c6a41cdfabcee9df6f8126f630ed9"),
    ("syntax/familygroup.php", "2b3f3c283030574f90461df4bef0eb0206721b9dfa0545d3b827a23c165793c6"),
    ("syntax/newperson.php", "993b11a382f96057887e3803ea6bba03395b6cc17cb8599342ef343b4e93d442"),
    ("syntax/pedigree.php", "3bc5624907770ac3b080655c9d2fcf79d2d05bfad85e645ed96ead9b99da0705"),
    ("syntax/person.php", "8c895dd3a703c52c78ec12cce0d45da157e1ef5121ced2a8769e2ef8d2736e90"),
];
const AWGENEALOGY_V4_HASHES: &[(&str, &str)] = &[
    ("action.php", "5aa84d40fec093fbaa997378f461fbaac9e0a4f42621425603f3b751785b2255"),
    ("helper.php", "c33745aeaaad9e197950c3623f184cfa90d8683c795b46f35fa968a2085cedc6"),
    ("plugin.info.txt", "dfcf73a231fe7b8b5236d09229445495e7297a932ce2cf4dca7fe61932916aab"),
    ("print.css", "5a93c3b14d911850c3e299b241310f644e7684dab1cbfa60f6af8b239013a471"),
    ("script.js", "916e3b2d5a46245cc904f6cb518ab7474c7b5ff8dca6e7537f8b03451d5b4cef"),
    ("style.css", "849b7fee63ae532c1962aeca09cd9e1c75bd5b18428bee807debb16a84e518e5"),
    ("syntax/directory.php", "2a4d51bbbc257f9fd590408ffb266a62e80c6a41cdfabcee9df6f8126f630ed9"),
    ("syntax/familygroup.php", "2b3f3c283030574f90461df4bef0eb0206721b9dfa0545d3b827a23c165793c6"),
    ("syntax/newperson.php", "993b11a382f96057887e3803ea6bba03395b6cc17cb8599342ef343b4e93d442"),
    ("syntax/pedigree.php", "3bc5624907770ac3b080655c9d2fcf79d2d05bfad85e645ed96ead9b99da0705"),
    ("syntax/person.php", "8c895dd3a703c52c78ec12cce0d45da157e1ef5121ced2a8769e2ef8d2736e90"),
];
const AWGENEALOGY_V5_HASHES: &[(&str, &str)] = &[
    ("action.php", "d313f57061afa022b9f2f9a7ea407e5783e46386982538824a7bf9166ecc58dd"),
    ("helper.php", "b74a9ffbaed4d7cb1abf15a5ea80be1c8cecacbe89fcd8ac4f9218f6d14c64b7"),
    ("plugin.info.txt", "dfcf73a231fe7b8b5236d09229445495e7297a932ce2cf4dca7fe61932916aab"),
    ("print.css", "5a93c3b14d911850c3e299b241310f644e7684dab1cbfa60f6af8b239013a471"),
    ("script.js", "916e3b2d5a46245cc904f6cb518ab7474c7b5ff8dca6e7537f8b03451d5b4cef"),
    ("style.css", "849b7fee63ae532c1962aeca09cd9e1c75bd5b18428bee807debb16a84e518e5"),
    ("syntax/directory.php", "2a4d51bbbc257f9fd590408ffb266a62e80c6a41cdfabcee9df6f8126f630ed9"),
    ("syntax/familygroup.php", "2b3f3c283030574f90461df4bef0eb0206721b9dfa0545d3b827a23c165793c6"),
    ("syntax/newperson.php", "993b11a382f96057887e3803ea6bba03395b6cc17cb8599342ef343b4e93d442"),
    ("syntax/pedigree.php", "3bc5624907770ac3b080655c9d2fcf79d2d05bfad85e645ed96ead9b99da0705"),
    ("syntax/person.php", "8c895dd3a703c52c78ec12cce0d45da157e1ef5121ced2a8769e2ef8d2736e90"),
];
const AWGENEALOGY_V6_HASHES: &[(&str, &str)] = &[
    ("action.php", "d313f57061afa022b9f2f9a7ea407e5783e46386982538824a7bf9166ecc58dd"),
    ("helper.php", "b74a9ffbaed4d7cb1abf15a5ea80be1c8cecacbe89fcd8ac4f9218f6d14c64b7"),
    ("plugin.info.txt", "dfcf73a231fe7b8b5236d09229445495e7297a932ce2cf4dca7fe61932916aab"),
    ("print.css", "5a93c3b14d911850c3e299b241310f644e7684dab1cbfa60f6af8b239013a471"),
    ("script.js", "916e3b2d5a46245cc904f6cb518ab7474c7b5ff8dca6e7537f8b03451d5b4cef"),
    ("style.css", "49cf1293684d00923441c65948acd929c1e00795eec7f2aa76dd10e1ccec1776"),
    ("syntax/directory.php", "2a4d51bbbc257f9fd590408ffb266a62e80c6a41cdfabcee9df6f8126f630ed9"),
    ("syntax/familygroup.php", "2b3f3c283030574f90461df4bef0eb0206721b9dfa0545d3b827a23c165793c6"),
    ("syntax/newperson.php", "993b11a382f96057887e3803ea6bba03395b6cc17cb8599342ef343b4e93d442"),
    ("syntax/pedigree.php", "3bc5624907770ac3b080655c9d2fcf79d2d05bfad85e645ed96ead9b99da0705"),
    ("syntax/person.php", "8c895dd3a703c52c78ec12cce0d45da157e1ef5121ced2a8769e2ef8d2736e90"),
];
const AWGENEALOGY_V7_HASHES: &[(&str, &str)] = &[
    ("action.php", "7983c8430589cbc823188942cee2567a59ac898b6cbde6a00ad24a024c3ab6aa"),
    ("helper.php", "feb28e0b99fd3d7924d578c6e4d7666e1894a7f3f3cf8f25c3ad504d022023af"),
    ("plugin.info.txt", "dfcf73a231fe7b8b5236d09229445495e7297a932ce2cf4dca7fe61932916aab"),
    ("print.css", "5bb3b7ac317da8ab75039d8986ac0f390fcab1436d0cd37b16173e67bb746d51"),
    ("script.js", "6f6a1796d4f87c362435bef80e731500a4f3c31689f25f3f7116a66a3110fbe9"),
    ("style.css", "dbc6850e46f4b7f3a17e536d513668ccb12ae90b37ca1205f78b69eb7d35aeef"),
    ("syntax/directory.php", "2a4d51bbbc257f9fd590408ffb266a62e80c6a41cdfabcee9df6f8126f630ed9"),
    ("syntax/familygroup.php", "2b7ad951d7b70a66327a0976ceef8f0950d1e3ccf47446191bbb4cbda87e2411"),
    ("syntax/newperson.php", "42aef5e0f1ac783ee157a31182c888a3c667895197178fac4383df9dafef1299"),
    ("syntax/pedigree.php", "79e149c9df14e9f179689200e435467a5937a01707d35d536d76d324c74e5051"),
    ("syntax/person.php", "a1cf08bbbc587c1e4b66fe0d6e3bd72d3d59190c6f4cd599babfbe01dd481934"),
];
const AWGENEALOGY_V8_HASHES: &[(&str, &str)] = &[
    ("action.php", "7983c8430589cbc823188942cee2567a59ac898b6cbde6a00ad24a024c3ab6aa"),
    ("helper.php", "d7723aa66dfde86b021009d38894406c766b7b56ec223989e2c9dc389feb72b9"),
    ("plugin.info.txt", "dfcf73a231fe7b8b5236d09229445495e7297a932ce2cf4dca7fe61932916aab"),
    ("print.css", "5bb3b7ac317da8ab75039d8986ac0f390fcab1436d0cd37b16173e67bb746d51"),
    ("script.js", "6f6a1796d4f87c362435bef80e731500a4f3c31689f25f3f7116a66a3110fbe9"),
    ("style.css", "dbc6850e46f4b7f3a17e536d513668ccb12ae90b37ca1205f78b69eb7d35aeef"),
    ("syntax/directory.php", "2a4d51bbbc257f9fd590408ffb266a62e80c6a41cdfabcee9df6f8126f630ed9"),
    ("syntax/familygroup.php", "2b7ad951d7b70a66327a0976ceef8f0950d1e3ccf47446191bbb4cbda87e2411"),
    ("syntax/newperson.php", "42aef5e0f1ac783ee157a31182c888a3c667895197178fac4383df9dafef1299"),
    ("syntax/pedigree.php", "79e149c9df14e9f179689200e435467a5937a01707d35d536d76d324c74e5051"),
    ("syntax/person.php", "a1cf08bbbc587c1e4b66fe0d6e3bd72d3d59190c6f4cd599babfbe01dd481934"),
];
const AWGENEALOGY_V9_HASHES: &[(&str, &str)] = &[
    ("action.php", "160cfffd745cdae48b7c0d1b68fb2a579de7bc82c55e139401f53041098702fe"),
    ("helper.php", "e583f7aa58466616fcaf7357830eb5d09e63244f750f17b40053a9a2589e9955"),
    ("plugin.info.txt", "5d9014859bf6627bcc2c83b951c241ec8f43ecb9e7b13bc6545f48c0b80e82a1"),
    ("print.css", "5bb3b7ac317da8ab75039d8986ac0f390fcab1436d0cd37b16173e67bb746d51"),
    ("script.js", "352ec4350f520616ae6b1028bca4cbb4014ef9d040396c91efc05949a5e3bd53"),
    ("style.css", "dbc6850e46f4b7f3a17e536d513668ccb12ae90b37ca1205f78b69eb7d35aeef"),
    ("syntax/directory.php", "2a4d51bbbc257f9fd590408ffb266a62e80c6a41cdfabcee9df6f8126f630ed9"),
    ("syntax/familygroup.php", "a6adb3911dbe352e7925013fcdad4d500e1929fb5e597209cf8706c291e95310"),
    ("syntax/newperson.php", "42aef5e0f1ac783ee157a31182c888a3c667895197178fac4383df9dafef1299"),
    ("syntax/pedigree.php", "79e149c9df14e9f179689200e435467a5937a01707d35d536d76d324c74e5051"),
    ("syntax/person.php", "a1cf08bbbc587c1e4b66fe0d6e3bd72d3d59190c6f4cd599babfbe01dd481934"),
];
const AWGENEALOGY_V10_HASHES: &[(&str, &str)] = &[
    ("action.php", "cdb842e0f8e60b3e81f958ce8a18b2df68581fc57cd28245917b85ecc3695a88"),
    ("helper.php", "29ad8ceb5d5000d230ddaf5438e87a797237cd62beca9ed2a0760cefe798b940"),
    ("plugin.info.txt", "f0a12512f56e7787aeb46565dedb915ab8746917d01a824f34f9e87c02ccdb11"),
    ("print.css", "5bb3b7ac317da8ab75039d8986ac0f390fcab1436d0cd37b16173e67bb746d51"),
    ("script.js", "3879b3c972f148e4f3a9b1e98b0c816f110159da851b2d619a3691e4ff7504ac"),
    ("style.css", "f9126c8bab9b83151926d2acb7fa31a7a641c830a2b2dcfa6368babf2c1d5043"),
    ("syntax/directory.php", "871a508aa934bbd157acb1e202e484cc88ac1441bef44325f22f4aff823ff0f5"),
    ("syntax/familygroup.php", "02b7fdb37dabec4eb9e63061f704d9c13db57007c31a107fe9186e1e7d42c0a5"),
    ("syntax/newperson.php", "42aef5e0f1ac783ee157a31182c888a3c667895197178fac4383df9dafef1299"),
    ("syntax/pedigree.php", "79e149c9df14e9f179689200e435467a5937a01707d35d536d76d324c74e5051"),
    ("syntax/person.php", "a1cf08bbbc587c1e4b66fe0d6e3bd72d3d59190c6f4cd599babfbe01dd481934"),
];
const AWGENEALOGY_V11_HASHES: &[(&str, &str)] = &[
    ("action.php", "cdb842e0f8e60b3e81f958ce8a18b2df68581fc57cd28245917b85ecc3695a88"),
    ("helper.php", "e242026aeb48371bd023a28ee8f74dd15831e8e80b2468f3cff452d041e153b0"),
    ("plugin.info.txt", "d46508f4e1fe9231baa8c47eb665fa54cf6f17da25ca60aba6ffceb658080929"),
    ("print.css", "5bb3b7ac317da8ab75039d8986ac0f390fcab1436d0cd37b16173e67bb746d51"),
    ("script.js", "2d48f1abe2489947c686b5152faebb8264aa0410e9eae9ca7e7e98349262936b"),
    ("style.css", "e270f4390a4681bd28b516d972fb0b8247e4e40625a106176ecb15f642b6dc70"),
    ("syntax/directory.php", "79e7610c175c81daba16469834bf14b534876d4260936bdabfcb6c097c08a9b2"),
    ("syntax/familygroup.php", "0b0454a3ef1ee3c87cd9897be870c1a35f4d4e87195d7a4f25d546c3442312f1"),
    ("syntax/newperson.php", "692042b3570a596839c6aa328cbecf7046960ece702b92968ce172941aa122ae"),
    ("syntax/pedigree.php", "79e149c9df14e9f179689200e435467a5937a01707d35d536d76d324c74e5051"),
    ("syntax/person.php", "a1cf08bbbc587c1e4b66fe0d6e3bd72d3d59190c6f4cd599babfbe01dd481934"),
];
const AWGENEALOGY_2026_11_26_HASHES: &[(&str, &str)] = &[
    ("action.php", "7983c8430589cbc823188942cee2567a59ac898b6cbde6a00ad24a024c3ab6aa"),
    ("helper.php", "d7723aa66dfde86b021009d38894406c766b7b56ec223989e2c9dc389feb72b9"),
    ("plugin.info.txt", "dfcf73a231fe7b8b5236d09229445495e7297a932ce2cf4dca7fe61932916aab"),
    ("print.css", "5bb3b7ac317da8ab75039d8986ac0f390fcab1436d0cd37b16173e67bb746d51"),
    ("script.js", "3ff98e332d80653b0d887e94cdcb6564821837575f235a09b5513405edb2eb58"),
    ("style.css", "dbc6850e46f4b7f3a17e536d513668ccb12ae90b37ca1205f78b69eb7d35aeef"),
    ("syntax/directory.php", "2a4d51bbbc257f9fd590408ffb266a62e80c6a41cdfabcee9df6f8126f630ed9"),
    ("syntax/familygroup.php", "2b7ad951d7b70a66327a0976ceef8f0950d1e3ccf47446191bbb4cbda87e2411"),
    ("syntax/newperson.php", "42aef5e0f1ac783ee157a31182c888a3c667895197178fac4383df9dafef1299"),
    ("syntax/pedigree.php", "79e149c9df14e9f179689200e435467a5937a01707d35d536d76d324c74e5051"),
    ("syntax/person.php", "a1cf08bbbc587c1e4b66fe0d6e3bd72d3d59190c6f4cd599babfbe01dd481934"),
];
const AWGENEALOGY_PRE_FAMILY_GROUP_HASHES: &[(&str, &str)] = &[
    ("action.php", "22035636a43cf5a585a64031c63dff2b941777b796207d992d82c8dae75ff29b"),
    ("helper.php", "ac6238f91dc6777119dcc8be1fc7f63c57bcd93d46847a5ff345b10cfe53b8cd"),
    ("plugin.info.txt", "c84c6073d34e10e05988d75f0df809e34b0df6f832d91b999d24eddfcc0fca2e"),
    ("print.css", "aeae3e2a0710ce60cb2afb8183d62c88555b34adb32ef49e0c0ce6741393d37d"),
    ("script.js", "42e6d2294ae19455285ca49ee619a62fc8b838079a7430d6ec2353c5c2bf3a69"),
    ("style.css", "5a05fce1e7b58c7ad8599f613819f4a25a33244ff983e88fd704f7e5d7b965af"),
    ("syntax/pedigree.php", "2f3a7ca2c5ea4c00c65929b31c28a41002981ce2d82967419543679ec2cf5aa6"),
    ("syntax/person.php", "f3d1dc8286a2c65d71ef1e252c36ff277960446216bcf95bb93f583a7483129c"),
];

fn plugin_matches_hash_snapshot(dst: &Path, actual: &[PathBuf], snapshot: &[(&str, &str)]) -> bool {
    let mut expected: Vec<PathBuf> = snapshot.iter().map(|(path, _)| PathBuf::from(*path)).collect();
    expected.sort();
    if actual != expected.as_slice() {
        return false;
    }
    snapshot.iter().all(|(path, hash)| {
        snapshot::sha256_file(&dst.join(path))
            .map(|actual| actual == *hash)
            .unwrap_or(false)
    })
}

fn collect_plugin_files(root: &Path, dir: &Path, files: &mut Vec<PathBuf>) -> bool {
    let Ok(entries) = fs::read_dir(dir) else { return false };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { return false };
        if kind.is_dir() {
            if !collect_plugin_files(root, &path, files) { return false; }
        } else if kind.is_file() {
            let Ok(rel) = path.strip_prefix(root) else { return false };
            files.push(rel.to_path_buf());
        } else {
            return false;
        }
    }
    true
}

/// Upgrade only exact snapshots of bundled ArchiveWiki Genealogy versions; user-edited plugins are left intact.
fn upgrade_unmodified_awgenealogy(src: &Path, dst: &Path, target_root: &Path) {
    if !dst.is_dir() { return; }
    let mut actual = Vec::new();
    if !collect_plugin_files(dst, dst, &mut actual) { return; }
    actual.sort();
    let mut expected: Vec<PathBuf> = AWGENEALOGY_V1_FILES.iter().map(|(p, _)| PathBuf::from(*p)).collect();
    expected.sort();
    let mut matches_v1 = actual == expected;
    if matches_v1 {
        for (rel, shipped) in AWGENEALOGY_V1_FILES {
            if fs::read_to_string(dst.join(*rel)).map(|s| s != *shipped).unwrap_or(true) {
                matches_v1 = false;
                break;
            }
        }
    }
    if plugin_matches_hash_snapshot(dst, &actual, AWGENEALOGY_V11_HASHES) {
        return;
    }
    let matches_known_release = plugin_matches_hash_snapshot(dst, &actual, AWGENEALOGY_V10_HASHES)
        || plugin_matches_hash_snapshot(dst, &actual, AWGENEALOGY_2026_11_26_HASHES)
        || plugin_matches_hash_snapshot(dst, &actual, AWGENEALOGY_V9_HASHES)
        || plugin_matches_hash_snapshot(dst, &actual, AWGENEALOGY_V8_HASHES)
        || plugin_matches_hash_snapshot(dst, &actual, AWGENEALOGY_V7_HASHES)
        || plugin_matches_hash_snapshot(dst, &actual, AWGENEALOGY_V6_HASHES)
        || plugin_matches_hash_snapshot(dst, &actual, AWGENEALOGY_V5_HASHES)
        || plugin_matches_hash_snapshot(dst, &actual, AWGENEALOGY_V4_HASHES)
        || plugin_matches_hash_snapshot(dst, &actual, AWGENEALOGY_V3_HASHES)
        || plugin_matches_hash_snapshot(dst, &actual, AWGENEALOGY_V2_HASHES)
        || plugin_matches_hash_snapshot(dst, &actual, AWGENEALOGY_PRE_FAMILY_GROUP_HASHES);
    if !matches_v1 && !matches_known_release {
        return;
    }

    let stage = target_root.join(format!(".awgenealogy-update-{}", std::process::id()));
    let backup = target_root.join(format!(".awgenealogy-previous-{}", std::process::id()));
    if stage.exists() || backup.exists() { return; }
    if copy_tree(src, &stage, Path::new(""), &[]).is_err() {
        let _ = fs::remove_dir_all(&stage);
        return;
    }
    if fs::rename(dst, &backup).is_err() {
        let _ = fs::remove_dir_all(&stage);
        return;
    }
    if fs::rename(&stage, dst).is_err() {
        let _ = fs::rename(&backup, dst);
        let _ = fs::remove_dir_all(&stage);
        return;
    }
    let _ = fs::remove_dir_all(backup);
}

const AWPORTFOLIO_V1_FILES: &[(&str, &str)] = &[
    ("plugin.info.txt", include_str!("starter/legacy/awportfolio_v1/plugin.info.txt")),
    ("syntax/residential.php", include_str!("starter/legacy/awportfolio_v1/syntax/residential.php")),
];

const AWPORTFOLIO_V2_FILES: &[(&str, &str)] = &[
    ("plugin.info.txt", include_str!("starter/legacy/awportfolio_v2/plugin.info.txt")),
    ("syntax/records.php", include_str!("starter/legacy/awportfolio_v2/syntax/records.php")),
];

const AWPORTFOLIO_V3_FILES: &[(&str, &str)] = &[
    ("plugin.info.txt", include_str!("starter/legacy/awportfolio_v3/plugin.info.txt")),
    ("syntax/records.php", include_str!("starter/legacy/awportfolio_v3/syntax/records.php")),
];

const AWPORTFOLIO_V4_FILES: &[(&str, &str)] = &[
    ("plugin.info.txt", include_str!("starter/legacy/awportfolio_v4/plugin.info.txt")),
    ("syntax/records.php", include_str!("starter/legacy/awportfolio_v4/syntax/records.php")),
];

/// Upgrade only the original bundled Portfolio summary plugin; preserve locally edited plugin files.
fn upgrade_unmodified_awportfolio(src: &Path, dst: &Path, target_root: &Path) {
    if !dst.is_dir() { return; }
    let mut actual = Vec::new();
    if !collect_plugin_files(dst, dst, &mut actual) { return; }
    actual.sort();
    let unchanged = [
        AWPORTFOLIO_V1_FILES,
        AWPORTFOLIO_V2_FILES,
        AWPORTFOLIO_V3_FILES,
        AWPORTFOLIO_V4_FILES,
    ]
    .iter()
    .any(|snapshot| {
        let mut expected: Vec<PathBuf> = snapshot.iter().map(|(path, _)| PathBuf::from(*path)).collect();
        expected.sort();
        actual == expected
            && snapshot.iter().all(|(path, shipped)| {
                fs::read_to_string(dst.join(*path))
                    .map(|current| current == *shipped)
                    .unwrap_or(false)
            })
    });
    if !unchanged { return; }

    let stage = target_root.join(format!(".awportfolio-update-{}", std::process::id()));
    let backup = target_root.join(format!(".awportfolio-previous-{}", std::process::id()));
    if stage.exists() || backup.exists() { return; }
    if copy_tree(src, &stage, Path::new(""), &[]).is_err() {
        let _ = fs::remove_dir_all(&stage);
        return;
    }
    if fs::rename(dst, &backup).is_err() {
        let _ = fs::remove_dir_all(&stage);
        return;
    }
    if fs::rename(&stage, dst).is_err() {
        let _ = fs::rename(&backup, dst);
        let _ = fs::remove_dir_all(&stage);
        return;
    }
    let _ = fs::remove_dir_all(backup);
}

fn install_plugins(l: &Layout) {
    let Ok(rd) = fs::read_dir(&l.bundle_plugins) else { return };
    let offered_file = l.wiki.join(".archivewiki-plugins");
    let mut offered: Vec<String> = fs::read_to_string(&offered_file)
        .unwrap_or_default()
        .lines()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let target_root = l.wiki.join("lib").join("plugins");
    let mut changed = false;
    for e in rd.flatten() {
        if !e.path().is_dir() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if offered.contains(&name) {
            if name == "awgenealogy" {
                upgrade_unmodified_awgenealogy(&e.path(), &target_root.join(&name), &target_root);
            } else if name == "awportfolio" {
                upgrade_unmodified_awportfolio(&e.path(), &target_root.join(&name), &target_root);
            }
            continue;
        }
        let dst = target_root.join(&name);
        if !dst.exists() && copy_tree(&e.path(), &dst, Path::new(""), &[]).is_err() {
            let _ = fs::remove_dir_all(&dst);
            continue;
        }
        if name == "awgenealogy" {
            upgrade_unmodified_awgenealogy(&e.path(), &dst, &target_root);
        } else if name == "awportfolio" {
            upgrade_unmodified_awportfolio(&e.path(), &dst, &target_root);
        }
        offered.push(name);
        changed = true;
    }
    if changed {
        let _ = fs::write(&offered_file, offered.join("\n"));
    }
}

/// Map internal ArchiveWiki action links to native actions.
fn app_action(url: &str) -> Option<UserEvent> {
    let (_, query) = url.split_once('?')?;
    let query = query.split('#').next().unwrap_or(query);
    let id = query.split('&').find_map(|part| {
        let (key, value) = part.split_once('=')?;
        (key == "id").then_some(value)
    })?;
    let id = id.replace("%3A", ":").replace("%3a", ":");
    match id.as_str() {
        "archivewiki:action_today_journal" => Some(UserEvent::TodayJournal),
        "archivewiki:action_new_note" => Some(UserEvent::QuickNote),
        "archivewiki:action_create_page" => Some(UserEvent::FocusNewPage),
        "archivewiki:action_search" => Some(UserEvent::SearchArchive),
        _ => None,
    }
}

/// Setup wizard until DokuWiki has been configured, the wiki itself afterwards.
fn start_url(l: &Layout, origin: &str) -> String {
    // The secret in the first URL makes the server set a session cookie for this window (see router.php).
    wiki_url_with_session_token(
        origin,
        initial_wiki_route(l.wiki.join("conf").join("local.php").exists(), false),
        &l.token,
    )
}

fn login_url(l: &Layout, origin: &str) -> String {
    wiki_url_with_session_token(
        origin,
        initial_wiki_route(l.wiki.join("conf").join("local.php").exists(), true),
        &l.token,
    )
}

fn wiki_url_with_session_token(origin: &str, route: &str, token: &str) -> String {
    let separator = if route.contains('?') { '&' } else { '?' };
    format!("{origin}{route}{separator}aw={token}")
}

fn startup_action(url: &str, startup_page: bool) -> Option<&str> {
    let action = url.strip_prefix("archivewiki://startup/")?;
    if action == "menu" {
        return Some(action);
    }
    if !startup_page {
        return None;
    }
    let profile = action.strip_prefix("open/").is_some_and(|id| id == DEFAULT_WIKI_ID || valid_wiki_profile_id(id));
    (profile || matches!(action, "create" | "import" | "continue" | "help" | "quit")).then_some(action)
}

fn initial_wiki_route(configured: bool, login: bool) -> &'static str {
    match (configured, login) {
        (false, _) => "/install.php",
        (true, true) => "/doku.php?do=login",
        (true, false) => "/doku.php",
    }
}

/// Overlay src onto dst. Existing files under data/ are never overwritten.
/// `exclude_top` skips named top-level entries (used to snapshot everything except data/).
fn copy_tree(src: &Path, dst: &Path, rel: &Path, exclude_top: &[&str]) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if rel.as_os_str().is_empty() && exclude_top.iter().any(|x| name == *x) {
            continue;
        }
        let (s, d, r) = (entry.path(), dst.join(&name), rel.join(&name));
        let ft = entry.file_type()?;
        if matches!(fs::symlink_metadata(&d), Ok(metadata) if metadata.is_symlink()) {
            if r.starts_with("data") {
                continue; // preserve an existing link to user content
            }
            bail!("Cannot overwrite the symbolic link at {}", d.display());
        }
        if ft.is_dir() {
            copy_tree(&s, &d, &r, exclude_top)?;
        } else if ft.is_file() {
            if r.starts_with("data") && d.exists() {
                continue; // never clobber user content
            }
            fs::copy(&s, &d).with_context(|| format!("copying {}", s.display()))?;
        }
    }
    Ok(())
}

/// DokuWiki ships data/deleted.files: paths removed from the project in past releases.
/// Remove them (as DokuWiki's own upgrade instructions say), never touching data/ or conf/.
fn apply_deleted_list(release: &Path, wiki: &Path) -> Result<()> {
    let txt = match fs::read_to_string(release.join("data").join("deleted.files")) {
        Ok(txt) => txt,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err.into()),
    };
    let root = wiki.canonicalize()?;
    for line in txt.lines() {
        let path = Path::new(line.trim());
        if path.as_os_str().is_empty()
            || line.trim_start().starts_with('#')
            || path.components().any(|part| !matches!(part, std::path::Component::Normal(_)))
            || path.starts_with("data")
            || path.starts_with("conf")
        {
            continue;
        }
        let target = root.join(path);
        let expected_parent = target.parent().unwrap_or(&root);
        let parent = match expected_parent.canonicalize() {
            Ok(parent) => parent,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err.into()),
        };
        if parent != expected_parent {
            bail!("Cannot remove {} through a symbolic link", path.display());
        }
        match fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(&target)?,
            Ok(_) => fs::remove_file(&target)?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- updates

fn installed_version(wiki: &Path) -> String {
    fs::read_to_string(wiki.join("VERSION")).unwrap_or_default().trim().to_string()
}

/// `2026-07-14c "Mort"` -> `2026-07-14c`
fn version_key(v: &str) -> String {
    v.split_whitespace().next().unwrap_or("").to_string()
}

fn valid_version(v: &str) -> bool {
    let b = v.as_bytes();
    (b.len() == 10 || (b.len() == 11 && b[10].is_ascii_lowercase()))
        && b[..10]
            .iter()
            .enumerate()
            .all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() })
}

fn pre_update_backup_prefix(installed: &str) -> String {
    let key = version_key(installed);
    if valid_version(&key) {
        format!("pre-update-{key}")
    } else {
        "pre-update-unknown".to_owned()
    }
}

/// DokuWiki versions are date-based (YYYY-MM-DD + optional hotfix letter), so string order is release order.
fn is_newer(remote: &str, local: &str) -> bool {
    let (r, l) = (version_key(remote), version_key(local));
    valid_version(&r) && (!valid_version(&l) || r > l)
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn auto_check_enabled(l: &Layout) -> bool {
    !l.support.join("update-auto-off").exists()
}

fn check_due(l: &Layout) -> bool {
    fs::read_to_string(l.support.join("update-last-check"))
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|t| now_secs().saturating_sub(t) >= CHECK_INTERVAL_SECS)
        .unwrap_or(true)
}

fn curl_text(url: &str) -> Result<String> {
    let o = Command::new("/usr/bin/curl").args(["-q", "--proto", "=https", "--proto-redir", "=https", "--tlsv1.2", "-fsSL", "--max-time", "10", url]).output()?;
    if !o.status.success() {
        bail!("curl failed ({})", o.status);
    }
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn curl_file(url: &str, out: &Path) -> Result<()> {
    let st = Command::new("/usr/bin/curl")
        .args(["-q", "--proto", "=https", "--proto-redir", "=https", "--tlsv1.2", "-fL", "--silent", "--show-error", "--retry", "2", "--max-time", "600", "-o"])
        .arg(out)
        .arg(url)
        .status()?;
    if !st.success() {
        bail!("download failed ({st})");
    }
    Ok(())
}

enum Choice {
    Update,
    Skip,
    Later,
}

/// Result of one update check.
enum Outcome {
    UpToDate(String),
    Unreachable,
    Offered, // a dialog was shown (or the version was skipped); nothing more to report
    Started, // user confirmed; an update is being applied
}

fn ask_update(what: &str, current: &str, new: &str, note: &str) -> Choice {
    let msg = format!("{what} {new} is available (you have {current}).\n\n{note}");
    match choose(&msg, &["Skip This Version", "Update", "Later"], "Later").as_deref() {
        Some("Update") => Choice::Update,
        Some("Skip This Version") => Choice::Skip,
        _ => Choice::Later,
    }
}

fn is_skipped(l: &Layout, file: &str, version: &str) -> bool {
    let root = if file == "update-skipped" { &l.profile_root } else { &l.support };
    fs::read_to_string(root.join(file)).map(|s| s.trim() == version).unwrap_or(false)
}

/// Runs on a background thread. `manual` = user chose "Check for Updates…" (always reports a result);
/// automatic checks are silent unless an update is found. One update is applied at a time.
fn check_all(l: &Layout, proxy: &EventLoopProxy<UserEvent>, manual: bool) {
    let _ = fs::write(l.support.join("update-last-check"), now_secs().to_string());
    let a = check_dokuwiki(l, proxy, manual);
    if matches!(a, Outcome::Started) {
        return; // PHP gets checked next time, so the two updates never overlap
    }
    let b = check_php(l, proxy, manual);
    if !manual {
        return;
    }
    match (a, b) {
        (Outcome::UpToDate(x), Outcome::UpToDate(y)) => info(&format!("{x} and {y} are up to date.")),
        (Outcome::Unreachable, Outcome::Unreachable)
        | (Outcome::Unreachable, Outcome::UpToDate(_))
        | (Outcome::UpToDate(_), Outcome::Unreachable) => info("Couldn't check for updates. Are you online?"),
        _ => {}
    }
}

fn check_dokuwiki(l: &Layout, proxy: &EventLoopProxy<UserEvent>, manual: bool) -> Outcome {
    let installed = installed_version(&l.wiki);
    let remote = match curl_text(VERSION_URL) {
        Ok(v) if valid_version(&version_key(&v)) => v,
        _ => return Outcome::Unreachable,
    };
    if !is_newer(&remote, &installed) {
        return Outcome::UpToDate(format!("DokuWiki {}", version_key(&installed)));
    }
    let rk = version_key(&remote);
    if !manual && is_skipped(l, "update-skipped", &rk) {
        return Outcome::Offered;
    }
    let note = "Updating first makes a backup of your wiki. Your pages, media and settings are kept.";
    match ask_update("DokuWiki", &installed, &remote, note) {
        Choice::Later => return Outcome::Offered,
        Choice::Skip => {
            let _ = fs::write(l.profile_root.join("update-skipped"), &rk);
            return Outcome::Offered;
        }
        Choice::Update => {}
    }
    match prepare_update(l, &rk) {
        Ok(staging) => {
            let update_dir = staging.parent().map(Path::to_path_buf);
            if proxy.send_event(UserEvent::ApplyUpdate { profile_id: l.profile_id.clone(), staging, version: rk }).is_err() {
                if let Some(update_dir) = update_dir {
                    discard_update_path(&update_dir);
                }
            }
            Outcome::Started
        }
        Err(e) => {
            alert(&format!("The update was not applied. Nothing was changed.\n\n{e:#}"));
            Outcome::Offered
        }
    }
}

/// Newest `php-X.Y.Z` release tag in the feed text for the given major.minor line.
fn latest_php_in_line(listing: &str, major: u32, minor: u32) -> Option<String> {
    let mut best: Option<(u32, u32, u32)> = None;
    for (i, _) in listing.match_indices("php-") {
        let raw: String = listing[i + 4..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        let seg = raw.trim_end_matches('.');
        if seg.split('.').count() != 3 {
            continue;
        }
        if let Some(v) = parse_ver(seg) {
            if v.0 == major && v.1 == minor && best.is_none_or(|b| v > b) {
                best = Some(v);
            }
        }
    }
    best.map(|(a, b, c)| format!("{a}.{b}.{c}"))
}

fn check_php(l: &Layout, proxy: &EventLoopProxy<UserEvent>, manual: bool) -> Outcome {
    let Some(installed) = php_version(&l.php) else { return Outcome::Offered };
    let Some((maj, min, _)) = parse_ver(&installed) else { return Outcome::Offered };
    let Ok(listing) = curl_text(&php_list_url()) else { return Outcome::Unreachable };
    let Some(latest) = latest_php_in_line(&listing, maj, min) else { return Outcome::Unreachable };
    if parse_ver(&latest) <= parse_ver(&installed) {
        return Outcome::UpToDate(format!("PHP {installed}"));
    }
    if !manual && is_skipped(l, "php-update-skipped", &latest) {
        return Outcome::Offered;
    }
    let note = "This is a bug-fix/security release of the same PHP line. If the new version doesn't work, ArchiveWiki switches back automatically.";
    match ask_update("PHP", &installed, &latest, note) {
        Choice::Later => return Outcome::Offered,
        Choice::Skip => {
            let _ = fs::write(l.support.join("php-update-skipped"), &latest);
            return Outcome::Offered;
        }
        Choice::Update => {}
    }
    match prepare_php_update(l, &latest) {
        Ok(staged) => {
            let download_dir = staged.parent().map(Path::to_path_buf);
            if proxy.send_event(UserEvent::ApplyPhp { staged, version: latest }).is_err() {
                if let Some(download_dir) = download_dir {
                    discard_update_path(&download_dir);
                }
            }
            Outcome::Started
        }
        Err(e) => {
            alert(&format!("The PHP update was not applied. Nothing was changed.\n\n{e:#}"));
            Outcome::Offered
        }
    }
}

fn parse_ver(s: &str) -> Option<(u32, u32, u32)> {
    let mut it = s.split('.');
    let a = it.next()?.parse().ok()?;
    let b = it.next()?.parse().ok()?;
    let c = it.next()?.split(|ch: char| !ch.is_ascii_digit()).next()?.parse().ok()?;
    Some((a, b, c))
}

fn php_version(bin: &Path) -> Option<String> {
    let o = Command::new(bin).args(["-n", "-r", "echo PHP_VERSION;"]).output().ok()?;
    if !o.status.success() {
        return None;
    }
    let v = String::from_utf8_lossy(&o.stdout).trim().to_string();
    parse_ver(&v).map(|_| v)
}

fn php_modules(bin: &Path) -> Option<Vec<String>> {
    let o = Command::new(bin).args(["-n", "-m"]).output().ok()?;
    if !o.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(|l| l.trim().to_lowercase())
            .filter(|l| !l.is_empty() && !l.starts_with('['))
            .collect(),
    )
}

/// Download + unpack + verify a new PHP build. Touches nothing in the live install.
fn prepare_php_update(l: &Layout, new_ver: &str) -> Result<PathBuf> {
    fs::create_dir_all(&l.php_updates)?;
    let stage = l.php_updates.join(random_token());
    fs::create_dir(&stage)?;
    let result = stage_php_update(l, new_ver, &stage);
    if result.is_err() {
        discard_update_path(&stage);
    }
    result
}

fn stage_php_update(l: &Layout, new_ver: &str, stage: &Path) -> Result<PathBuf> {
    let tgz = stage.join("php.tgz");
    curl_file(&php_download_url(new_ver), &tgz)?;
    let digest = match std::env::var("ARCHIVEWIKI_PHP_SHA256") {
        Ok(expected) => expected,
        Err(_) => release_asset_sha256(
            PHP_REPO,
            &format!("php-{new_ver}"),
            &format!("php-{new_ver}-cli-macos-aarch64.tar.gz"),
        )?,
    };
    snapshot::verify_sha256(&tgz, &digest)
        .context("the downloaded PHP package failed integrity verification")?;
    let st = Command::new("/usr/bin/tar").arg("-xzf").arg(&tgz).arg("-C").arg(stage).arg("php").status()?;
    let bin = stage.join("php");
    if !st.success() || !bin.exists() {
        bail!("The download did not contain a php binary.");
    }
    let _ = fs::remove_file(&tgz);
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755))?;
    let _ = Command::new("/usr/bin/xattr").arg("-c").arg(&bin).status();
    let _ = Command::new("/usr/bin/codesign").args(["--force", "--sign", "-"]).arg(&bin).status();
    let got = php_version(&bin).ok_or_else(|| anyhow!("The new PHP build won't run on this Mac."))?;
    if got != new_ver {
        bail!("Expected PHP {new_ver} but the download reports {got}.");
    }
    let current = php_modules(&l.php).unwrap_or_default();
    let new_mods = php_modules(&bin).ok_or_else(|| anyhow!("Could not read the new PHP's extensions."))?;
    let missing: Vec<&String> = current.iter().filter(|m| !new_mods.contains(m)).collect();
    if !missing.is_empty() {
        bail!(
            "The new build lacks extensions you currently have: {}",
            missing.iter().map(|m| m.as_str()).collect::<Vec<_>>().join(", ")
        );
    }
    Ok(bin)
}

const PHP_UPDATE_PENDING: &str = "php-update-pending";

fn runtime_file_matches(path: &Path, digest: &str) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
        && snapshot::sha256_file(path).is_ok_and(|actual| actual == digest)
}

fn commit_php_update(runtime: &Path) -> Result<()> {
    match fs::remove_file(runtime.join(PHP_UPDATE_PENDING)) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("committing the PHP update"),
    }
    fs::File::open(runtime)?.sync_all()?;
    Ok(())
}

fn rollback_php_update(runtime: &Path, previous_digest: &str) -> Result<()> {
    let live = runtime.join("php");
    let previous = runtime.join("php.prev");
    if !runtime_file_matches(&live, previous_digest) {
        if !runtime_file_matches(&previous, previous_digest) {
            bail!("The previous PHP runtime could not be identified safely. Both runtime files were preserved.");
        }
        fs::rename(&previous, &live).context("putting back the verified previous PHP runtime")?;
        fs::File::open(runtime)?.sync_all()?;
    }
    commit_php_update(runtime)
}

/// If interrupted at any point before the health check commits, resume with
/// the exact previous runtime, not a potentially untested or older bundle.
fn recover_php_update(runtime: &Path) -> Result<()> {
    let marker = runtime.join(PHP_UPDATE_PENDING);
    match fs::symlink_metadata(&marker) {
        Ok(metadata) if metadata.is_file() && metadata.len() <= 65 => {
            let digest = fs::read_to_string(&marker)?;
            let digest = digest.trim();
            if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                bail!("The interrupted PHP update marker is invalid. Runtime files were preserved.");
            }
            rollback_php_update(runtime, &digest.to_ascii_lowercase())?;
        }
        Ok(_) => bail!("The interrupted PHP update marker is invalid. Runtime files were preserved."),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // Also recover the pre-marker format used by older versions if an
            // interruption left only its verified previous runtime available.
            let live = runtime.join("php");
            let previous = runtime.join("php.prev");
            if !live.try_exists()?
                && fs::symlink_metadata(&previous).is_ok_and(|metadata| metadata.is_file())
                && php_version(&previous).is_some()
            {
                fs::rename(&previous, &live)?;
                fs::File::open(runtime)?.sync_all()?;
            }
        }
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

/// Main thread, server stopped. Record the old digest before changing either
/// file; the marker survives a crash between replacement and health check.
fn swap_php(l: &Layout, staged: &Path) -> Result<String> {
    let previous = l.runtime.join("php.prev");
    let marker = l.runtime.join(PHP_UPDATE_PENDING);
    if marker.try_exists()? {
        bail!("An earlier PHP update is still pending recovery.");
    }
    let digest = snapshot::sha256_file(&l.php)?;
    let temp = l.runtime.join(format!(".php-pending-{}", random_token()));
    let result = (|| -> Result<()> {
        use std::io::Write;
        let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp)?;
        file.write_all(digest.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temp, &marker)?;
        fs::File::open(&l.runtime)?.sync_all()?;
        match fs::remove_file(&previous) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        fs::rename(&l.php, &previous).context("setting aside the current PHP")?;
        fs::File::open(&l.runtime)?.sync_all()?;
        fs::rename(staged, &l.php).context("installing the verified PHP candidate")?;
        fs::File::open(&l.runtime)?.sync_all()?;
        Ok(())
    })();
    let _ = fs::remove_file(&temp);
    result?;
    Ok(digest)
}

fn apply_php_runtime_update(l: &Layout, staged: &Path, port: u16) -> Result<(Server, Result<()>)> {
    let previous = match swap_php(l, staged) {
        Ok(digest) => digest,
        Err(error) => {
            recover_php_update(&l.runtime).context("could not recover the previous PHP runtime")?;
            let server = start_checked(l, port).context("could not restart the previous PHP runtime")?;
            return Ok((server, Err(error)));
        }
    };
    match start_checked(l, port).and_then(|server| {
        commit_php_update(&l.runtime)?;
        Ok(server)
    }) {
        Ok(server) => Ok((server, Ok(()))),
        Err(error) => {
            rollback_php_update(&l.runtime, &previous)
                .with_context(|| format!("The PHP update failed ({error:#}) and rollback could not complete"))?;
            let server = start_checked(l, port).context("the prior PHP was restored but could not restart")?;
            Ok((server, Err(error)))
        }
    }
}

fn healthy(port: u16, token: &str) -> bool {
    Command::new("/usr/bin/curl")
        .args(["-q", "-sS", "--noproxy", "*", "-o", "/dev/null", "-m", "15", "-w", "%{http_code}", "-H"])
        .arg(format!("Cookie: aw_session={token}"))
        .arg(format!("http://127.0.0.1:{port}/doku.php"))
        .output()
        .map(|result| result.status.success() && result.stdout.first() == Some(&b'2'))
        .unwrap_or(false)
}

fn start_ready(l: &Layout, port: u16) -> Result<Server> {
    let mut server = Server::start(l, port)?;
    wait_ready(port, &mut server.child)?;
    Ok(server)
}

/// Start PHP and confirm DokuWiki actually answers. On failure the half-started server is stopped (Drop).
fn start_checked(l: &Layout, port: u16) -> Result<Server> {
    let s = start_ready(l, port)?;
    if !healthy(port, &l.token) {
        bail!("The wiki did not respond after the restart.");
    }
    Ok(s)
}

/// Each download owns its staging directory, including while its event waits to be applied.
fn prepare_update(l: &Layout, version: &str) -> Result<PathBuf> {
    let download_dir = l.updates.join(random_token());
    fs::create_dir_all(&l.updates)?;
    fs::create_dir(&download_dir)?;
    let archive = download_dir.join("dokuwiki.tgz");
    let result = (|| {
        let tag = format!("release-{version}");
        let asset_name = format!("dokuwiki-{version}.tgz");
        let digest = match std::env::var("ARCHIVEWIKI_DOKUWIKI_SHA256") {
            Ok(expected) => expected,
            Err(_) => release_asset_sha256("dokuwiki/dokuwiki", &tag, &asset_name)?,
        };
        let url = format!("https://github.com/dokuwiki/dokuwiki/releases/download/{tag}/{asset_name}");
        curl_file(&url, &archive)?;
        snapshot::verify_sha256(&archive, &digest)
            .context("the downloaded DokuWiki package failed integrity verification")?;
        let staging = download_dir.join("staging");
        fs::create_dir_all(&staging)?;
        let st = Command::new("/usr/bin/tar")
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(&staging)
            .arg("--strip-components=1")
            .status()?;
        if !st.success() || !staging.join("doku.php").exists() {
            bail!("The download could not be unpacked or doesn't look like DokuWiki.");
        }
        let got = fs::read_to_string(staging.join("VERSION")).unwrap_or_default();
        if version_key(&got) != version {
            bail!(
                "The archive reports DokuWiki {} but release metadata advertised {version}.",
                version_key(&got)
            );
        }
        fs::remove_file(&archive)?;
        Ok(staging)
    })();
    if result.is_err() {
        discard_update_path(&download_dir);
    }
    result
}

const PENDING_WIKI_UPDATE: &str = ".archivewiki-update-pending";

fn discard_update_path(path: &Path) {
    if let Err(err) = fs::remove_dir_all(path) {
        if err.kind() != std::io::ErrorKind::NotFound {
            eprintln!("Could not remove the update folder {}: {err}", path.display());
        }
    }
}

/// macOS exchanges sibling directories atomically or leaves both in place.
fn exchange_wiki_trees(wiki: &Path, candidate: &Path) -> Result<()> {
    let parent = wiki.parent().context("The wiki has no parent directory")?;
    if candidate.parent() != Some(parent) {
        bail!("Wiki update folders must be siblings.");
    }
    let wiki = CString::new(wiki.as_os_str().as_bytes())?;
    let candidate = CString::new(candidate.as_os_str().as_bytes())?;
    let result = unsafe {
        libc::renameatx_np(
            libc::AT_FDCWD,
            wiki.as_ptr(),
            libc::AT_FDCWD,
            candidate.as_ptr(),
            libc::RENAME_SWAP,
        )
    };
    if result != 0 {
        return Err(std::io::Error::last_os_error()).context("could not exchange the current and staged wiki");
    }
    // Once the names have changed, keep both trees until the directory entry
    // update is durable. A synchronization error must not remove the old tree.
    fs::File::open(parent)?.sync_all().context("synchronizing the wiki update exchange")
}

fn recover_wiki_update(wiki: &Path, candidate: &Path) -> Result<()> {
    if wiki.join(PENDING_WIKI_UPDATE).try_exists()? {
        exchange_wiki_trees(wiki, candidate).with_context(|| {
            format!("Could not restore the previous wiki from {}", candidate.display())
        })?;
    }
    Ok(())
}

fn stage_wiki_update(wiki: &Path, candidate: &Path, release: &Path) -> Result<()> {
    match fs::remove_dir_all(candidate) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(err).context("could not clear the previous update's staging folder"),
    }
    // Preserve the original tree's permissions, extended attributes, and untouched links.
    let status = Command::new("/usr/bin/ditto").arg(wiki).arg(candidate).status()?;
    if !status.success() {
        bail!("Could not stage a copy of the current wiki (ditto exited with {status})");
    }
    copy_tree(release, candidate, Path::new(""), &[])?;
    apply_deleted_list(release, candidate)?;
    if !candidate.join("doku.php").is_file()
        || installed_version(candidate) != installed_version(release)
    {
        bail!("The staged DokuWiki release is incomplete");
    }
    if candidate.join("conf/local.php").is_file() {
        match fs::remove_file(candidate.join("install.php")) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err).context("could not remove the staged installer"),
        }
    }
    Ok(())
}

fn activate_wiki_update<T>(wiki: &Path, candidate: &Path, verify: impl FnOnce() -> Result<T>) -> Result<T> {
    // The marker travels with the candidate. Until verification commits the update, launch can swap back.
    let marker = candidate.join(PENDING_WIKI_UPDATE);
    fs::OpenOptions::new().write(true).create_new(true).open(marker)?.sync_all()?;
    fs::File::open(candidate)?.sync_all()?;
    exchange_wiki_trees(wiki, candidate)?;
    let result = verify().and_then(|running| {
        fs::remove_file(wiki.join(PENDING_WIKI_UPDATE)).context("could not commit the verified update")?;
        fs::File::open(wiki)?.sync_all().context("synchronizing the verified update")?;
        Ok(running)
    });
    if let Err(err) = &result {
        // The previous tree is still the candidate even if removing the
        // commit marker succeeded but synchronizing the directory failed.
        if let Err(recovery) = exchange_wiki_trees(wiki, candidate) {
            bail!("{err:#}\n\n{recovery:#}");
        }
    }
    result
}

/// An app installation may ship a newer engine than any existing wiki. Use
/// the same staged swap as an in-app update, including a verified safety backup.
fn start_synced_wiki(l: &Layout, port: u16) -> Result<Server> {
    if bundled_wiki_update_required(&l.bundle_wiki, &l.wiki) {
        let installed = installed_version(&l.wiki);
        let prefix = pre_update_backup_prefix(&installed);
        preservation::prepare_request_lock(&l.profile_root.join("preservation.lock"))?;
        backup(l, &prefix).context("Could not save a verified safety backup before upgrading the bundled DokuWiki engine. Your existing wiki was not changed.")?;
        stage_wiki_update(&l.wiki, &l.update_candidate, &l.bundle_wiki)
            .context("Could not stage the bundled DokuWiki update. Your existing wiki was not changed.")?;
        let mut staged = l.clone();
        staged.wiki = l.update_candidate.clone();
        sync_wiki(&staged.bundle_wiki, &staged.wiki)?;
        install_plugins(&staged);
        // A configured wiki must answer an authenticated request before the
        // previous tree is discarded. An unfinished setup keeps install.php.
        let configured = staged.wiki.join("conf/local.php").is_file();
        let checked = activate_wiki_update(&l.wiki, &l.update_candidate, || {
            if configured {
                start_checked(l, port)
            } else {
                start_ready(l, port)
            }
        }).context("Could not complete the bundled DokuWiki update. ArchiveWiki preserved the previous wiki and a verified safety backup; try opening again after checking the problem.")?;
        discard_update_path(&l.update_candidate);
        Ok(checked)
    } else {
        sync_wiki(&l.bundle_wiki, &l.wiki)?;
        install_plugins(l);
        start_ready(l, port)
    }
}

/// A recoverable update error leaves the old wiki running. An outer error means recovery or restart failed.
fn apply_update(l: &Layout, release: &Path, version: &str, port: u16, server: &mut Server) -> Result<Result<()>> {
    let _guard = WIKI_IO_LOCK.lock().map_err(|_| anyhow!("Wiki file operation lock is poisoned"))?;
    let installed = installed_version(&l.wiki);
    if !is_newer(version, &installed) {
        return Ok(Err(anyhow!("DokuWiki {} is already installed.", version_key(&installed))));
    }

    server.stop();
    let result = (|| {
        backup_unlocked(l, &pre_update_backup_prefix(&installed)).context("could not save the pre-update backup")?;
        stage_wiki_update(&l.wiki, &l.update_candidate, release)?;
        activate_wiki_update(&l.wiki, &l.update_candidate, || start_checked(l, port))
    })();
    match result {
        Ok(checked) => {
            *server = checked;
            discard_update_path(&l.update_candidate);
            Ok(Ok(()))
        }
        Err(err) => {
            if l.wiki.join(PENDING_WIKI_UPDATE).try_exists()? {
                return Err(err); // Recovery failed. Keep both trees and leave PHP stopped.
            }
            discard_update_path(&l.update_candidate);
            *server = start_checked(l, port).map_err(|restart| {
                anyhow!("{err:#}\n\nThe previous wiki was preserved, but could not be restarted: {restart:#}")
            })?;
            Ok(Err(err))
        }
    }
}

// ---------------------------------------------------------------- PHP server

#[derive(Debug)]
struct Server {
    child: Child,
    pidfile: PathBuf,
}

impl Server {
    fn start(l: &Layout, port: u16) -> Result<Self> {
        let preservation_lock = l.profile_root.join("preservation.lock");
        preservation::prepare_request_lock(&preservation_lock)?;
        if fs::metadata(&l.log).map(|m| m.len() > 5_000_000).unwrap_or(false) {
            let _ = fs::remove_file(&l.log);
        }
        let log = fs::OpenOptions::new().create(true).append(true).open(&l.log)?;
        let mut command = Command::new(&l.php);
        command.args([
            "-n",
            "-d", "memory_limit=512M",
            "-d", "upload_max_filesize=128M",
            "-d", "post_max_size=128M",
            "-d", "max_execution_time=120",
            "-d", "display_errors=0",
            "-d", "log_errors=1",
        ])
            .arg("-d")
            .arg(format!("date.timezone={}", detect_tz()));
        if let Some(preload) = &l.session_preload {
            command.arg("-d").arg(format!("auto_prepend_file={}", preload.display()));
        }
        let child = command
            .arg("-S")
            .arg(format!("127.0.0.1:{port}"))
            .arg("-t")
            .arg(&l.wiki)
            .arg(&l.router)
            .env("ARCHIVEWIKI_TOKEN", &l.token)
            .env("ARCHIVEWIKI_BACKUP_LOCK", &preservation_lock)
            .env("PHP_CLI_SERVER_WORKERS", "4") // DokuWiki fires parallel css/js/fetch requests
            .current_dir(&l.wiki)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log.try_clone()?))
            .stderr(Stdio::from(log))
            .process_group(0) // own group so workers die with the master
            .spawn()
            .context("failed to launch bundled PHP")?;
        let server = Self { child, pidfile: l.pidfile.clone() };
        fs::write(&server.pidfile, server.child.id().to_string())?;
        Ok(server)
    }

    fn stop(&mut self) {
        if self.child.try_wait().ok().flatten().is_some() {
            return; // already stopped; pidfile may belong to a restarted server
        }
        let pgid = self.child.id() as i32;
        unsafe { libc::kill(-pgid, libc::SIGTERM) };
        for _ in 0..20 {
            if self.child.try_wait().ok().flatten().is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if self.child.try_wait().ok().flatten().is_none() {
            unsafe { libc::kill(-pgid, libc::SIGKILL) };
            let _ = self.child.wait();
        }
        let _ = fs::remove_file(&self.pidfile);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

/// A stale numeric PID can have been reused by an unrelated process. Only
/// signal an actual process-group leader executing our managed PHP binary.
fn stale_runtime_process(pid: i32, expected: &Path) -> bool {
    if pid <= 1 || unsafe { libc::getpgid(pid) } != pid {
        return false;
    }
    let mut bytes = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer is writable for its entire supplied length.
    let length = unsafe {
        libc::proc_pidpath(pid, bytes.as_mut_ptr().cast(), bytes.len() as u32)
    };
    if length <= 0 {
        return false;
    }
    let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
    let actual = Path::new(std::ffi::OsStr::from_bytes(&bytes[..end]));
    matches!((actual.canonicalize(), expected.canonicalize()), (Ok(actual), Ok(expected)) if actual == expected)
}

/// If a previous run was force-quit, its PHP may still hold the port.
/// Never terminate another application merely because its name includes "php".
fn kill_stale(pidfile: &Path, expected: &Path) -> Result<()> {
    let Ok(text) = fs::read_to_string(pidfile) else { return Ok(()) };
    if let Ok(pid) = text.trim().parse::<i32>() {
        if stale_runtime_process(pid, expected) {
            unsafe { libc::kill(-pid, libc::SIGTERM) };
            for _ in 0..20 {
                if unsafe { libc::kill(-pid, 0) } == -1 {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
            if unsafe { libc::kill(-pid, 0) } == 0 {
                bail!("The previous ArchiveWiki PHP server is still shutting down. Wait a moment and open ArchiveWiki again.");
            }
        }
    }
    match fs::remove_file(pidfile) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context("removing the old ArchiveWiki server marker"),
    }
}

fn pick_port() -> u16 {
    if TcpListener::bind(("127.0.0.1", PREFERRED_PORT)).is_ok() {
        return PREFERRED_PORT;
    }
    TcpListener::bind(("127.0.0.1", 0))
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .unwrap_or(PREFERRED_PORT)
}

fn wait_ready(port: u16, child: &mut Child) -> Result<()> {
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(15) {
        if let Some(st) = child.try_wait()? {
            bail!("PHP exited early ({st}). See php-server.log in Application Support.");
        }
        if TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    bail!("PHP server did not start within 15 seconds.")
}

fn detect_tz() -> String {
    fs::read_link("/etc/localtime")
        .ok()
        .and_then(|p| p.to_string_lossy().split("zoneinfo/").nth(1).map(String::from))
        .unwrap_or_else(|| "UTC".into())
}

// ---------------------------------------------------------------- helpers

fn open_external(url: &str) {
    if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") {
        let _ = Command::new("open").arg(url).spawn();
    }
}

fn app_path<'a>(origin: &str, url: &'a str) -> Option<&'a str> {
    url.strip_prefix(origin)
        .filter(|rest| rest.is_empty() || rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#'))
}

fn is_wiki_document(origin: &str, url: &str) -> bool {
    app_path(origin, url).is_some_and(|path| path.split(['?', '#']).next() == Some("/doku.php"))
}

fn file_activity_request(body: &str) -> Option<UserEvent> {
    let action = body.strip_prefix("file-activity:")?;
    if action == "ready" {
        return Some(UserEvent::FileActivityRefresh(String::new()));
    }
    let (action, id) = action.split_once(':')?;
    if id.is_empty() || id.len() > 20 || !id.bytes().all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    match action {
        "dismiss" => Some(UserEvent::FileActivityDismiss(id.to_owned())),
        "reveal" => Some(UserEvent::FileActivityReveal(id.to_owned())),
        _ => None,
    }
}

fn refresh_file_activity(webview: &WebView, activity: &FileActivities, announcement: &str, restoring: &AtomicBool) {
    let _ = webview.evaluate_script(&activity.render_script(announcement, restoring.load(Ordering::SeqCst)));
}

fn leaves_editor(event: &UserEvent) -> bool {
    match event {
        UserEvent::CloseWindow | UserEvent::QuitApp | UserEvent::QuickNote | UserEvent::TodayJournal => true,
        UserEvent::ApplyUpdate { .. } | UserEvent::ApplyPhp { .. } | UserEvent::RestoreBackup { .. }
        | UserEvent::WikiCreated(Ok(_)) | UserEvent::StartupWikiCreated(Ok(_)) => true,
        UserEvent::StartupAction(action) => action == "menu" || action == "quit",
        UserEvent::Menu(event) => matches!(event.id.0.as_str(),
            "quit" | "startupmenu" | "home" | "back" | "forward" | "reload" |
            "switchwiki"),
        _ => false,
    }
}

fn cancel_prepared_navigation(event: &UserEvent, reason: &str) {
    let details = match event {
        UserEvent::ApplyUpdate { staging, .. } | UserEvent::ApplyPhp { staged: staging, .. } => {
            if let Some(download_dir) = staging.parent() {
                discard_update_path(download_dir);
            }
            "The update was canceled. Use Check for Updates to try again.".to_owned()
        }
        UserEvent::RestoreBackup { .. } => {
            "The restore was canceled. You can choose the same backup again.".to_owned()
        }
        UserEvent::WikiCreated(Ok(profile)) | UserEvent::StartupWikiCreated(Ok(profile)) => format!(
            "\"{}\" is ready. Open it later from File → Manage Wikis → Switch Wiki.", profile.name
        ),
        _ => return,
    };
    let message = format!("{reason}\n\n{details}");
    thread::spawn(move || info(&message));
}

fn unique_path(p: PathBuf) -> PathBuf {
    if !p.exists() {
        return p;
    }
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| e.to_string_lossy().into_owned());
    for i in 1..1000 {
        let name = match &ext {
            Some(e) => format!("{stem} ({i}).{e}"),
            None => format!("{stem} ({i})"),
        };
        let c = p.with_file_name(name);
        if !c.exists() {
            return c;
        }
    }
    p
}

fn backup_root() -> Result<PathBuf> {
    Ok(dirs::document_dir().ok_or_else(|| anyhow!("Cannot locate ~/Documents"))?.join("ArchiveWiki Backups"))
}

fn profile_folder_name_for(name: &str, id: &str) -> String {
    format!("{name} [{id}]")
}

fn profile_folder_name(l: &Layout) -> String {
    profile_folder_name_for(&l.profile_name, &l.profile_id)
}

fn backup_dir(l: &Layout) -> Result<PathBuf> {
    let root = backup_root()?;
    if l.profile_id == DEFAULT_WIKI_ID {
        Ok(root)
    } else {
        Ok(root.join(profile_folder_name(l)))
    }
}

fn backup(l: &Layout, prefix: &str) -> Result<PathBuf> {
    let _guard = WIKI_IO_LOCK.lock().map_err(|_| anyhow!("Wiki file operation lock is poisoned"))?;
    backup_unlocked(l, prefix)
}

fn preservation_metadata(l: &Layout, kind: &str, count: usize) -> String {
    let php = php_version(&l.php).unwrap_or_else(|| "unknown".into());
    format!(
        "ArchiveWiki {kind}\nFormat: ArchiveWiki preservation ZIP 2\nCreated: {}\nApp: ArchiveWiki {}\nDokuWiki: {}\nPHP: {}\nFiles: {count}\n\n\
         Contents: wiki data and configuration (including saved revisions, media, and recoverable drafts).\n\
         Regenerable cache files, temporary files and locks are excluded.\n\
         Custom plugin and template code is not included.\n\
         Verify without ArchiveWiki: unzip into a new folder and run shasum -a 256 -c MANIFEST.sha256.\n\
         Keep the companion ZIP .sha256 file separately for independent integrity checking.\n",
        stamp("+%Y-%m-%d %H:%M:%S %z"), env!("CARGO_PKG_VERSION"), installed_version(&l.wiki), php
    )
}

fn record_backup_result(l: &Layout, result: &Result<PathBuf>) {
    let state = match result {
        Ok(path) => serde_json::json!({
            "completed_at": stamp("+%Y-%m-%d %H:%M:%S %z"),
            "filename": filename(path),
            "success": true
        }),
        Err(_) => serde_json::json!({
            "completed_at": stamp("+%Y-%m-%d %H:%M:%S %z"),
            "success": false
        }),
    };
    // This is a convenience status record, not the backup itself.
    if state["success"] == true {
        let _ = fs::write(l.profile_root.join("last-verified-backup.json"), state.to_string());
    }
    let _ = fs::write(l.profile_root.join("last-backup-attempt.json"), state.to_string());
}

fn backup_unlocked(l: &Layout, prefix: &str) -> Result<PathBuf> {
    let result = (|| -> Result<PathBuf> {
        let dir = backup_dir(l)?;
        let requested = dir.join(format!("{prefix}-{}.zip", stamp("+%Y%m%d-%H%M%S")));
        let metadata = |count| preservation_metadata(l, "backup", count);
        let (path, _) = preservation::create_archive_with_lock(
            &l.wiki, &requested, Some(&metadata), &l.profile_root.join("preservation.lock")
        ).context("could not create and verify the backup")?;
        Ok(path)
    })();
    record_backup_result(l, &result);
    result
}

fn backup_status_text(l: &Layout) -> Result<String> {
    let dir = backup_dir(l)?;
    let count = match fs::read_dir(&dir) {
        Ok(entries) => entries.filter_map(|entry| entry.ok()).filter(|entry| {
            entry.file_type().is_ok_and(|kind| kind.is_file())
                && entry.path().extension().is_some_and(|ext| ext == "zip")
        }).count(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error).context("checking the backup folder"),
    };
    let read_status = |name: &str| fs::read_to_string(l.profile_root.join(name)).ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
    let auto = if !auto_backup_enabled(l) {
        "Off. Use Back Up Now anytime."
    } else if auto_backup_due(l) {
        "On. A daily backup is due; leave ArchiveWiki open."
    } else {
        "On. The daily backup is not due yet."
    };
    let mut report = format!("Backup status for “{}”\n\nSaved backup ZIPs: {count}\nAutomatic backups: {auto}\n", l.profile_name);
    if let Some(state) = read_status("last-verified-backup.json") {
        let name = state["filename"].as_str().unwrap_or_default();
        let when = state["completed_at"].as_str().unwrap_or_default();
        if !name.is_empty() && Path::new(name).file_name().is_some_and(|file| file == name) && dir.join(name).is_file() {
            report.push_str(&format!("\nLast successfully created and verified backup:\n{name}\n{when}\n"));
            if !dir.join(format!("{name}.sha256")).is_file() {
                report.push_str("The companion checksum is missing. Locate it or make a fresh backup.\n");
            } else {
                report.push_str("Use Verify Backup… to check that this stored copy still matches its checksum.\n");
            }
        } else {
            report.push_str("\nThe last recorded verified backup is no longer in this folder. Create a fresh backup.\n");
        }
    } else {
        report.push_str("\nNo verified backup is recorded by this version yet. Use Back Up Now to create one.\n");
    }
    if let Some(state) = read_status("last-backup-attempt.json") {
        if state["success"] == false {
            report.push_str("\nThe most recent backup attempt did not succeed. Your existing backups were kept. Try Back Up Now again after finishing edits.\n");
        }
    }
    report.push_str("\nBackups on this Mac do not protect against loss of the Mac. Copy backup ZIPs and their checksum files to an encrypted separate drive or other trusted backup location. Use Verify Backup… regularly.");
    Ok(report)
}

fn backup_status_flow(l: &Layout) {
    match backup_status_text(l) {
        Ok(report) => {
            if choose(&report, &["Show Backup Folder", "Done"], "Done").as_deref() == Some("Show Backup Folder") {
                match backup_dir(l) {
                    Ok(dir) if dir.is_dir() => {
                        if !Command::new("open").arg(&dir).status().is_ok_and(|status| status.success()) {
                            info(&format!("Find your backups at\n\n{}", dir.display()));
                        }
                    }
                    _ => info("The backup folder doesn't exist yet. Use Back Up Now to create your first backup."),
                }
            }
        }
        Err(error) => alert(&format!("Backup status could not be checked.\n\n{error:#}")),
    }
}

fn auto_backup_enabled(l: &Layout) -> bool {
    !l.profile_root.join("backup-auto-off").exists()
}

fn auto_backup_due(l: &Layout) -> bool {
    fs::read_to_string(l.profile_root.join("last-auto-backup"))
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|t| now_secs().saturating_sub(t) >= AUTO_BACKUP_INTERVAL_SECS)
        .unwrap_or(true)
}

/// Keep only the newest `keep` automatic backups (manual and pre-update/pre-restore backups are never deleted).
fn prune_auto_backups(l: &Layout, keep: usize) {
    let Ok(dir) = backup_dir(l) else { return };
    let Ok(rd) = fs::read_dir(&dir) else { return };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("auto-backup-") && n.ends_with(".zip"))
                .unwrap_or(false)
        })
        .collect();
    files.sort(); // timestamps in the names sort oldest-first
    if files.len() > keep {
        for old in &files[..files.len() - keep] {
            if fs::remove_file(old).is_ok() {
                let mut sidecar = old.as_os_str().to_owned();
                sidecar.push(".sha256");
                let _ = fs::remove_file(PathBuf::from(sidecar));
            }
        }
    }
}

/// Background loop: one automatic backup per day while the app is open (first check 45 s after launch).
fn auto_backup_loop(l: Layout) {
    thread::sleep(Duration::from_secs(45));
    loop {
        if let Ok(profiles) = wiki_profiles(&l.support) {
            for profile in profiles {
                let profile_layout = l.for_profile(&profile);
                // Retention and the new verified backup are one operation, so
                // manual backups, profile renames, and restores cannot race pruning.
                let Ok(_guard) = WIKI_IO_LOCK.lock() else { return };
                if auto_backup_enabled(&profile_layout)
                    && auto_backup_due(&profile_layout)
                    && backup_unlocked(&profile_layout, "auto-backup").is_ok()
                {
                    let _ = fs::write(profile_layout.profile_root.join("last-auto-backup"), now_secs().to_string());
                    prune_auto_backups(&profile_layout, AUTO_BACKUP_KEEP);
                }
            }
        }
        thread::sleep(Duration::from_secs(60 * 60));
    }
}

/// Background thread: let the user pick a backup, validate it, and confirm before replacing files.
fn restore_flow(l: &Layout, progress: impl Fn(String)) -> Result<Option<PathBuf>> {
    let Some(zip) = pick_zip("Choose a backup to restore", Some(backup_dir(l)?))? else { return Ok(None) };
    let name = filename(&zip);
    progress(format!("Checking “{name}” for “{}”…", l.profile_name));
    let entries = inspect_archive(&zip).context("That file can't be restored")?;
    let checksum = snapshot::verify_archive_checksum(&zip)?;
    if checksum == Some(false) {
        bail!("This backup does not match its saved ZIP checksum. Choose another copy.");
    }
    let manifest = entries.iter().any(|entry| entry.name == snapshot::MANIFEST);
    let caution = if !manifest && checksum.is_none() {
        "\n\nThis is an older backup without saved checksums. ArchiveWiki can check whether it unpacks safely, but cannot prove the contents match the original."
    } else { "" };
    let msg = format!(
        "Restore \"{name}\" into \"{}\"?\n\nArchiveWiki will check the archive, save and verify a safety copy of this wiki, then replace its pages, uploaded files, settings, and recoverable drafts. Save or finish any edits you want to preserve before restoring. Only restore backups you trust.{caution}",
        l.profile_name
    );
    let script = format!(
        "button returned of (display dialog \"{}\" with title \"{APP_NAME}\" buttons {{\"Cancel\", \"Restore\"}} default button \"Cancel\" cancel button \"Cancel\" with icon caution)",
        esc(&msg)
    );
    let out = Command::new("osascript").args(["-e", &script]).output().context("could not confirm the restore")?;
    if !out.status.success() {
        let error = String::from_utf8_lossy(&out.stderr);
        if error.trim_end().ends_with("(-128)") {
            return Ok(None);
        }
        bail!("macOS couldn't show the restore confirmation. {}", error.trim());
    }
    Ok((String::from_utf8_lossy(&out.stdout).trim() == "Restore").then_some(zip))
}

/// Freeze the chosen archive and optional sidecar in a private local directory.
fn unpack_verified_archive(zip: &Path, stage: &Path) -> Result<snapshot::ArchiveVerification> {
    let input = archive::stage_archive_input(zip, &std::env::temp_dir())?;
    let staged_zip = input.path();
    let checksum = snapshot::verify_archive_checksum(staged_zip)?;
    if checksum == Some(false) {
        bail!("The ZIP does not match its saved checksum. Choose another copy. No wiki files were replaced.");
    }
    let entries = inspect_archive(staged_zip)?;
    extract_archive(staged_zip, stage, &entries).context("The ZIP couldn't be safely unpacked")?;
    snapshot::verify_staged_archive(stage, checksum)
}

// This marker travels with the replacement data tree. It bridges the gap
// between the durable folder exchange and the subsequent server health check.
const RESTORE_HEALTH_PENDING: &str = ".archivewiki-restore-health-pending";

fn restore_health_marker(wiki: &Path) -> PathBuf {
    wiki.join("data").join(RESTORE_HEALTH_PENDING)
}

fn mark_restore_pending(stage: &Path) -> Result<()> {
    let marker = restore_health_marker(stage);
    fs::OpenOptions::new().write(true).create_new(true).mode(0o600)
        .open(&marker)?.sync_all()?;
    fs::File::open(stage.join("data"))?.sync_all()?;
    Ok(())
}

fn commit_restore_health(wiki: &Path) -> Result<()> {
    fs::remove_file(restore_health_marker(wiki)).context("committing the verified restore")?;
    fs::File::open(wiki.join("data"))?.sync_all()?;
    Ok(())
}

fn rollback_restored_wiki(wiki: &Path, profile_root: &Path) -> Result<()> {
    install_staged_restore(wiki, &profile_root.join("restore-previous"), &profile_root.join("restore-failed"))
        .context("could not restore the previous wiki folders")
}

/// The target wiki is closed. Stage and validate the archive before replacing any files.
fn restore_backup(l: &Layout, zip: &Path, save_current: bool, progress: impl Fn(String)) -> Result<Option<PathBuf>> {
    let _guard = WIKI_IO_LOCK.lock().map_err(|_| anyhow!("Wiki file operation lock is poisoned"))?;
    restore_backup_unlocked(l, zip, save_current, progress)
}

fn restore_backup_unlocked(l: &Layout, zip: &Path, save_current: bool, progress: impl Fn(String)) -> Result<Option<PathBuf>> {
    let stage = l.profile_root.join("restore-stage");
    let result = (|| -> Result<Option<PathBuf>> {
        progress(format!("Unpacking and verifying “{}”…", filename(zip)));
        let verification = unpack_verified_archive(zip, &stage)?;
        if !verification.ok() {
            bail!("The backup did not pass integrity verification. No wiki files were replaced.\n{}", verification.report());
        }
        let _ = fs::remove_file(stage.join(snapshot::MANIFEST));
        let _ = fs::remove_file(stage.join("SNAPSHOT.txt"));
        if restore_health_marker(&stage).try_exists()? {
            bail!("This backup contains a reserved restore marker. No wiki files were replaced.");
        }
        let safety_copy = if save_current {
            progress(format!("Saving a safety copy of “{}”…", l.profile_name));
            let saved = backup_unlocked(l, "pre-restore").context("could not save your current wiki first")?;
            mark_restore_pending(&stage)?;
            Some(saved)
        } else {
            None
        };
        progress(format!("Restoring pages, media, and settings for “{}”…", l.profile_name));
        install_staged_restore(&l.wiki, &stage, &l.profile_root.join("restore-previous"))?;
        let data = l.wiki.join("data");
        for d in ["cache", "tmp", "locks", "log", "index", "meta", "attic", "media", "media_attic", "media_meta", "pages"] {
            let _ = fs::create_dir_all(data.join(d));
        }
        Ok(safety_copy)
    })();
    // A failed transaction may still need both roots in its staging folder
    // to recover on startup. Only discard staging when no journal remains.
    if !l.profile_root.join("restore-previous/.restore-in-progress").try_exists().unwrap_or(true) {
        let _ = fs::remove_dir_all(&stage);
    }
    result
}

fn recover_profile_restore(wiki: &Path, profile_root: &Path) -> Result<()> {
    let previous = profile_root.join("restore-previous");
    let failed = profile_root.join("restore-failed");
    // An interrupted health-check rollback restores both sets of folders. Retry
    // placing the known previous wiki back rather than reopening the failed restore.
    if archive::recover_interrupted_restore(wiki, &failed)? {
        rollback_restored_wiki(wiki, profile_root)
            .context("could not complete the interrupted restore rollback")?;
    }
    archive::recover_interrupted_restore(wiki, &previous)?;
    // Files were exchanged but the app was interrupted before the candidate
    // was proven healthy. Do not open an unverified replacement.
    if restore_health_marker(wiki).try_exists()? {
        rollback_restored_wiki(wiki, profile_root)
            .context("could not recover the wiki after an interrupted restore health check")?;
    }
    Ok(())
}

/// A recoverable failure shows an explanation with the original wiki running.
fn restore_and_restart(l: &Layout, zip: &Path, port: u16, progress: impl Fn(String)) -> Result<(Server, Result<PathBuf, String>)> {
    let _guard = WIKI_IO_LOCK.lock().map_err(|_| anyhow!("Wiki file operation lock is poisoned"))?;
    let restored = restore_backup_unlocked(l, zip, true, &progress);
    if restored.is_err() {
        recover_profile_restore(&l.wiki, &l.profile_root).context("could not recover the previous wiki folders")?;
    }
    progress(format!("Reopening “{}”…", l.profile_name));
    match start_checked(l, port) {
        Ok(mut server) if restored.is_ok() => {
            if let Err(error) = commit_restore_health(&l.wiki) {
                server.stop();
                progress(format!("Putting back the previous files for “{}”…", l.profile_name));
                rollback_restored_wiki(&l.wiki, &l.profile_root)
                    .with_context(|| format!("Could not commit the restored wiki ({error:#})"))?;
                let previous = start_checked(l, port)
                    .context("The previous wiki files were restored, but the server could not restart")?;
                return Ok((previous, Err(format!("The verified restore could not be committed. Your previous pages and settings were put back. {error:#}"))));
            }
            Ok((server, restored
                .and_then(|copy| copy.context("The safety copy wasn't returned"))
                .map_err(|error| format!("The restore didn't complete. {error:#}"))))
        }
        Ok(server) => Ok((server, restored
            .and_then(|copy| copy.context("The safety copy wasn't returned"))
            .map_err(|error| format!("The restore didn't complete. {error:#}")))),
        Err(start_error) if restored.is_ok() => {
            progress(format!("Restoring the previous files for “{}”…", l.profile_name));
            rollback_restored_wiki(&l.wiki, &l.profile_root).with_context(|| {
                format!("The restored wiki did not start ({start_error:#}), and its previous files could not be put back")
            })?;
            let server = start_checked(l, port)
                .context("The previous wiki files were restored, but the server could not restart")?;
            Ok((server, Err("The restored wiki could not start. Your previous pages and settings were put back.".into())))
        }
        Err(error) => Err(error).context("The wiki could not reopen after the restore failed"),
    }
}

// ---------------------------------------------------------------- app lock

fn appearance_mode(l: &Layout) -> String {
    match fs::read_to_string(l.support.join("appearance")).ok().as_deref().map(str::trim) {
        Some("light") => "light".into(),
        Some("dark") => "dark".into(),
        _ => "system".into(),
    }
}

const PAGE_SIZES: [u16; 5] = [100, 125, 150, 175, 200];

fn parse_page_size(value: &str) -> Option<u16> {
    let percent = value.trim().parse().ok()?;
    PAGE_SIZES.contains(&percent).then_some(percent)
}

/// Runs at the start of every page: applies the saved appearance for page styling.
fn appearance_script(default_mode: &str) -> String {
    format!(
        "(function(){{var t='{default_mode}';\
         function a(){{document.documentElement.setAttribute('data-aw-theme',t);}}\
         if(document.documentElement){{a();}}else{{document.addEventListener('DOMContentLoaded',a);}}}})();"
    )
}

fn app_ui_script(l: &Layout) -> String {
    let setup_css = format!("{TERMINAL_PALETTE_CSS}\n{SETUP_CSS}\n{}", include_str!("setup.css"));
    let setup_name = if l.profile_id == DEFAULT_WIKI_ID { "" } else { &l.profile_name };
    let setup = format!(
        "{}({}, {});",
        GUIDED_SETUP.trim(),
        serde_json::Value::String(setup_name.to_owned()),
        serde_json::Value::String(format!("archivewiki.setup.{}", l.profile_id)),
    );
    let ui = APP_UI_SCRIPT
        .replace("__ARCHIVEWIKI_SEARCH_UI__", include_str!("search-ui.js"))
        .replace("__ARCHIVEWIKI_NOTE_FILING_UI__", include_str!("note-filing.js"))
        .replace("__ARCHIVEWIKI_SETUP_CSS__", &serde_json::Value::String(setup_css).to_string())
        .replace("archivewiki.recent-pages", &recent_pages_storage_key(&l.profile_id))
        .replace("archivewiki.journal-prompts", &journal_prompts_storage_key(&l.profile_id))
        .replace("archivewiki.pending-journal-prompt", &pending_journal_prompt_storage_key(&l.profile_id))
        .replace("__ARCHIVEWIKI_GUIDED_SETUP__", &setup);
    let quick_note = include_str!("quick-note.js").replace(
        "__ARCHIVEWIKI_QUICK_NOTE_CSS__",
        &serde_json::Value::String(include_str!("quick-note.css").to_owned()).to_string(),
    );
    let module_workflow = include_str!("module-workflow.js").replace(
        "__ARCHIVEWIKI_MODULE_WORKFLOW_CSS__",
        &serde_json::Value::String(include_str!("module-workflow.css").to_owned()).to_string(),
    );
    format!("{ui}\n{quick_note}\n{module_workflow}")
}

fn bible_study_script() -> String {
    let references = include_str!("bible-references.js")
        .replace("__ARCHIVEWIKI_BIBLE_CATALOG__", include_str!("bible-catalog.json"));
    let reading = include_str!("bible-reading.js")
        .replace("__ARCHIVEWIKI_BIBLE_LAYOUT__", include_str!("bible-layout.json"));
    let translation_notes = include_str!("bible-translation-notes.js");
    let styles = concat!(include_str!("bible-study.css"), "\n", include_str!("bible-reading.css"));
    let study = include_str!("bible-study.js").replace(
        "__ARCHIVEWIKI_BIBLE_STYLES__",
        &serde_json::Value::String(styles.to_owned()).to_string(),
    );
    format!("{references}\n{reading}\n{translation_notes}\n{study}")
}

fn recent_pages_storage_key(profile_id: &str) -> String {
    if profile_id == DEFAULT_WIKI_ID {
        "archivewiki.recent-pages".to_owned()
    } else {
        format!("archivewiki.recent-pages.{profile_id}")
    }
}

fn journal_prompts_storage_key(profile_id: &str) -> String {
    if profile_id == DEFAULT_WIKI_ID {
        "archivewiki.journal-prompts".to_owned()
    } else {
        format!("archivewiki.journal-prompts.{profile_id}")
    }
}

fn pending_journal_prompt_storage_key(profile_id: &str) -> String {
    if profile_id == DEFAULT_WIKI_ID {
        "archivewiki.pending-journal-prompt".to_owned()
    } else {
        format!("archivewiki.pending-journal-prompt.{profile_id}")
    }
}

fn hotkey_enabled(l: &Layout) -> bool {
    !l.support.join("hotkey-off").exists()
}

fn stamp(fmt: &str) -> String {
    Command::new("date").arg(fmt).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

/// Wry's native pop-ups use a WKWebView as the window's direct content view.
fn close_wiki_popups(webview: &WebView) {
    let main_window = webview.ns_window();
    let app = NSApplication::sharedApplication(main_window.mtm());
    // Keep a snapshot because closing a pop-up removes it from the application's windows.
    for window in app.windows().to_vec() {
        if !std::ptr::eq(&*window, &*main_window)
            && window.contentView().is_some_and(|view| view.isKindOfClass(WKWebView::class()))
        {
            window.close();
        }
    }
}

fn lock_enabled(l: &Layout) -> bool {
    l.support.join("lock-on").exists()
}

/// Minutes of inactivity before locking; 0 = never (only at launch and via Lock Now).
fn lock_idle_minutes(l: &Layout) -> u32 {
    fs::read_to_string(l.support.join("lock-idle")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(15)
}

/// Copy the helper out of the .app and prepare it locally (clear quarantine, ad-hoc sign), like PHP.
fn install_auth_helper(l: &Layout) {
    if !l.bundle_auth.exists() {
        return;
    }
    if let Some(dir) = l.auth_helper.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::remove_file(&l.auth_helper);
    if fs::copy(&l.bundle_auth, &l.auth_helper).is_ok() {
        let _ = fs::set_permissions(&l.auth_helper, fs::Permissions::from_mode(0o755));
        prepare_binary(&l.auth_helper);
    }
}

enum AuthResult {
    Confirmed,
    Failed,
    Unavailable,
}

fn authenticate(l: &Layout, reason: &str) -> AuthResult {
    if !l.auth_helper.exists() {
        return AuthResult::Unavailable;
    }
    match Command::new(&l.auth_helper).arg(reason).status() {
        Ok(s) => match s.code() {
            Some(0) => AuthResult::Confirmed,
            Some(2) => AuthResult::Unavailable,
            _ => AuthResult::Failed,
        },
        Err(_) => AuthResult::Unavailable,
    }
}

/// Two- or three-button dialog with the final choice as the keyboard default.
fn choose(msg: &str, buttons: &[&str], cancel: &str) -> Option<String> {
    let list = buttons.iter().map(|b| format!("\"{b}\"")).collect::<Vec<_>>().join(", ");
    let default = buttons.last().copied().unwrap_or("OK");
    let script = format!(
        "button returned of (display dialog \"{}\" with title \"{APP_NAME}\" buttons {{{list}}} default button \"{default}\" cancel button \"{cancel}\" with icon note)",
        esc(msg)
    );
    let out = Command::new("osascript").args(["-e", &script]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    buttons.iter().find(|&&b| b == text.trim()).map(|b| b.to_string())
}

/// Background thread while locked: prompt until the user authenticates or quits.
fn unlock_flow(l: &Layout, proxy: &EventLoopProxy<UserEvent>) {
    loop {
        match authenticate(l, "Unlock ArchiveWiki") {
            AuthResult::Confirmed => {
                let _ = proxy.send_event(UserEvent::Unlocked);
                return;
            }
            AuthResult::Unavailable => {
                let msg = "ArchiveWiki is locked. macOS authentication is unavailable. Choose Open Anyway to open the wiki without confirming your identity.";
                if choose(msg, &["Open Anyway", "Quit"], "Quit").as_deref() == Some("Open Anyway") {
                    let _ = proxy.send_event(UserEvent::Unlocked);
                } else {
                    let _ = proxy.send_event(UserEvent::QuitApp);
                }
                return;
            }
            AuthResult::Failed => match choose("ArchiveWiki is locked.", &["Quit", "Try Again"], "Quit").as_deref() {
                Some("Try Again") => continue,
                _ => {
                    let _ = proxy.send_event(UserEvent::QuitApp);
                    return;
                }
            },
        }
    }
}

/// Seconds since the last keyboard/mouse input anywhere on the Mac (no permissions needed).
fn hid_idle_secs() -> Option<u64> {
    let out = Command::new("/usr/sbin/ioreg").args(["-c", "IOHIDSystem"]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let pos = text.find("\"HIDIdleTime\"")?;
    let digits: String = text[pos..].chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u64>().ok().map(|ns| ns / 1_000_000_000)
}

/// Locks after the chosen idle time, or when the Mac has been asleep (detected as a gap between polls).
fn lock_monitor(l: Layout, proxy: EventLoopProxy<UserEvent>) {
    let mut last = SystemTime::now();
    loop {
        thread::sleep(Duration::from_secs(20));
        let now = SystemTime::now();
        let gap = now.duration_since(last).unwrap_or_default();
        last = now;
        if !lock_enabled(&l) || LOCKED.load(Ordering::SeqCst) {
            continue;
        }
        let minutes = lock_idle_minutes(&l);
        if minutes == 0 {
            continue;
        }
        let slept = gap > Duration::from_secs(90);
        let idle = hid_idle_secs().unwrap_or(0);
        if slept || idle >= u64::from(minutes) * 60 {
            let _ = proxy.send_event(UserEvent::LockNow);
        }
    }
}

// ---------------------------------------------------------------- snapshots

fn snapshot_root() -> Result<PathBuf> {
    Ok(dirs::document_dir().ok_or_else(|| anyhow!("Cannot locate ~/Documents"))?.join("ArchiveWiki Snapshots"))
}

fn snapshot_dir(l: &Layout) -> Result<PathBuf> {
    let root = snapshot_root()?;
    if l.profile_id == DEFAULT_WIKI_ID {
        Ok(root)
    } else {
        Ok(root.join(profile_folder_name(l)))
    }
}

/// Snapshots and routine backups use the same verified archive format.
fn create_snapshot(l: &Layout) -> Result<(PathBuf, usize)> {
    let _guard = WIKI_IO_LOCK.lock().map_err(|_| anyhow!("Wiki file operation lock is poisoned"))?;
    let requested = snapshot_dir(l)?.join(format!("ArchiveWiki-snapshot-{}.zip", stamp("+%Y%m%d-%H%M%S")));
    let metadata = |count| preservation_metadata(l, "snapshot", count);
    preservation::create_archive_with_lock(&l.wiki, &requested, Some(&metadata), &l.profile_root.join("preservation.lock"))
}

/// Verify an archive through a disposable staged extraction without modifying a wiki.
fn verify_preservation_zip(zip: &Path) -> Result<(bool, String)> {
    let tmp = std::env::temp_dir().join(format!("archivewiki-preservation-verify-{}", random_token()));
    fs::DirBuilder::new().mode(0o700).create(&tmp)?;
    let res = (|| -> Result<(bool, String)> {
        let verification = unpack_verified_archive(zip, &tmp.join("archive"))?;
        Ok((verification.ok(), verification.report()))
    })();
    let _ = fs::remove_dir_all(&tmp);
    res
}

fn pick_zip(prompt: &str, start: Option<PathBuf>) -> Result<Option<PathBuf>> {
    let loc = start
        .filter(|d| d.exists())
        .map(|d| format!(" default location (POSIX file \"{}\")", esc(&d.to_string_lossy())))
        .unwrap_or_default();
    let script = format!("POSIX path of (choose file with prompt \"{}\" of type {{\"zip\"}}{loc})", esc(prompt));
    let out = Command::new("osascript").args(["-e", &script]).output().context("could not open the file chooser")?;
    if !out.status.success() {
        let error = String::from_utf8_lossy(&out.stderr);
        if error.trim_end().ends_with("(-128)") {
            return Ok(None);
        }
        bail!("macOS couldn't show the file chooser. {}", error.trim());
    }
    let path = String::from_utf8(out.stdout).context("macOS didn't return a readable file path")?;
    Ok(Some(PathBuf::from(path.strip_suffix('\n').unwrap_or(&path))))
}

fn show_saved_archive(path: &Path, message: &str) {
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
    if choose(&format!("{message}\n\n{name}"), &["Show in Finder", "Done"], "Done").as_deref() != Some("Show in Finder") {
        return;
    }
    if !Command::new("open").arg("-R").arg(path).status().is_ok_and(|status| status.success()) {
        info(&format!("The file was saved. Find it at\n\n{}", path.display()));
    }
}

fn snapshot_flow(l: &Layout) {
    match create_snapshot(l) {
        Ok((p, n)) => {
            show_saved_archive(&p, &format!(
                "Snapshot saved for \"{}\" ({n} files).\n\nKeep a copy of the accompanying .sha256 file somewhere separate so you can check the zip for changes later.",
                l.profile_name
            ));
        }
        Err(e) => alert(&format!("The snapshot could not be created.\n\n{e:#}")),
    }
}

fn verify_flow(l: &Layout, is_snapshot: bool) {
    let label = if is_snapshot { "snapshot" } else { "backup" };
    let folder = if is_snapshot { snapshot_dir(l) } else { backup_dir(l) };
    let start = match folder {
        Ok(dir) => Some(dir),
        Err(e) => {
            alert(&format!("The {label} folder could not be located.\n\n{e:#}"));
            return;
        }
    };
    let zip = match pick_zip(&format!("Choose a {label} to verify"), start) {
        Ok(Some(zip)) => zip,
        Ok(None) => return,
        Err(e) => {
            alert(&format!("The {label} file chooser could not be opened.\n\n{e:#}"));
            return;
        }
    };
    match verify_preservation_zip(&zip) {
        Ok((true, t)) => info(&format!("Archive check complete.\n\n{t}\n\nNo wiki files were changed.")),
        Ok((false, t)) => alert(&format!("Problem found.\n\n{t}\n\nNo wiki files were changed.")),
        Err(e) => alert(&format!("The {label} could not be checked.\n\n{e:#}")),
    }
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn prompt_wiki_name(importing: bool) -> Result<Option<String>> {
    let prompt = if importing { "Name this imported wiki:" } else { "Name your new wiki:" };
    let script = format!(
        "text returned of (display dialog \"{}\" with title \"{APP_NAME}\" default answer \"\" buttons {{\"Cancel\", \"Continue\"}} default button \"Continue\" cancel button \"Cancel\")",
        esc(prompt)
    );
    let out = Command::new("osascript").args(["-e", &script]).output().context("could not open the wiki name prompt")?;
    if !out.status.success() {
        return Ok(None);
    }
    Ok(Some(String::from_utf8_lossy(&out.stdout).trim().to_string()))
}

fn prompt_wiki_rename(profile: &WikiProfile) -> Result<Option<String>> {
    let script = format!(
        "text returned of (display dialog \"Choose a new name for this wiki:\" with title \"{APP_NAME}\" default answer \"{}\" buttons {{\"Cancel\", \"Save\"}} default button \"Save\" cancel button \"Cancel\")",
        esc(&profile.name)
    );
    let out = Command::new("osascript").args(["-e", &script]).output().context("could not open the wiki rename prompt")?;
    if !out.status.success() {
        return Ok(None);
    }
    Ok(Some(String::from_utf8_lossy(&out.stdout).trim().to_string()))
}

fn confirm_delete_wiki(profile: &WikiProfile) -> Result<bool> {
    let message = format!(
        "Permanently delete \"{}\" and its pages, settings, and profile files?\n\nExisting backup archives in Documents will be kept. This action cannot be undone.",
        profile.name
    );
    let script = format!(
        "display dialog \"{}\" with title \"{APP_NAME}\" buttons {{\"Delete Wiki\", \"Cancel\"}} default button \"Cancel\" cancel button \"Cancel\" with icon caution",
        esc(&message)
    );
    let out = Command::new("osascript").args(["-e", &script]).output().context("could not confirm wiki deletion")?;
    if !out.status.success() {
        if out.status.code() == Some(1) {
            return Ok(false);
        }
        bail!("The wiki deletion confirmation could not be displayed.");
    }
    Ok(String::from_utf8_lossy(&out.stdout).contains("button returned:Delete Wiki"))
}

fn create_wiki_flow(l: &Layout, proxy: &EventLoopProxy<UserEvent>, importing: bool, startup: bool) -> Result<()> {
    let Some(name) = prompt_wiki_name(importing)? else { return Ok(()) };
    let import = if importing {
        let Some(zip) = pick_zip("Choose an ArchiveWiki backup to import", Some(backup_root()?))? else { return Ok(()) };
        Some(zip)
    } else {
        None
    };
    let (l, proxy) = (l.clone(), proxy.clone());
    thread::spawn(move || {
        let result = create_wiki_profile(&l, &name, import.as_deref()).map_err(|e| format!("{e:#}"));
        let event = if startup { UserEvent::StartupWikiCreated(result) } else { UserEvent::WikiCreated(result) };
        let _ = proxy.send_event(event);
    });
    Ok(())
}

enum WikiChooser {
    Rename,
    Delete,
}

fn choose_wiki_profile(l: &Layout, intent: WikiChooser) -> Result<Option<WikiProfile>> {
    let profiles = wiki_profiles(&l.support)?
        .into_iter()
        .filter(|profile| profile.wiki.join("doku.php").is_file())
        .filter(|profile| match intent {
            WikiChooser::Rename => true,
            WikiChooser::Delete => profile.id != DEFAULT_WIKI_ID && profile.id != l.profile_id,
        })
        .collect::<Vec<_>>();
    if profiles.is_empty() {
        info(match intent {
            WikiChooser::Rename => "There are no wikis to rename yet.",
            WikiChooser::Delete => {
                "There are no inactive custom wikis to delete. The current wiki and the built-in Default Wiki are protected."
            }
        });
        return Ok(None);
    }
    let choices = profiles.iter().map(|profile| format!("\"{}\"", esc(&profile.name))).collect::<Vec<_>>().join(", ");
    let (prompt, button) = match intent {
        WikiChooser::Rename => ("Choose the wiki you want to rename", "Continue"),
        WikiChooser::Delete => ("Choose a wiki to delete. You’ll confirm before it is deleted.", "Continue"),
    };
    let script = format!(
        "set chosenWiki to choose from list {{{choices}}} with prompt \"{prompt}\" with title \"{APP_NAME}\" OK button name \"{button}\"\n\
         if chosenWiki is false then return \"\"\n\
         return item 1 of chosenWiki"
    );
    let out = Command::new("osascript").args(["-e", &script]).output().context("could not open the wiki chooser")?;
    if !out.status.success() {
        bail!("macOS could not show the wiki list.");
    }
    let chosen = String::from_utf8_lossy(&out.stdout);
    let chosen = chosen.trim();
    if chosen.is_empty() {
        return Ok(None);
    }
    profiles
        .into_iter()
        .find(|profile| profile.name == chosen)
        .map(Some)
        .ok_or_else(|| anyhow!("The selected wiki could not be found in the profile list."))
}

fn relaunch_application(open_selected: bool, login: bool) -> Result<()> {
    let executable = std::env::current_exe()?;
    let mut args = Vec::new();
    if open_selected {
        args.push("--open-selected");
    }
    if login {
        args.push("--login");
    }
    if let Some(bundle) = executable.ancestors().find(|path| path.extension().is_some_and(|ext| ext == "app")) {
        let status = Command::new("/usr/bin/open").args(["-n"]).arg(bundle).arg("--args").args(args).status()?;
        if !status.success() {
            bail!("macOS could not reopen ArchiveWiki");
        }
    } else {
        Command::new(executable).args(args).spawn()?;
    }
    Ok(())
}

fn confirm_wiki_switch(name: &str) -> Result<bool> {
    let message = format!(
        "Switch to \"{name}\"?\n\nArchiveWiki will reopen on that wiki. Save any edits first."
    );
    let script = format!(
        "display dialog \"{}\" with title \"{APP_NAME}\" buttons {{\"Cancel\", \"Switch\"}} default button \"Cancel\" cancel button \"Cancel\" with icon caution",
        esc(&message)
    );
    Ok(Command::new("osascript").args(["-e", &script]).status().context("could not confirm the wiki switch")?.success())
}

fn reopen_profile(
    l: &Layout,
    profile: &WikiProfile,
    login: bool,
    port: u16,
    server: &mut Server,
    control_flow: &mut ControlFlow,
) -> Result<bool> {
    if profile.id == l.profile_id {
        return Ok(false);
    }
    fs::write(l.support.join("active-wiki"), &profile.id)?;
    server.stop();
    if let Err(launch_error) = relaunch_application(true, login) {
        let selection_error = fs::write(l.support.join("active-wiki"), &l.profile_id).err();
        match start_checked(l, port) {
            Ok(restored) => {
                *server = restored;
                return Err(match selection_error {
                    Some(selection_error) => anyhow!(
                        "Could not switch wikis, and the saved selection could not be reset ({selection_error}). The current wiki remains open.\n\n{launch_error:#}"
                    ),
                    None => anyhow!("Could not switch wikis; the current wiki remains open.\n\n{launch_error:#}"),
                });
            }
            Err(restart_error) => {
                *control_flow = ControlFlow::Exit;
                return Err(match selection_error {
                    Some(selection_error) => anyhow!(
                        "Could not switch wikis ({launch_error:#}), reset the selection ({selection_error}), or restart the current wiki server ({restart_error:#})."
                    ),
                    None => anyhow!(
                        "Could not switch wikis ({launch_error:#}) or restart the current wiki server ({restart_error:#})."
                    ),
                });
            }
        }
    }
    *control_flow = ControlFlow::Exit;
    Ok(true)
}

fn switch_profile(
    l: &Layout,
    profile: &WikiProfile,
    port: u16,
    server: &mut Server,
    control_flow: &mut ControlFlow,
) -> Result<bool> {
    if profile.id == l.profile_id || !confirm_wiki_switch(&profile.name)? {
        return Ok(false);
    }
    reopen_profile(l, profile, false, port, server, control_flow)
}

fn dialog(msg: &str, icon: &str) {
    let _ = Command::new("osascript")
        .args([
            "-e",
            &format!(
                "display dialog \"{}\" with title \"{APP_NAME}\" buttons {{\"OK\"}} default button \"OK\" with icon {icon}",
                esc(msg)
            ),
        ])
        .status();
}

fn alert(msg: &str) {
    dialog(msg, "stop");
}

fn info(msg: &str) {
    dialog(msg, "note");
}

struct MenuState {
    require: CheckMenuItem,
    idle: Vec<(u32, CheckMenuItem)>,
    appearance: Vec<(&'static str, CheckMenuItem)>,
    page_size: Vec<(u16, CheckMenuItem)>,
    hotkey: CheckMenuItem,
}

fn build_menu(
    auto_check: bool,
    auto_backup: bool,
    lock_on: bool,
    idle_minutes: u32,
    appearance: &str,
    page_size: u16,
    hotkey_on: bool,
) -> Result<(Menu, CheckMenuItem, CheckMenuItem, MenuState)> {
    let acc = |m: Modifiers, c: Code| Some(Accelerator::new(m, c));
    let menu = Menu::new();

    let auto_item = CheckMenuItem::with_id("autocheck", "Automatically Check for DokuWiki and PHP Updates", true, auto_check, None);
    let backup_item = CheckMenuItem::with_id("autobackup", "Back Up Automatically (Daily)", true, auto_backup, None);
    let app = Submenu::new(APP_NAME, true);
    app.append_items(&[
        &PredefinedMenuItem::about(None, None),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id("checkupdate", "Check for DokuWiki and PHP Updates…", true, None),
        &auto_item,
        &PredefinedMenuItem::separator(),
        &PredefinedMenuItem::services(None),
        &PredefinedMenuItem::separator(),
        &PredefinedMenuItem::hide(None),
        &PredefinedMenuItem::hide_others(None),
        &PredefinedMenuItem::show_all(None),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id("quit", "Quit ArchiveWiki", true, acc(Modifiers::META, Code::KeyQ)),
    ])?;

    let hotkey_item = CheckMenuItem::with_id("hotkey", "Global Shortcut ⌃⌥⌘N for New Note", true, hotkey_on, None);
    let lock_require = CheckMenuItem::with_id("lockrequire", "Require Touch ID or Password", true, lock_on, None);
    let idle_submenu = Submenu::new("Lock After Inactivity", true);
    let mut idle_items: Vec<(u32, CheckMenuItem)> = Vec::new();
    for (mins, label) in [(0u32, "Never (only at launch and Lock Now)"), (5, "5 minutes"), (15, "15 minutes"), (30, "30 minutes")] {
        let it = CheckMenuItem::with_id(format!("idle{mins}"), label, true, mins == idle_minutes, None);
        idle_submenu.append(&it)?;
        idle_items.push((mins, it));
    }

    let file = Submenu::new("File", true);
    let wikis = Submenu::new("Manage Wikis", true);
    wikis.append_items(&[
        &MenuItem::with_id("newwiki", "New Wiki…", true, None),
        &MenuItem::with_id("importwiki", "Import Backup as New Wiki…", true, None),
        &MenuItem::with_id("switchwiki", "Switch Wiki…", true, None),
        &MenuItem::with_id("renamewiki", "Rename Wiki…", true, None),
        &MenuItem::with_id("deletewiki", "Delete Wiki…", true, None),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id("wikisfolder", "Show Wikis Folder in Finder", true, None),
    ])?;
    let snapshots = Submenu::new("Snapshots && Verification (Advanced)", true);
    snapshots.append_items(&[
        &MenuItem::with_id("snapshot", "Create Archive Snapshot…", true, None),
        &MenuItem::with_id("verifysnap", "Verify Snapshot…", true, None),
    ])?;
    let backups = Submenu::new("Back Up && Restore", true);
    backups.append_items(&[
        &MenuItem::with_id("backup", "Back Up Now", true, acc(Modifiers::META | Modifiers::SHIFT, Code::KeyB)),
        &backup_item,
        &MenuItem::with_id("backupstatus", "Backup Status…", true, None),
        &MenuItem::with_id("verifybackup", "Verify Backup…", true, None),
        &MenuItem::with_id("restore", "Restore from Backup…", true, None),
        &PredefinedMenuItem::separator(),
        &snapshots,
    ])?;
    file.append_items(&[
        &wikis,
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id("newnote", "New Note", true, acc(Modifiers::META | Modifiers::SHIFT, Code::KeyN)),
        &MenuItem::with_id("todayjournal", "Today's Journal Entry", true, acc(Modifiers::META | Modifiers::SHIFT, Code::KeyJ)),
        &hotkey_item,
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id("print", "Print…", true, acc(Modifiers::META, Code::KeyP)),
        &backups,
        &PredefinedMenuItem::separator(),
        &lock_require,
        &idle_submenu,
        &MenuItem::with_id("locknow", "Lock Now", true, acc(Modifiers::META | Modifiers::SHIFT, Code::KeyL)),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id("folder", "Show Wiki Folder in Finder", true, None),
        &PredefinedMenuItem::separator(),
        &PredefinedMenuItem::close_window(None),
    ])?;

    // Without an Edit menu, Cmd+C/V/X/A/Z do nothing inside a WKWebView.
    let edit = Submenu::new("Edit", true);
    edit.append_items(&[
        &PredefinedMenuItem::undo(None),
        &PredefinedMenuItem::redo(None),
        &PredefinedMenuItem::separator(),
        &PredefinedMenuItem::cut(None),
        &PredefinedMenuItem::copy(None),
        &PredefinedMenuItem::paste(None),
        &PredefinedMenuItem::select_all(None),
    ])?;

    let appearance_menu = Submenu::new("Appearance", true);
    let mut appearance_items: Vec<(&'static str, CheckMenuItem)> = Vec::new();
    for (mode, label) in [("system", "Match macOS"), ("light", "Light"), ("dark", "Dark")] {
        let it = CheckMenuItem::with_id(format!("appearance_{mode}"), label, true, mode == appearance, None);
        appearance_menu.append(&it)?;
        appearance_items.push((mode, it));
    }

    let view = Submenu::new("View", true);
    let page_size_menu = Submenu::new("Page Size", true);
    let mut page_size_items = Vec::new();
    for percent in PAGE_SIZES {
        let accelerator = (percent == 100).then(|| Accelerator::new(Modifiers::META, Code::Digit0));
        let item = CheckMenuItem::with_id(
            format!("page_size_{percent}"),
            format!("{percent}%"),
            true,
            percent == page_size,
            accelerator,
        );
        page_size_menu.append(&item)?;
        page_size_items.push((percent, item));
    }
    view.append_items(&[
        &MenuItem::with_id("search", "Search Archive", true, acc(Modifiers::META, Code::KeyK)),
        &MenuItem::with_id("startupmenu", "Startup Menu", true, None),
        &MenuItem::with_id("home", "Home", true, acc(Modifiers::META | Modifiers::SHIFT, Code::KeyH)),
        &MenuItem::with_id("back", "Back", true, acc(Modifiers::META, Code::BracketLeft)),
        &MenuItem::with_id("forward", "Forward", true, acc(Modifiers::META, Code::BracketRight)),
        &MenuItem::with_id("reload", "Reload", true, acc(Modifiers::META, Code::KeyR)),
        &PredefinedMenuItem::separator(),
        &appearance_menu,
        &page_size_menu,
        &PredefinedMenuItem::fullscreen(None),
    ])?;

    let window = Submenu::new("Window", true);
    window.append_items(&[&PredefinedMenuItem::minimize(None), &PredefinedMenuItem::maximize(None)])?;

    let help = Submenu::new("Help", true);
    help.append(&MenuItem::with_id("userguide", "User Guide (Offline)…", true, None))?;

    menu.append_items(&[&app, &file, &edit, &view, &window, &help])?;
    Ok((menu, auto_item, backup_item, MenuState {
        require: lock_require,
        idle: idle_items,
        appearance: appearance_items,
        page_size: page_size_items,
        hotkey: hotkey_item,
    }))
}

// ---------------------------------------------------------------- main

fn run() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let open_selected = args.iter().any(|arg| arg == "--open-selected");
    let login = open_selected && args.iter().any(|arg| arg == "--login");
    let mut layout = Layout::discover()?;
    let startup_profile = active_wiki_profile(&layout.support)?;
    let startup_profiles = wiki_profiles(&layout.support)?;
    layout = layout.for_profile(&startup_profile);
    kill_stale(&layout.pidfile, &layout.php)?;
    for profile in &startup_profiles {
        recover_profile_restore(&profile.wiki, &profile.root)
            .with_context(|| format!("could not recover an interrupted restore for “{}”", profile.name))?;
        let profile_layout = layout.for_profile(profile);
        recover_wiki_update(&profile_layout.wiki, &profile_layout.update_candidate)
            .with_context(|| format!("could not recover an interrupted engine update for “{}”", profile.name))?;
        discard_update_path(&profile_layout.update_candidate);
    }
    recover_php_update(&layout.runtime)?;
    sync_php(&layout.bundle_php, &layout.php)?;
    install_auth_helper(&layout);
    for profile in &startup_profiles {
        if profile.id != startup_profile.id && profile.wiki.join("doku.php").is_file() {
            install_branding(&profile.wiki);
        }
    }
    install_profile_session(&layout)?;
    fs::write(&layout.router, ROUTER_PHP)?;

    let port = pick_port();
    let mut server = start_synced_wiki(&layout, port)?;

    let origin = format!("http://127.0.0.1:{port}");

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let menu_proxy = event_loop.create_proxy();
    let update_proxy = event_loop.create_proxy();
    let hotkey_proxy = event_loop.create_proxy();
    let action_proxy = event_loop.create_proxy();
    // Global shortcut (works while another app is in front). Quietly skipped if macOS or another app already owns it.
    let hotkey = HotKey::new(Some(HkMods::CONTROL | HkMods::ALT | HkMods::SUPER), HkCode::KeyN);
    let hotkey_manager = GlobalHotKeyManager::new().ok();
    if hotkey_enabled(&layout) {
        if let Some(m) = &hotkey_manager {
            let _ = m.register(hotkey);
        }
    }
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        if e.state == HotKeyState::Pressed {
            let _ = hotkey_proxy.send_event(UserEvent::QuickNote);
        }
    }));
    MenuEvent::set_event_handler(Some(Arc::new(move |e| {
        let _ = menu_proxy.send_event(UserEvent::Menu(e));
    })));
    let lock_on = lock_enabled(&layout);
    if lock_on {
        LOCKED.store(true, Ordering::SeqCst); // start locked: the window stays hidden until you authenticate
    }
    let page_size_path = layout.support.join("page-size");
    let page_size = fs::read_to_string(&page_size_path).ok()
        .and_then(|value| parse_page_size(&value))
        .unwrap_or(100);
    let (menu, auto_item, backup_item, lock_items) = build_menu(
        auto_check_enabled(&layout),
        auto_backup_enabled(&layout),
        lock_on,
        lock_idle_minutes(&layout),
        &appearance_mode(&layout),
        page_size,
        hotkey_enabled(&layout),
    )?;

    let window = WindowBuilder::new()
        .with_title(format!("{APP_NAME} — {}", layout.profile_name))
        .with_visible(!lock_on)
        .with_inner_size(LogicalSize::new(1280.0, 860.0))
        .with_min_inner_size(LogicalSize::new(640.0, 480.0))
        .build(&event_loop)?;

    let nav_origin = origin.clone();
    let popup_origin = origin.clone();
    let draft_origin = origin.clone();
    let draft_proxy = update_proxy.clone();
    let startup_page = Arc::new(AtomicBool::new(!open_selected));
    let navigation_startup_page = startup_page.clone();
    let ipc_startup_page = startup_page.clone();
    let restoring = Arc::new(AtomicBool::new(false));
    let navigation_restoring = restoring.clone();
    let file_activity = Rc::new(RefCell::new(FileActivities::default()));
    let download_start = file_activity.clone();
    let download_complete = file_activity.clone();
    let download_start_proxy = update_proxy.clone();
    let download_complete_proxy = update_proxy.clone();
    let startup_token = random_token();
    let startup_ipc_token = format!("startup-ready:{startup_token}");
    let welcome_html = startup_html(&startup_profile, &startup_profiles, false, &startup_token);
    let appearance_script = appearance_script(&appearance_mode(&layout));
    let activity_source = include_str!("file-activity.js");
    let activity_origin = serde_json::to_string(&origin)?;
    let file_activity_script = format!("{activity_source}({activity_origin});");
    let initialization_script = format!(
        "{appearance_script}\n{}\n{}\n{}",
        // Prefill new study notes before draft protection records the starting editor text.
        bible_study_script(), include_str!("drafts.js"), app_ui_script(&layout)
    );
    let webview_builder = WebViewBuilder::new()
        .with_initialization_script(&initialization_script)
        .with_initialization_script(&file_activity_script)
        .with_ipc_handler(move |message| {
            let uri = message.uri().to_string();
            if uri == "about:blank" && message.body() == &startup_ipc_token {
                ipc_startup_page.store(true, Ordering::SeqCst);
                return;
            }
            if message.body().starts_with("file-activity:") {
                let app_page = app_path(&draft_origin, &uri).is_some_and(|path|
                    matches!(path.split(['?', '#']).next(), Some("/doku.php" | "/install.php")));
                let startup = uri == "about:blank" && ipc_startup_page.load(Ordering::SeqCst);
                if app_page || startup {
                    if let Some(event) = file_activity_request(message.body()) {
                        let _ = draft_proxy.send_event(event);
                    }
                }
                return;
            }
            if !is_wiki_document(&draft_origin, &uri) {
                return;
            }
            if let Some((ticket, status)) = message.body().strip_prefix("draft:").and_then(|body| body.split_once(':')) {
                if let Ok(ticket) = ticket.parse() {
                    let _ = draft_proxy.send_event(UserEvent::DraftCheck { ticket, saved: status == "saved" });
                }
            }
        })
        .with_navigation_handler(move |u: String| {
            if navigation_restoring.load(Ordering::SeqCst) {
                return false;
            }
            if let Some(action) = startup_action(&u, navigation_startup_page.load(Ordering::SeqCst)) {
                let _ = action_proxy.send_event(UserEvent::StartupAction(action.to_owned()));
                false
            } else if let Some(path) = app_path(&nav_origin, &u) {
                if let Some(action) = app_action(path) {
                    let _ = action_proxy.send_event(action);
                    false
                } else {
                    // Back/Forward and ordinary page navigation can leave the
                    // startup document without using its Continue link.
                    navigation_startup_page.store(false, Ordering::SeqCst);
                    true
                }
            } else if u.starts_with("about:") || u.starts_with("blob:") || u.starts_with("data:") {
                true
            } else {
                open_external(&u);
                false
            }
        })
        .with_new_window_req_handler(move |u: String, _features| {
            if LOCKED.load(Ordering::SeqCst) {
                return NewWindowResponse::Deny;
            }
            if app_path(&popup_origin, &u).is_some() {
                NewWindowResponse::Allow
            } else {
                open_external(&u);
                NewWindowResponse::Deny
            }
        })
        .with_download_started_handler(move |url: String, dest: &mut PathBuf| {
            if let (Some(dir), Some(name)) = (dirs::download_dir(), dest.file_name().map(|n| n.to_owned())) {
                *dest = dir.join(name);
            }
            let mut activities = download_start.borrow_mut();
            match activities.download_started(url.clone(), dest) {
                Ok(message) => {
                    let _ = download_start_proxy.send_event(UserEvent::FileActivityRefresh(message));
                    true
                }
                Err(_) => {
                    activities.note_rejected_download(&url);
                    let id = activities.next_id();
                    let message = activities.set(id, format!(
                        "Couldn't find a safe destination for “{}”. No file was replaced. Check Downloads and try again.",
                        filename(dest)
                    ), false, true, None);
                    let _ = download_start_proxy.send_event(UserEvent::FileActivityRefresh(message));
                    false
                }
            }
        })
        .with_download_completed_handler(move |url, path, succeeded| {
            if let Some(message) = download_complete.borrow_mut().download_finished(&url, path, succeeded) {
                let _ = download_complete_proxy.send_event(UserEvent::FileActivityRefresh(message));
            }
        })
        .with_devtools(cfg!(debug_assertions));
    let webview_builder = if open_selected {
        webview_builder.with_url(if login { login_url(&layout, &origin) } else { start_url(&layout, &origin) })
    } else {
        webview_builder.with_html(&welcome_html)
    };
    let webview = webview_builder
        .build(&window)?;
    if let Err(error) = webview.zoom(f64::from(page_size) / 100.0) {
        eprintln!("Could not apply the saved page size: {error}");
    }

    let mut draft_ticket = 0u64;
    let mut pending_leave = None;
    let mut previous_page = None::<String>;
    let mut backup_activity = None::<String>;
    let mut restore_activity = None::<String>;
    let mut close_after_restore = false;
    event_loop.run(move |event, _, control_flow| {
        let _ = (&window, &menu); // keep alive
        *control_flow = ControlFlow::Wait;
        let event = match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => Event::UserEvent(UserEvent::CloseWindow),
            other => other,
        };
        if restoring.load(Ordering::SeqCst) {
            match &event {
                Event::UserEvent(UserEvent::CloseWindow | UserEvent::QuitApp) => {
                    close_after_restore = true;
                    return;
                }
                Event::UserEvent(UserEvent::Menu(menu_event)) => {
                    close_after_restore |= menu_event.id.0 == "quit";
                    return;
                }
                Event::UserEvent(action @ (UserEvent::ApplyUpdate { .. } | UserEvent::ApplyPhp { .. })) => {
                    cancel_prepared_navigation(action, "ArchiveWiki is restoring a backup.");
                    return;
                }
                Event::UserEvent(UserEvent::QuickNote | UserEvent::TodayJournal | UserEvent::StartupAction(_)
                    | UserEvent::StartupWikiCreated(_) | UserEvent::WikiCreated(_)) => return,
                _ => {}
            }
        }
        let event = match event {
            Event::UserEvent(UserEvent::DraftCheck { ticket, saved }) => {
                if !pending_leave.as_ref().is_some_and(|(pending, _)| *pending == ticket) {
                    return;
                }
                let (_, action) = pending_leave.take().expect("matched draft ticket");
                if !saved && choose(
                    "Your latest edit could not be confirmed as a saved draft. Keep editing to save the page or copy your text.",
                    &["Leave Anyway", "Keep Editing"],
                    "Keep Editing",
                ).as_deref() != Some("Leave Anyway") {
                    if matches!(action, UserEvent::RestoreBackup { .. }) {
                        if let Some(id) = restore_activity.take() {
                            let message = file_activity.borrow_mut().set(id, "Restore canceled. Your wiki is still open.".into(), false, false, None);
                            refresh_file_activity(&webview, &file_activity.borrow(), &message, &restoring);
                        }
                    } else {
                        cancel_prepared_navigation(&action, "You chose to keep editing.");
                    }
                    return;
                }
                Event::UserEvent(action)
            }
            Event::UserEvent(action) if leaves_editor(&action) && webview.url().ok().is_some_and(|url|
                is_wiki_document(&origin, &url)) => {
                if pending_leave.is_some() {
                    if matches!(action, UserEvent::RestoreBackup { .. }) {
                        if let Some(id) = restore_activity.take() {
                            let message = file_activity.borrow_mut().set(id, "Restore canceled because ArchiveWiki is finishing another action. Choose the backup again.".into(), false, true, None);
                            refresh_file_activity(&webview, &file_activity.borrow(), &message, &restoring);
                        }
                    } else {
                        cancel_prepared_navigation(&action, "ArchiveWiki is finishing another action.");
                    }
                    return;
                }
                draft_ticket = draft_ticket.wrapping_add(1);
                let ticket = draft_ticket;
                pending_leave = Some((ticket, action));
                let proxy = update_proxy.clone();
                if webview.evaluate_script(&format!("window.archivewikiCheckDraft({ticket})")).is_err() {
                    let _ = proxy.send_event(UserEvent::DraftCheck { ticket, saved: false });
                } else {
                    thread::spawn(move || {
                        thread::sleep(Duration::from_secs(12));
                        let _ = proxy.send_event(UserEvent::DraftCheck { ticket, saved: false });
                    });
                }
                return;
            }
            other => other,
        };
        match event {
            Event::NewEvents(StartCause::Init) => {
                menu.init_for_nsapp();
                {
                    let l = layout.clone();
                    thread::spawn(move || auto_backup_loop(l));
                }
                {
                    let (l, p) = (layout.clone(), update_proxy.clone());
                    thread::spawn(move || lock_monitor(l, p));
                }
                if LOCKED.load(Ordering::SeqCst) {
                    let (l, p) = (layout.clone(), update_proxy.clone());
                    thread::spawn(move || unlock_flow(&l, &p));
                }
                if auto_check_enabled(&layout) && check_due(&layout) {
                    let (l, p) = (layout.clone(), update_proxy.clone());
                    thread::spawn(move || {
                        thread::sleep(Duration::from_secs(3)); // let the window appear first
                        check_all(&l, &p, false);
                    });
                }
            }
            Event::UserEvent(UserEvent::CloseWindow) => {
                server.stop();
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::StartupAction(action)) if LOCKED.load(Ordering::SeqCst) || (action != "menu" && (!startup_page.load(Ordering::SeqCst) || webview.url().ok().as_deref() != Some("about:blank"))) => {},
            Event::UserEvent(UserEvent::StartupAction(action)) => match action.as_str() {
                "menu" => {
                    if let Err(error) = open_startup_menu(&webview, &layout, &startup_page, &origin, &mut previous_page, &startup_token) {
                        alert(&format!("The startup menu could not be opened.\n\n{error}"));
                    }
                }
                "continue" => {
                    startup_page.store(false, Ordering::SeqCst);
                    let destination = previous_page.clone().unwrap_or_else(|| start_url(&layout, &origin));
                    if let Err(error) = webview.load_url(&destination) {
                        startup_page.store(true, Ordering::SeqCst);
                        alert(&format!("The current wiki could not be opened.\n\n{error}"));
                    }
                }
                action if action.starts_with("open/") => {
                    match resolve_startup_profile(&layout.support, &layout.profile_id, &action[5..]) {
                        Ok(profile) => {
                            if let Err(error) = reopen_profile(&layout, &profile, false, port, &mut server, control_flow) {
                                alert(&format!("The selected wiki could not be opened.\n\n{error:#}"));
                            }
                        }
                        Err(error) => alert(&format!("{error:#}")),
                    }
                }
                "create" => {
                    if let Err(e) = create_wiki_flow(&layout, &update_proxy, false, true) {
                        alert(&format!("The new wiki could not be started.\n\n{e:#}"));
                    }
                }
                "import" => {
                    if let Err(e) = create_wiki_flow(&layout, &update_proxy, true, true) {
                        alert(&format!("The wiki import could not be started.\n\n{e:#}"));
                    }
                }
                "help" => show_user_guide(),
                "quit" => {
                    server.stop();
                    *control_flow = ControlFlow::Exit;
                }
                _ => alert("That startup option isn't recognized. Please restart ArchiveWiki."),
            },
            Event::UserEvent(UserEvent::StartupWikiCreated(result)) => match result {
                Ok(profile) => {
                    if let Err(e) = reopen_profile(&layout, &profile, false, port, &mut server, control_flow) {
                        alert(&format!("The wiki was created, but ArchiveWiki couldn't open it.\n\n{e:#}"));
                    }
                }
                Err(e) => alert(&format!("The wiki could not be created.\n\n{e}")),
            },
            Event::UserEvent(UserEvent::ApplyUpdate { profile_id, staging, version }) => {
                let result = if profile_id == layout.profile_id {
                    apply_update(&layout, &staging, &version, port, &mut server)
                } else {
                    Ok(Err(anyhow!("The active wiki changed. Check for updates again from the wiki you want to update.")))
                };
                if let Some(download_dir) = staging.parent() {
                    discard_update_path(download_dir);
                }
                match result {
                    Ok(Ok(())) => {
                        let _ = webview.load_url(&start_url(&layout, &origin));
                        thread::spawn(move || info(&format!(
                            "Updated to DokuWiki {version}.\n\nA pre-update backup was saved in this wiki's backup folder."
                        )));
                    }
                    Ok(Err(err)) => {
                        thread::spawn(move || alert(&format!(
                            "The update did not complete. Your previous wiki is still available.\n\n{err:#}"
                        )));
                    }
                    Err(err) => {
                        alert(&format!("The DokuWiki update failed.\n\n{err:#}"));
                        *control_flow = ControlFlow::Exit;
                    }
                }
            }
            Event::UserEvent(UserEvent::ApplyPhp { staged, version }) => {
                server.stop();
                let result = apply_php_runtime_update(&layout, &staged, port);
                if let Some(download_dir) = staged.parent() {
                    discard_update_path(download_dir);
                }
                match result {
                    Ok((new_server, outcome)) => {
                        server = new_server;
                        let _ = webview.load_url(&start_url(&layout, &origin));
                        thread::spawn(move || match outcome {
                            Ok(()) => info(&format!("Updated to PHP {version}.")),
                            Err(error) => alert(&format!("The PHP update didn't work, so the previous version was restored.\n\n{error:#}")),
                        });
                    }
                    Err(error) => {
                        alert(&format!("Could not recover and restart the PHP runtime. Your wiki files remain available.\n\n{error:#}"));
                        *control_flow = ControlFlow::Exit;
                    }
                }
            }
            Event::UserEvent(UserEvent::FileActivityRefresh(announcement)) =>
                refresh_file_activity(&webview, &file_activity.borrow(), &announcement, &restoring),
            Event::UserEvent(UserEvent::FileActivityDismiss(id)) => {
                file_activity.borrow_mut().dismiss(&id);
                refresh_file_activity(&webview, &file_activity.borrow(), "", &restoring);
            }
            Event::UserEvent(UserEvent::FileActivityReveal(id)) => {
                if LOCKED.load(Ordering::SeqCst) {
                    return;
                }
                let path = file_activity.borrow().path(&id);
                if let Some(path) = path {
                    let proxy = update_proxy.clone();
                    thread::spawn(move || {
                        let mut command = Command::new("open");
                        if path.is_file() {
                            command.arg("-R");
                        }
                        if !path.exists() || !command.arg(&path).status().is_ok_and(|status| status.success()) {
                            let _ = proxy.send_event(UserEvent::FileActivityRevealFailed(id));
                        }
                    });
                }
            }
            Event::UserEvent(UserEvent::FileActivityRevealFailed(id)) => {
                let announcement = file_activity.borrow_mut().mark_reveal_failed(&id);
                if let Some(announcement) = announcement {
                    refresh_file_activity(&webview, &file_activity.borrow(), &announcement, &restoring);
                }
            }
            Event::UserEvent(UserEvent::ManualBackupFinished(result)) => {
                if let Some(id) = backup_activity.take() {
                    let (message, failed, path) = match result {
                        Ok(path) => (format!("Verified backup saved as “{}” for “{}”.", filename(&path), layout.profile_name), false, Some(path)),
                        Err(error) => {
                            eprintln!("Manual backup failed: {error}");
                            (format!("Backup for “{}” couldn't be saved. Your wiki is still open. Existing backups were kept. {error}", layout.profile_name), true, None)
                        }
                    };
                    let message = file_activity.borrow_mut().set(id, message, false, failed, path);
                    refresh_file_activity(&webview, &file_activity.borrow(), &message, &restoring);
                }
            }
            Event::UserEvent(UserEvent::RestoreSelected { profile_id, result }) => match result {
                Ok(Some(zip)) => {
                    let _ = update_proxy.send_event(UserEvent::RestoreBackup { profile_id, zip });
                }
                result => {
                    if let Some(id) = restore_activity.take() {
                        let failed = result.is_err();
                        if failed || file_activity.borrow().contains(&id) {
                            let message = match result {
                                Err(error) => format!("The restore couldn't start. {error}"),
                                Ok(_) => "Restore canceled. Your wiki is still open.".into(),
                            };
                            let message = file_activity.borrow_mut().set(id, message, false, failed, None);
                            refresh_file_activity(&webview, &file_activity.borrow(), &message, &restoring);
                        }
                    }
                }
            },
            Event::UserEvent(UserEvent::RestoreProgress(message)) => {
                if let Some(id) = &restore_activity {
                    let message = file_activity.borrow_mut().set(id.clone(), message, true, false, None);
                    refresh_file_activity(&webview, &file_activity.borrow(), &message, &restoring);
                }
            }
            Event::UserEvent(UserEvent::RestoreBackup { profile_id, zip }) => {
                let Some(id) = restore_activity.clone() else { return };
                if profile_id != layout.profile_id {
                    restore_activity = None;
                    let message = file_activity.borrow_mut().set(id, "The active wiki changed. Choose the backup again from the wiki you want to restore.".into(), false, true, None);
                    refresh_file_activity(&webview, &file_activity.borrow(), &message, &restoring);
                    return;
                }
                restoring.store(true, Ordering::SeqCst);
                let message = file_activity.borrow_mut().set(id, format!("Preparing to restore “{}”…", layout.profile_name), true, false, None);
                refresh_file_activity(&webview, &file_activity.borrow(), &message, &restoring);
                close_wiki_popups(&webview);
                server.stop();
                let (l, p) = (layout.clone(), update_proxy.clone());
                thread::spawn(move || {
                    let result = restore_and_restart(&l, &zip, port, |message| {
                        let _ = p.send_event(UserEvent::RestoreProgress(message));
                    }).map_err(|error| format!("{error:#}"));
                    let _ = p.send_event(UserEvent::RestoreFinished(result));
                });
            }
            Event::UserEvent(UserEvent::RestoreFinished(result)) => {
                restoring.store(false, Ordering::SeqCst);
                let Some(id) = restore_activity.take() else { return };
                let (checked, outcome) = match result {
                    Ok(restored) => restored,
                    Err(error) => {
                        alert(&format!("The wiki couldn't reopen.\n\n{error}"));
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                };
                server = checked;
                if close_after_restore {
                    server.stop();
                    *control_flow = ControlFlow::Exit;
                    return;
                }
                let (message, failed, path) = match outcome {
                    Ok(path) => (format!("Backup restored for “{}”. Your previous wiki was saved as “{}”.", layout.profile_name, filename(&path)), false, Some(path)),
                    Err(error) => (error, true, None),
                };
                let message = file_activity.borrow_mut().set(id, message, false, failed, path);
                refresh_file_activity(&webview, &file_activity.borrow(), &message, &restoring);
                startup_page.store(false, Ordering::SeqCst);
                let _ = webview.load_url(&start_url(&layout, &origin));
            }
            Event::UserEvent(UserEvent::WikiCreated(result)) => match result {
                Ok(profile) => {
                    match switch_profile(&layout, &profile, port, &mut server, control_flow) {
                        Ok(true) => {}
                        Ok(false) => info(&format!(
                            "\"{}\" was created. You can open it later from File → Manage Wikis → Switch Wiki.",
                            profile.name
                        )),
                        Err(e) => alert(&format!("The wiki was created, but ArchiveWiki couldn't switch to it.\n\n{e:#}")),
                    }
                }
                Err(e) => alert(&format!("The wiki could not be created.\n\n{e}")),
            },
            Event::UserEvent(UserEvent::QuickNote) => {
                if !LOCKED.load(Ordering::SeqCst) {
                    window.set_visible(true);
                    window.set_focus();
                    let timestamp = stamp("+%Y-%m-%d_%H%M%S");
                    let nonce = random_token();
                    let _ = webview.load_url(&format!(
                        "{origin}/doku.php?id=journal:note_{timestamp}_{}&do=edit", &nonce[..8]
                    ));
                }
            }
            Event::UserEvent(UserEvent::TodayJournal) => {
                if !LOCKED.load(Ordering::SeqCst) {
                    window.set_visible(true);
                    window.set_focus();
                    let _ = webview.load_url(&format!("{origin}/doku.php?id=journal:{}&do=edit", stamp("+%Y-%m-%d")));
                }
            }
            Event::UserEvent(UserEvent::FocusNewPage) => {
                if !LOCKED.load(Ordering::SeqCst) {
                    window.set_visible(true);
                    window.set_focus();
                    let _ = webview.evaluate_script(FOCUS_NEW_PAGE_SCRIPT);
                }
            }
            Event::UserEvent(UserEvent::SearchArchive) => {
                if !LOCKED.load(Ordering::SeqCst) {
                    window.set_visible(true);
                    window.set_focus();
                    let _ = webview.evaluate_script(SEARCH_ARCHIVE_SCRIPT);
                }
            }
            Event::UserEvent(UserEvent::LockNow) => {
                if lock_enabled(&layout) && !LOCKED.swap(true, Ordering::SeqCst) {
                    window.set_visible(false);
                    close_wiki_popups(&webview);
                    let (l, p) = (layout.clone(), update_proxy.clone());
                    thread::spawn(move || unlock_flow(&l, &p));
                }
            }
            Event::UserEvent(UserEvent::Unlocked) => {
                LOCKED.store(false, Ordering::SeqCst);
                window.set_visible(true);
                window.set_focus();
            }
            Event::UserEvent(UserEvent::QuitApp) => {
                server.stop();
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::LockSetup(ok)) => {
                if ok {
                    let _ = fs::write(layout.support.join("lock-on"), "");
                    lock_items.require.set_checked(true);
                } else {
                    lock_items.require.set_checked(false);
                    thread::spawn(|| {
                        alert("The app lock was not turned on, because your identity couldn't be confirmed. Make sure your Mac has a login password (and Touch ID, if you use it), then try again.")
                    });
                }
            }
            Event::UserEvent(UserEvent::Menu(ev)) => match ev.id.0.as_str() {
                "userguide" => show_user_guide(),
                "quit" => {
                    server.stop();
                    *control_flow = ControlFlow::Exit;
                }
                "startupmenu" => {
                    if let Err(error) = open_startup_menu(&webview, &layout, &startup_page, &origin, &mut previous_page, &startup_token) {
                        alert(&format!("The startup menu could not be opened.\n\n{error}"));
                    }
                }
                "home" => {
                    previous_page = None;
                    startup_page.store(false, Ordering::SeqCst);
                    let _ = webview.load_url(&start_url(&layout, &origin));
                }
                "back" => { let _ = webview.evaluate_script("history.back()"); }
                "forward" => { let _ = webview.evaluate_script("history.forward()"); }
                "reload" => { let _ = webview.evaluate_script("location.reload()"); }
                "print" => { let _ = webview.print(); }
                "folder" => { let _ = Command::new("open").arg(&layout.wiki).spawn(); }
                "newwiki" => {
                    if let Err(e) = create_wiki_flow(&layout, &update_proxy, false, false) {
                        alert(&format!("The new wiki could not be started.\n\n{e:#}"));
                    }
                }
                "importwiki" => {
                    if let Err(e) = create_wiki_flow(&layout, &update_proxy, true, false) {
                        alert(&format!("The wiki import could not be started.\n\n{e:#}"));
                    }
                }
                "switchwiki" => {
                    if !LOCKED.load(Ordering::SeqCst) {
                        if let Err(error) = open_startup_menu(&webview, &layout, &startup_page, &origin, &mut previous_page, &startup_token) {
                            alert(&format!("The wiki chooser could not be opened.\n\n{error:#}"));
                        }
                    }
                }
                "renamewiki" => match choose_wiki_profile(&layout, WikiChooser::Rename) {
                    Ok(Some(profile)) => match prompt_wiki_rename(&profile) {
                        Ok(Some(name)) => {
                            let backups_root = if profile.id == DEFAULT_WIKI_ID {
                                Ok(None)
                            } else {
                                backup_root().map(Some)
                            };
                            match backups_root {
                                Ok(backups_root) => match rename_wiki_profile(
                                    &layout.support,
                                    &profile.id,
                                    &name,
                                    backups_root.as_deref(),
                                ) {
                                    Ok(renamed) => {
                                        if renamed.id == layout.profile_id {
                                            layout.profile_name = renamed.name.clone();
                                            window.set_title(&format!("{APP_NAME} — {}", layout.profile_name));
                                        }
                                        info(&format!("This wiki is now named \"{}\".", renamed.name));
                                    }
                                    Err(e) => alert(&format!("The wiki could not be renamed.\n\n{e:#}")),
                                },
                                Err(e) => alert(&format!("The wiki backup folder could not be located.\n\n{e:#}")),
                            }
                        }
                        Ok(None) => {}
                        Err(e) => alert(&format!("The wiki rename prompt could not be opened.\n\n{e:#}")),
                    },
                    Ok(None) => {}
                    Err(e) => alert(&format!("The wiki chooser could not be opened.\n\n{e:#}")),
                },
                "deletewiki" => match choose_wiki_profile(&layout, WikiChooser::Delete) {
                    Ok(Some(profile)) if profile.id == DEFAULT_WIKI_ID => {
                        alert("The built-in Default Wiki is protected and cannot be deleted.");
                    }
                    Ok(Some(profile)) if profile.id == layout.profile_id => {
                        alert("Switch to another wiki before deleting this one.");
                    }
                    Ok(Some(profile)) => match confirm_delete_wiki(&profile) {
                        Ok(true) => match delete_wiki_profile(&layout.support, &profile.id, &layout.profile_id) {
                            Ok(()) => info(&format!("\"{}\" was deleted. Its existing backup archives were kept.", profile.name)),
                            Err(e) => alert(&format!("The wiki could not be deleted.\n\n{e:#}")),
                        },
                        Ok(false) => {}
                        Err(e) => alert(&format!("The deletion confirmation could not be shown.\n\n{e:#}")),
                    },
                    Ok(None) => {}
                    Err(e) => alert(&format!("The wiki chooser could not be opened.\n\n{e:#}")),
                },
                "wikisfolder" => {
                    let _ = Command::new("open").arg(layout.support.join("wikis")).spawn();
                }
                "backup" => {
                    if backup_activity.is_some() || restore_activity.is_some() {
                        return;
                    }
                    let (l, p) = (layout.clone(), update_proxy.clone());
                    let id = file_activity.borrow_mut().next_id();
                    let message = file_activity.borrow_mut().set(id.clone(), format!("Saving a backup of “{}”…", layout.profile_name), true, false, None);
                    backup_activity = Some(id);
                    refresh_file_activity(&webview, &file_activity.borrow(), &message, &restoring);
                    thread::spawn(move || {
                        let result = backup(&l, "wiki-backup").map_err(|error| format!("{error:#}"));
                        let _ = p.send_event(UserEvent::ManualBackupFinished(result));
                    });
                }
                "search" => {
                    // Focus the wiki's search box; on pages without one (e.g. the setup wizard) open the search page.
                    let _ = webview.evaluate_script(SEARCH_ARCHIVE_SCRIPT);
                }
                "newnote" => {
                    let _ = update_proxy.send_event(UserEvent::QuickNote);
                }
                "todayjournal" => {
                    let _ = update_proxy.send_event(UserEvent::TodayJournal);
                }
                "hotkey" => {
                    let flag = layout.support.join("hotkey-off");
                    if flag.exists() {
                        let _ = fs::remove_file(&flag);
                        if let Some(m) = &hotkey_manager {
                            let _ = m.register(hotkey);
                        }
                        lock_items.hotkey.set_checked(true);
                    } else {
                        let _ = fs::write(&flag, "");
                        if let Some(m) = &hotkey_manager {
                            let _ = m.unregister(hotkey);
                        }
                        lock_items.hotkey.set_checked(false);
                    }
                }
                "lockrequire" => {
                    let flag = layout.support.join("lock-on");
                    if flag.exists() {
                        let _ = fs::remove_file(&flag);
                        lock_items.require.set_checked(false);
                    } else {
                        // Only turn it on after a successful test, so you can't lock yourself out.
                        lock_items.require.set_checked(false);
                        let (l, p) = (layout.clone(), update_proxy.clone());
                        thread::spawn(move || {
                            let ok = matches!(authenticate(&l, "Turn on the ArchiveWiki app lock"), AuthResult::Confirmed);
                            let _ = p.send_event(UserEvent::LockSetup(ok));
                        });
                    }
                }
                "locknow" => {
                    if lock_enabled(&layout) {
                        let _ = update_proxy.send_event(UserEvent::LockNow);
                    } else {
                        thread::spawn(|| info("Turn on \"Require Touch ID or Password\" in the File menu first."));
                    }
                }
                id if id.starts_with("appearance_") => {
                    let mode = &id["appearance_".len()..];
                    if matches!(mode, "system" | "light" | "dark") {
                        let _ = fs::write(layout.support.join("appearance"), mode);
                        for (m, item) in &lock_items.appearance {
                            item.set_checked(*m == mode);
                        }
                        let _ = webview.evaluate_script(&format!("document.documentElement.setAttribute('data-aw-theme','{mode}');"));
                    }
                }
                id if id.starts_with("page_size_") => {
                    if let Some(percent) = parse_page_size(&id["page_size_".len()..]) {
                        match webview.zoom(f64::from(percent) / 100.0) {
                            Ok(()) => {
                                for (size, item) in &lock_items.page_size {
                                    item.set_checked(*size == percent);
                                }
                                if let Err(error) = fs::write(&page_size_path, percent.to_string()) {
                                    alert(&format!("ArchiveWiki couldn't remember the page size: {error}"));
                                }
                            }
                            Err(error) => alert(&format!("ArchiveWiki couldn't change the page size: {error}")),
                        }
                    }
                }
                id if id.starts_with("idle") => {
                    if let Ok(mins) = id[4..].parse::<u32>() {
                        let _ = fs::write(layout.support.join("lock-idle"), mins.to_string());
                        for (m, item) in &lock_items.idle {
                            item.set_checked(*m == mins);
                        }
                    }
                }
                "snapshot" => {
                    let l = layout.clone();
                    thread::spawn(move || snapshot_flow(&l));
                }
                "verifysnap" => {
                    let l = layout.clone();
                    thread::spawn(move || verify_flow(&l, true));
                }
                "verifybackup" => {
                    let l = layout.clone();
                    thread::spawn(move || verify_flow(&l, false));
                }
                "backupstatus" => {
                    let l = layout.clone();
                    thread::spawn(move || backup_status_flow(&l));
                }
                "restore" => {
                    if backup_activity.is_some() || restore_activity.is_some() {
                        return;
                    }
                    restore_activity = Some(file_activity.borrow_mut().next_id());
                    let (l, p) = (layout.clone(), update_proxy.clone());
                    thread::spawn(move || {
                        let result = restore_flow(&l, |message| {
                            let _ = p.send_event(UserEvent::RestoreProgress(message));
                        }).map_err(|error| format!("{error:#}"));
                        let _ = p.send_event(UserEvent::RestoreSelected { profile_id: l.profile_id, result });
                    });
                }
                "autobackup" => {
                    let flag = layout.profile_root.join("backup-auto-off");
                    if flag.exists() {
                        let _ = fs::remove_file(&flag);
                        backup_item.set_checked(true);
                    } else {
                        let _ = fs::write(&flag, "");
                        backup_item.set_checked(false);
                    }
                }
                "checkupdate" => {
                    let (l, p) = (layout.clone(), update_proxy.clone());
                    thread::spawn(move || check_all(&l, &p, true));
                }
                "autocheck" => {
                    let flag = layout.support.join("update-auto-off");
                    if flag.exists() {
                        let _ = fs::remove_file(&flag);
                        auto_item.set_checked(true);
                    } else {
                        let _ = fs::write(&flag, "");
                        auto_item.set_checked(false);
                    }
                }
                _ => {}
            },
            Event::LoopDestroyed => server.stop(),
            _ => {}
        }
    });
}

fn main() {
    if let Err(e) = run() {
        alert(&format!("{e:#}"));
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        active_wiki_profile, app_action, app_path, delete_wiki_profile, initial_wiki_route,
        install_starter, journal_prompts_storage_key, pending_journal_prompt_storage_key,
        plugin_matches_hash_snapshot, profile_session_name, recent_pages_storage_key,
        release_asset_sha256_from_json, rename_wiki_profile, startup_action, startup_html, unique_path,
        validate_wiki_name, wiki_profiles, wiki_url_with_session_token, APP_UI_SCRIPT, WikiProfile,
    };

    /// A disposable profile only: no live wiki, backup location, or archived PHP is opened.
    fn preservation_restore_drill(zip: &std::path::Path, expect_checksums: bool) -> usize {
        use std::{fs, os::unix::fs::DirBuilderExt};
        let root = std::env::temp_dir().join(format!("archivewiki-restore-drill-{}", super::random_token()));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let _cleanup = Cleanup(root.clone());
        let stage = root.join("restore-stage");
        let verification = super::unpack_verified_archive(zip, &stage).unwrap();
        assert!(verification.ok(), "archive failed integrity checks");
        if expect_checksums {
            assert_eq!(verification.archive_checksum, Some(true));
            assert!(verification.manifest.as_ref().is_some_and(|manifest| manifest.ok()));
        }
        let expected = super::snapshot::list_files(&stage).unwrap().into_iter()
            .map(|file| {
                let hash = super::snapshot::sha256_file(&stage.join(&file)).unwrap();
                (file, hash)
            }).collect::<std::collections::BTreeMap<_, _>>();
        assert!(!expected.is_empty(), "archive contains no wiki files");

        // Replace intentionally different dummy data/config; both old roots must be preserved.
        let wiki = root.join("wiki");
        fs::create_dir_all(wiki.join("data")).unwrap();
        fs::create_dir_all(wiki.join("conf")).unwrap();
        fs::write(wiki.join("data/drill-sentinel.txt"), "old wiki data").unwrap();
        fs::write(wiki.join("conf/drill-sentinel.txt"), "old wiki settings").unwrap();
        let previous = root.join("restore-previous");
        super::archive::install_staged_restore(&wiki, &stage, &previous).unwrap();

        let actual = super::snapshot::list_files(&wiki).unwrap().into_iter()
            .map(|file| {
                let hash = super::snapshot::sha256_file(&wiki.join(&file)).unwrap();
                (file, hash)
            }).collect::<std::collections::BTreeMap<_, _>>();
        assert!(actual == expected, "restored file inventory or contents differ from the staged archive");
        assert_eq!(fs::read_to_string(previous.join("data/drill-sentinel.txt")).unwrap(), "old wiki data");
        assert_eq!(fs::read_to_string(previous.join("conf/drill-sentinel.txt")).unwrap(), "old wiki settings");
        assert!(!wiki.join("data/drill-sentinel.txt").exists());
        assert!(!super::archive::recover_interrupted_restore(&wiki, &previous).unwrap());
        actual.len()
    }

    #[test]
    fn new_backup_restores_the_verified_payload_and_previous_wiki_is_preserved() {
        use std::{fs, os::unix::fs::DirBuilderExt};
        let root = std::env::temp_dir().join(format!("archivewiki-backup-roundtrip-{}", super::random_token()));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let _cleanup = Cleanup(root.clone());
        let wiki = root.join("source");
        let payload = [
            ("data/pages/start.txt", "saved notes"),
            ("data/attic/start.1700000000.txt", "original notes"),
            ("data/media/photo.dat", "media bytes"),
            ("data/cache/a/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.draft", "recoverable draft"),
            ("data/cache/b/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb.aw-drafts", "draft index"),
            ("conf/local.php", "<?php // test settings"),
        ];
        for (path, value) in payload {
            let target = wiki.join(path);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::write(target, value).unwrap();
        }
        fs::write(wiki.join("data/cache/a/disposable.cache"), "regenerable cache").unwrap();
        let requested = root.join("new-backup.zip");
        let metadata = |n| format!("ArchiveWiki test backup: {n} files");
        let (zip, count) = super::preservation::create_archive_with_lock(
            &wiki, &requested, Some(&metadata), &root.join("preservation.lock")
        ).unwrap();
        assert_eq!(count, payload.len());
        assert_eq!(preservation_restore_drill(&zip, true), payload.len());

        // A failed external checksum must stop before any destination is installed.
        fs::write(zip.with_file_name("new-backup.zip.sha256"), format!("{}  new-backup.zip\n", "0".repeat(64))).unwrap();
        assert!(super::unpack_verified_archive(&zip, &root.join("corrupt-stage")).is_err());
        assert!(!root.join("corrupt-stage").exists());
    }

    #[test]
    #[ignore = "requires an explicitly selected trusted local backup; never reads the live wiki"]
    fn trusted_local_backup_restore_drill() {
        let zip = std::env::var_os("ARCHIVEWIKI_DRILL_ZIP").expect("select a trusted ZIP with ARCHIVEWIKI_DRILL_ZIP");
        let path = std::path::PathBuf::from(zip);
        let expect_checksums = std::env::var_os("ARCHIVEWIKI_DRILL_REQUIRE_CHECKSUMS").is_some();
        let count = preservation_restore_drill(&path, expect_checksums);
        println!("Disposable restore drill: all {count} archived wiki files matched; previous test data and configuration preserved.");
    }

    #[test]
    #[ignore = "requires an explicitly selected trusted local wiki; run with that wiki closed or idle"]
    fn trusted_local_wiki_backup_restore_drill() {
        use std::{fs, os::unix::fs::DirBuilderExt};
        let wiki = std::path::PathBuf::from(std::env::var_os("ARCHIVEWIKI_DRILL_WIKI").expect("select a trusted wiki directory"));
        let root = std::env::temp_dir().join(format!("archivewiki-source-drill-{}", super::random_token()));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let _cleanup = Cleanup(root.clone());
        let about = |n| format!("Temporary ArchiveWiki backup-and-restore drill: {n} files");
        let (zip, count) = super::preservation::create_archive_with_lock(
            &wiki, &root.join("drill.zip"), Some(&about), &root.join("capture.lock")
        ).unwrap();
        assert_eq!(preservation_restore_drill(&zip, true), count);
        println!("Disposable backup and restore drill: {count} wiki files captured and matched; checksums verified; prior test data preserved.");
    }

    #[test]
    fn verified_backup_pairs_are_not_renamed_independently() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("archivewiki-verified-rename-{}", super::random_token()));
        let old = root.join("old");
        let new = root.join("new");
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        fs::write(old.join("backup.zip"), b"new archive").unwrap();
        fs::write(old.join("backup.zip.sha256"), b"checksum for backup.zip").unwrap();
        fs::write(new.join("backup.zip"), b"existing archive").unwrap();
        assert!(super::move_backup_directory(&old, &new).is_err());
        assert_eq!(fs::read(old.join("backup.zip")).unwrap(), b"new archive");
        assert_eq!(fs::read(old.join("backup.zip.sha256")).unwrap(), b"checksum for backup.zip");
        assert_eq!(fs::read(new.join("backup.zip")).unwrap(), b"existing archive");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn study_note_upgrade_refreshes_only_the_stock_template() {
        let root = std::env::temp_dir().join(format!("archivewiki-study-notes-{}", super::random_token()));
        let original = include_str!("starter/legacy/bible_notes_entry_template_v40.txt");
        let updated = include_str!("starter/bible/notes/entry/_template.txt");
        let customized = format!("{original}\nA personal template prompt.\n");
        let entries = "data/pages/bible/notes/entry";

        for (name, template, expected) in [("stock", original, updated), ("custom", customized.as_str(), customized.as_str())] {
            let wiki = root.join(name);
            std::fs::create_dir_all(wiki.join(entries)).unwrap();
            std::fs::write(wiki.join(".archivewiki-starter"), "40").unwrap();
            std::fs::write(wiki.join(entries).join("_template.txt"), template).unwrap();
            std::fs::write(wiki.join(entries).join("saved.txt"), "An existing study note.").unwrap();

            install_starter(&wiki).unwrap();

            assert_eq!(std::fs::read_to_string(wiki.join(entries).join("_template.txt")).unwrap(), expected);
            assert_eq!(std::fs::read_to_string(wiki.join(entries).join("saved.txt")).unwrap(), "An existing study note.");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bible_help_upgrade_preserves_custom_landing_pages() {
        let root = std::env::temp_dir().join(format!("archivewiki-bible-help-{}", super::random_token()));
        let pages = [
            ("data/pages/bible/start.txt", include_str!("starter/legacy/bible_study_start_v41.txt"), include_str!("starter/bible/start.txt")),
            ("data/pages/bible/notes/start.txt", include_str!("starter/legacy/bible_study_notes_start_v41.txt"), include_str!("starter/bible/notes/start.txt")),
        ];

        for (name, customized) in [("stock", false), ("custom", true)] {
            let wiki = root.join(name);
            for (path, previous, _) in pages {
                let page = wiki.join(path);
                std::fs::create_dir_all(page.parent().unwrap()).unwrap();
                let content = if customized { format!("{previous}\nMy reference list.\n") } else { previous.to_owned() };
                std::fs::write(page, content).unwrap();
            }
            std::fs::write(wiki.join(".archivewiki-starter"), "41").unwrap();

            install_starter(&wiki).unwrap();

            for (path, previous, refreshed) in pages {
                let expected = if customized {
                    format!("{previous}\nMy reference list.\n")
                        .replace("[[bible:start|WEB Bible]]", "[[bible:start|WEB Study Bible]]")
                } else {
                    refreshed.to_owned()
                };
                assert_eq!(std::fs::read_to_string(wiki.join(path)).unwrap(), expected);
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bible_reader_help_upgrade_refreshes_only_the_stock_guide() {
        let root = std::env::temp_dir().join(format!("archivewiki-bible-reader-help-{}", super::random_token()));
        let stock_guide = include_str!("starter/legacy/bible_study_start_v42.txt");
        let refreshed_guide = include_str!("starter/bible/start.txt");
        let custom_guide = format!("{stock_guide}\nMy reference list.\n");

        for (name, original, expected) in [
            ("stock", Some(stock_guide), Some(refreshed_guide)),
            ("custom", Some(custom_guide.as_str()), Some(custom_guide.as_str())),
            ("deleted", None, None),
        ] {
            let wiki = root.join(name);
            let guide = wiki.join("data/pages/bible/start.txt");
            let unrelated = wiki.join("data/pages/genealogy/chart.txt");
            std::fs::create_dir_all(guide.parent().unwrap()).unwrap();
            std::fs::create_dir_all(unrelated.parent().unwrap()).unwrap();
            if let Some(original) = original {
                std::fs::write(&guide, original).unwrap();
            }
            std::fs::write(&unrelated, "My recreated chart page.").unwrap();
            std::fs::write(wiki.join(".archivewiki-starter"), "42").unwrap();

            install_starter(&wiki).unwrap();

            match expected {
                Some(expected) => assert_eq!(std::fs::read_to_string(&guide).unwrap(), expected),
                None => assert!(!guide.exists()),
            }
            assert_eq!(std::fs::read_to_string(&unrelated).unwrap(), "My recreated chart page.");
            assert_eq!(std::fs::read_to_string(wiki.join(".archivewiki-starter")).unwrap(), super::STARTER_VERSION.to_string());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn web_study_bible_upgrade_renames_stock_labels_at_the_same_page_ids() {
        let wiki = std::env::temp_dir().join(format!("archivewiki-bible-name-{}", super::random_token()));
        let old_link = "[[bible:start|WEB Bible]]";
        let new_link = "[[bible:start|WEB Study Bible]]";
        let pages = [
            ("start.txt", include_str!("starter/start.txt")),
            ("sidebar.txt", include_str!("starter/sidebar.txt")),
            ("bible/start.txt", include_str!("starter/bible/start.txt")),
            ("bible/john/3.txt", include_str!("starter/bible/john/3.txt")),
            ("bible/tobit/start.txt", include_str!("starter/bible/tobit/start.txt")),
            ("bible/notes/start.txt", include_str!("starter/bible/notes/start.txt")),
        ];
        let root = wiki.join("data/pages");
        for (relative, renamed) in pages {
            let page = root.join(relative);
            std::fs::create_dir_all(page.parent().unwrap()).unwrap();
            let original = renamed.replace(new_link, old_link)
                .replacen("====== WEB Study Bible ======", "====== World English Bible ======", 1);
            assert_ne!(original, renamed);
            std::fs::write(page, original).unwrap();
        }
        let custom_chapter = root.join("bible/john/4.txt");
        let custom_text = format!("{old_link}\n\nMy study outline.\n");
        std::fs::write(&custom_chapter, &custom_text).unwrap();
        let note = root.join("bible/notes/entry/saved.txt");
        std::fs::create_dir_all(note.parent().unwrap()).unwrap();
        std::fs::write(&note, old_link).unwrap();
        std::fs::write(wiki.join(".archivewiki-starter"), "43").unwrap();

        install_starter(&wiki).unwrap();

        for (relative, renamed) in pages {
            assert_eq!(std::fs::read_to_string(root.join(relative)).unwrap(), renamed);
        }
        assert_eq!(std::fs::read_to_string(custom_chapter).unwrap(), custom_text.replace(old_link, new_link));
        assert_eq!(std::fs::read_to_string(note).unwrap(), old_link);
        assert!(!root.join("bible/john/5.txt").exists());
        std::fs::remove_dir_all(wiki).unwrap();
    }

    #[test]
    fn interrupted_restore_health_check_rolls_back_both_roots_and_retains_replacement() {
        let root = std::env::temp_dir().join(format!("archivewiki-restore-health-{}", super::random_token()));
        let wiki = root.join("wiki");
        let stage = root.join("restore-stage");
        let previous = root.join("restore-previous");
        for (tree, text) in [(&wiki, "original"), (&stage, "replacement")] {
            for top in ["data", "conf"] {
                std::fs::create_dir_all(tree.join(top)).unwrap();
                std::fs::write(tree.join(top).join("content.txt"), text).unwrap();
            }
        }
        super::mark_restore_pending(&stage).unwrap();
        super::install_staged_restore(&wiki, &stage, &previous).unwrap();
        assert!(super::restore_health_marker(&wiki).is_file());

        // Simulate a crash after the folder exchange and before health commit.
        super::recover_profile_restore(&wiki, &root).unwrap();
        for top in ["data", "conf"] {
            assert_eq!(std::fs::read_to_string(wiki.join(top).join("content.txt")).unwrap(), "original");
            assert_eq!(std::fs::read_to_string(root.join("restore-failed").join(top).join("content.txt")).unwrap(), "replacement");
        }
        assert!(!super::restore_health_marker(&wiki).exists());
        super::recover_profile_restore(&wiki, &root).unwrap();
        assert_eq!(std::fs::read_to_string(wiki.join("data/content.txt")).unwrap(), "original");

        // After a successful health check, startup does not roll back.
        for top in ["data", "conf"] {
            std::fs::create_dir_all(stage.join(top)).unwrap();
            std::fs::write(stage.join(top).join("content.txt"), "healthy replacement").unwrap();
        }
        super::mark_restore_pending(&stage).unwrap();
        super::install_staged_restore(&wiki, &stage, &previous).unwrap();
        super::commit_restore_health(&wiki).unwrap();
        super::recover_profile_restore(&wiki, &root).unwrap();
        assert_eq!(std::fs::read_to_string(wiki.join("data/content.txt")).unwrap(), "healthy replacement");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interrupted_php_runtime_update_preserves_the_exact_previous_binary() {
        let root = std::env::temp_dir().join(format!("archivewiki-php-recovery-{}", super::random_token()));
        std::fs::create_dir(&root).unwrap();
        let live = root.join("php");
        let previous = root.join("php.prev");
        let marker = root.join(super::PHP_UPDATE_PENDING);
        std::fs::write(&live, "working runtime").unwrap();
        std::fs::write(&previous, "unrelated earlier version").unwrap();
        let digest = super::snapshot::sha256_file(&live).unwrap();
        std::fs::write(&marker, &digest).unwrap();
        // Interrupted before changing the original runtime: ignore stale php.prev.
        super::recover_php_update(&root).unwrap();
        assert_eq!(std::fs::read_to_string(&live).unwrap(), "working runtime");
        assert!(!marker.exists());
        // Interrupted after swapping a candidate but before successful health check.
        std::fs::write(&marker, &digest).unwrap();
        std::fs::rename(&live, &previous).unwrap();
        std::fs::write(&live, "new unverified runtime").unwrap();
        super::recover_php_update(&root).unwrap();
        assert_eq!(std::fs::read_to_string(&live).unwrap(), "working runtime");
        assert!(!marker.exists());
        super::recover_php_update(&root).unwrap();
        assert_eq!(std::fs::read_to_string(&live).unwrap(), "working runtime");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bundled_php_replacement_is_atomic_and_preserves_a_failed_or_newer_runtime() {
        let root = std::env::temp_dir().join(format!("archivewiki-bundle-php-{}", super::random_token()));
        std::fs::create_dir(&root).unwrap();
        let bundled = root.join("bundled");
        let installed = root.join("php");
        std::fs::write(&bundled, "new binary").unwrap();
        std::fs::write(&installed, "previous runtime").unwrap();

        let error = super::replace_bundled_php(&bundled, &installed, |candidate| {
            assert_eq!(std::fs::read_to_string(candidate).unwrap(), "new binary");
            anyhow::bail!("validation failed")
        }).unwrap_err();
        assert!(error.to_string().contains("validation failed"));
        assert_eq!(std::fs::read_to_string(&installed).unwrap(), "previous runtime");
        super::replace_bundled_php(&bundled, &installed, |_| Ok(false)).unwrap();
        assert_eq!(std::fs::read_to_string(&installed).unwrap(), "previous runtime");
        super::replace_bundled_php(&bundled, &installed, |_| Ok(true)).unwrap();
        assert_eq!(std::fs::read_to_string(&installed).unwrap(), "new binary");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_new_bundle_must_be_staged_and_unfinished_wiki_setup_is_retained() {
        let root = std::env::temp_dir().join(format!("archivewiki-bundle-wiki-{}", super::random_token()));
        let wiki = root.join("wiki");
        let candidate = root.join("wiki-update-next");
        let bundle = root.join("bundle");
        for folder in [&wiki, &bundle] {
            std::fs::create_dir_all(folder.join("data/pages")).unwrap();
            std::fs::write(folder.join("install.php"), "setup").unwrap();
        }
        std::fs::write(wiki.join("doku.php"), "old engine").unwrap();
        std::fs::write(wiki.join("VERSION"), "2026-07-14c").unwrap();
        std::fs::write(wiki.join("data/pages/custom.txt"), "user content").unwrap();
        std::fs::write(bundle.join("doku.php"), "new engine").unwrap();
        std::fs::write(bundle.join("VERSION"), "2026-07-14d").unwrap();

        assert!(super::bundled_wiki_update_required(&bundle, &wiki));
        assert!(super::sync_wiki(&bundle, &wiki).is_err());
        assert_eq!(std::fs::read_to_string(wiki.join("doku.php")).unwrap(), "old engine");
        super::stage_wiki_update(&wiki, &candidate, &bundle).unwrap();
        assert!(candidate.join("install.php").is_file());
        assert_eq!(std::fs::read_to_string(candidate.join("data/pages/custom.txt")).unwrap(), "user content");
        assert!(!super::bundled_wiki_update_required(&bundle, &candidate));
        super::activate_wiki_update(&wiki, &candidate, || Ok(())).unwrap();
        assert_eq!(std::fs::read_to_string(wiki.join("VERSION")).unwrap(), "2026-07-14d");
        assert!(wiki.join("install.php").is_file());
        assert!(!wiki.join(super::PENDING_WIKI_UPDATE).exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stale_runtime_identification_refuses_invalid_and_unrelated_processes() {
        let unrelated = std::path::Path::new("/definitely/not/the/managed/php");
        assert!(!super::stale_runtime_process(0, unrelated));
        assert!(!super::stale_runtime_process(-1, unrelated));
        assert!(!super::stale_runtime_process(std::process::id() as i32, unrelated));
    }

    #[test]
    fn release_engine_version_rejects_unexpected_suffix_or_path() {
        assert!(super::valid_version("2026-07-14d"));
        assert!(super::valid_version("2026-07-14"));
        assert!(!super::valid_version("2026-07-14/other"));
        assert!(!super::valid_version("2026-07-14dd"));
        assert!(!super::valid_version("2026-07-14!"));
        assert_eq!(super::pre_update_backup_prefix("2026-07-14d \"Mort\""), "pre-update-2026-07-14d");
        assert_eq!(super::pre_update_backup_prefix("2026-07-14/../other"), "pre-update-unknown");
    }

    #[test]
    fn unhealthy_dokuwiki_update_restores_the_original_tree() {
        let root = std::env::temp_dir().join(format!("archivewiki-update-{}", super::random_token()));
        let wiki = root.join("wiki");
        let candidate = root.join("candidate");
        let release = root.join("release");
        std::fs::create_dir_all(wiki.join("conf")).unwrap();
        std::fs::create_dir_all(wiki.join("data/pages")).unwrap();
        std::fs::create_dir_all(release.join("data/pages")).unwrap();
        std::fs::write(wiki.join("doku.php"), "old PHP").unwrap();
        std::fs::write(wiki.join("conf/local.php"), "local settings").unwrap();
        std::fs::write(wiki.join("data/pages/start.txt"), "edited page").unwrap();
        std::fs::write(wiki.join("obsolete.php"), "old file").unwrap();
        std::fs::write(release.join("VERSION"), "2026-07-14c").unwrap();
        std::fs::write(release.join("doku.php"), "new PHP").unwrap();
        std::fs::write(release.join("added.php"), "new file").unwrap();
        std::fs::write(release.join("data/pages/start.txt"), "stock page").unwrap();
        std::fs::write(release.join("data/deleted.files"), "obsolete.php\nconf/local.php\n").unwrap();

        super::stage_wiki_update(&wiki, &candidate, &release).unwrap();
        let result = super::activate_wiki_update::<()>(&wiki, &candidate, || {
            assert_eq!(std::fs::read_to_string(wiki.join("doku.php")).unwrap(), "new PHP");
            assert!(wiki.join("added.php").is_file());
            assert!(!wiki.join("obsolete.php").exists());
            assert_eq!(std::fs::read_to_string(wiki.join("data/pages/start.txt")).unwrap(), "edited page");
            assert_eq!(std::fs::read_to_string(wiki.join("conf/local.php")).unwrap(), "local settings");
            anyhow::bail!("the wiki rejected the health check")
        });
        assert!(result.unwrap_err().to_string().contains("health check"));
        assert_eq!(std::fs::read_to_string(wiki.join("doku.php")).unwrap(), "old PHP");
        assert!(wiki.join("obsolete.php").is_file());
        assert!(!wiki.join("added.php").exists());
        assert!(!wiki.join(super::PENDING_WIKI_UPDATE).exists());

        super::stage_wiki_update(&wiki, &candidate, &release).unwrap();
        super::activate_wiki_update(&wiki, &candidate, || Ok(())).unwrap();
        super::recover_wiki_update(&wiki, &candidate).unwrap();
        assert_eq!(std::fs::read_to_string(wiki.join("doku.php")).unwrap(), "new PHP");
        assert!(!wiki.join(super::PENDING_WIKI_UPDATE).exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interrupted_dokuwiki_update_recovers_only_after_the_exchange() {
        let root = std::env::temp_dir().join(format!("archivewiki-update-{}", super::random_token()));
        let wiki = root.join("wiki");
        let candidate = root.join("candidate");
        std::fs::create_dir_all(&wiki).unwrap();
        std::fs::create_dir_all(&candidate).unwrap();
        std::fs::write(wiki.join("VERSION"), "old").unwrap();
        std::fs::write(candidate.join("VERSION"), "new").unwrap();
        std::fs::write(candidate.join(super::PENDING_WIKI_UPDATE), "").unwrap();

        super::recover_wiki_update(&wiki, &candidate).unwrap();
        assert_eq!(std::fs::read_to_string(wiki.join("VERSION")).unwrap(), "old");
        super::exchange_wiki_trees(&wiki, &candidate).unwrap();
        assert_eq!(std::fs::read_to_string(wiki.join("VERSION")).unwrap(), "new");
        super::recover_wiki_update(&wiki, &candidate).unwrap();
        assert_eq!(std::fs::read_to_string(wiki.join("VERSION")).unwrap(), "old");
        super::recover_wiki_update(&wiki, &candidate).unwrap();
        assert_eq!(std::fs::read_to_string(wiki.join("VERSION")).unwrap(), "old");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn theme_upgrade_replaces_app_css_and_preserves_user_styles() {
        let legacy_v11 = super::legacy_theme_css_v11().replace(
            "box-sizing: border-box;\n    width: 20em;\n    max-width: 100%;",
            "width: min(20em, 100%);",
        );
        let accumulated_themes = super::LEGACY_THEME_CSS
            .split(super::THEME_SNAPSHOT_SEPARATOR)
            .collect::<Vec<_>>()
            .join("\n");
        let existing = format!(
            "/* User CSS before the app theme */\n{0}\n{1}\n{2}\n{3}\n{4}\n/* User CSS after the app theme */",
            legacy_v11,
            super::legacy_theme_css_v11(),
            super::legacy_theme_css_v12(),
            accumulated_themes,
            super::HOME_ACTION_CARDS_CSS
        );
        let updated = super::update_theme_css(&existing);
        assert!(updated.contains("/* User CSS before the app theme */"));
        assert!(updated.contains("/* User CSS after the app theme */"));
        assert!(!updated.contains("width: min(20em, 100%);"));
        assert_eq!(updated.matches(super::THEME_CSS).count(), 1);
        assert!(!updated.contains("--aw-dos-blue"));
        assert!(!updated.contains("ArchiveWiki home action cards"));
        assert_eq!(super::update_theme_css(&updated), updated);
        assert!(!updated.contains("#dw__toc {\n  display: none !important;"));
        assert!(updated.contains("details#dw__toc {"));
    }

    #[test]
    fn branding_upgrade_keeps_user_css_and_restores_optional_contents() {
        let support = std::env::temp_dir().join(format!("archivewiki-branding-toc-{}", super::random_token()));
        let wiki = support.join("wiki");
        std::fs::create_dir_all(wiki.join("conf")).unwrap();
        let old_theme = super::LEGACY_THEME_CSS.split(super::THEME_SNAPSHOT_SEPARATOR).last().unwrap();
        std::fs::write(wiki.join("conf/userstyle.css"), format!("{old_theme}\n/* Keep this user style. */\n")).unwrap();
        std::fs::write(wiki.join(".archivewiki-branding"), "24").unwrap();

        super::install_branding(&wiki);

        let css = std::fs::read_to_string(wiki.join("conf/userstyle.css")).unwrap();
        assert!(css.contains("/* Keep this user style. */"));
        assert!(!css.contains("#dw__toc {\n  display: none !important;"));
        assert_eq!(css.matches("details#dw__toc {").count(), 1);
        assert_eq!(std::fs::read_to_string(wiki.join(".archivewiki-branding")).unwrap(), super::BRANDING_VERSION.to_string());
        let media = wiki.join("data/media/wiki");
        assert_eq!(std::fs::read(media.join("logo.png")).unwrap(), super::LOGO_PNG);
        assert_eq!(std::fs::read(media.join("logo_dark.png")).unwrap(), super::LOGO_DARK_PNG);
        std::fs::remove_dir_all(support).unwrap();
    }

    #[test]
    fn branding_assets_upgrade_previous_art_and_preserve_custom_files() {
        let support = std::env::temp_dir().join(format!("archivewiki-branding-assets-{}", super::random_token()));
        std::fs::create_dir_all(&support).unwrap();
        let previous = support.join("previous.png");
        let custom = support.join("custom.png");
        std::fs::write(&previous, b"previous ArchiveWiki artwork").unwrap();
        std::fs::write(&custom, b"user artwork").unwrap();
        let previous_sha256 = super::snapshot::sha256_file(&previous).unwrap();

        let recognized_digests = ["older known artwork", previous_sha256.as_str()];
        super::install_branding_asset(&previous, b"new DOS artwork", &recognized_digests);
        super::install_branding_asset(&custom, b"new DOS artwork", &recognized_digests);

        assert_eq!(std::fs::read(previous).unwrap(), b"new DOS artwork");
        assert_eq!(std::fs::read(custom).unwrap(), b"user artwork");
        std::fs::remove_dir_all(support).unwrap();
    }

    #[test]
    fn theme_cache_seed_preserves_template_settings_and_is_versioned() {
        let existing = "[stylesheets]\nlocal.css = screen\n";
        let seeded = super::theme_cache_seed_content(existing, 11);
        assert!(seeded.starts_with(existing));
        assert!(seeded.contains("; ArchiveWiki theme cache revision 11"));
        assert_eq!(super::theme_cache_seed_content(&seeded, 11), seeded);
        assert!(super::theme_cache_seed_content(&seeded, 12).contains("; ArchiveWiki theme cache revision 12"));
    }

    #[test]
    fn genealogy_plugin_upgrade_snapshot_rejects_edits_and_extra_files() {
        let dir = std::env::temp_dir().join(format!("archivewiki-plugin-snapshot-{}", super::random_token()));
        std::fs::create_dir_all(&dir).unwrap();
        let plugin = dir.join("plugin.php");
        std::fs::write(&plugin, "<?php echo 'bundled';").unwrap();
        let digest = super::snapshot::sha256_file(&plugin).unwrap();
        let snapshot = [("plugin.php", digest.as_str())];
        let mut files = Vec::new();
        assert!(super::collect_plugin_files(&dir, &dir, &mut files));
        files.sort();
        assert!(plugin_matches_hash_snapshot(&dir, &files, &snapshot));

        std::fs::write(&plugin, "<?php echo 'customized';").unwrap();
        assert!(!plugin_matches_hash_snapshot(&dir, &files, &snapshot));
        std::fs::write(&plugin, "<?php echo 'bundled';").unwrap();
        std::fs::write(dir.join("custom.php"), "<?php").unwrap();
        files.clear();
        assert!(super::collect_plugin_files(&dir, &dir, &mut files));
        files.sort();
        assert!(!plugin_matches_hash_snapshot(&dir, &files, &snapshot));

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bundled_awgenealogy_matches_its_upgrade_snapshot() {
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/plugins/awgenealogy");
        let mut files = Vec::new();
        assert!(super::collect_plugin_files(&source, &source, &mut files));
        files.sort();
        assert!(plugin_matches_hash_snapshot(
            &source,
            &files,
            super::AWGENEALOGY_V11_HASHES
        ));
    }

    #[test]
    fn awportfolio_plugin_upgrade_replaces_only_the_original_plugin() {
        let root = std::env::temp_dir().join(format!("archivewiki-awportfolio-upgrade-{}", super::random_token()));
        let source = root.join("bundle/awportfolio");
        let plugin_root = root.join("wiki/lib/plugins");
        std::fs::create_dir_all(source.join("syntax")).unwrap();
        std::fs::write(
            source.join("plugin.info.txt"),
            include_str!("../vendor/plugins/awportfolio/plugin.info.txt"),
        )
        .unwrap();
        std::fs::write(
            source.join("syntax/records.php"),
            include_str!("../vendor/plugins/awportfolio/syntax/records.php"),
        )
        .unwrap();

        for (version, snapshot) in [
            ("v1", super::AWPORTFOLIO_V1_FILES),
            ("v2", super::AWPORTFOLIO_V2_FILES),
            ("v3", super::AWPORTFOLIO_V3_FILES),
            ("v4", super::AWPORTFOLIO_V4_FILES),
        ] {
            let original = plugin_root.join(format!("awportfolio-{version}"));
            std::fs::create_dir_all(&original).unwrap();
            for (path, contents) in snapshot {
                let path = original.join(path);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, contents).unwrap();
            }
            super::upgrade_unmodified_awportfolio(&source, &original, &plugin_root);
            assert_eq!(
                std::fs::read(original.join("syntax/records.php")).unwrap(),
                std::fs::read(source.join("syntax/records.php")).unwrap(),
            );
            assert!(!original.join("syntax/residential.php").exists());
        }

        let customized = plugin_root.join("awportfolio-customized");
        std::fs::create_dir_all(customized.join("syntax")).unwrap();
        for (path, contents) in super::AWPORTFOLIO_V3_FILES {
            let path = customized.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
        std::fs::write(
            customized.join("syntax/records.php"),
            format!("{}\n// customized locally\n", include_str!("starter/legacy/awportfolio_v3/syntax/records.php")),
        )
        .unwrap();
        super::upgrade_unmodified_awportfolio(&source, &customized, &plugin_root);
        assert!(std::fs::read_to_string(customized.join("syntax/records.php"))
            .unwrap()
            .contains("// customized locally"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unique_path_keeps_existing_backup_intact() {
        let dir = std::env::temp_dir().join(format!("archivewiki-unique-path-{}", super::random_token()));
        std::fs::create_dir(&dir).unwrap();
        let original = dir.join("backup.zip");
        std::fs::write(&original, b"existing backup").unwrap();

        let next = unique_path(original.clone());
        assert_eq!(next.file_name().unwrap().to_string_lossy(), "backup (1).zip");
        assert_eq!(std::fs::read(&original).unwrap(), b"existing backup");
        assert!(!next.exists());

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn app_navigation_accepts_only_the_exact_loopback_origin() {
        let origin = "http://127.0.0.1:47631";
        assert_eq!(
            app_path(origin, "http://127.0.0.1:47631/lib/exe/mediamanager.php?ns=wiki"),
            Some("/lib/exe/mediamanager.php?ns=wiki")
        );
        assert_eq!(app_path(origin, "http://127.0.0.1:47631"), Some(""));
        assert!(app_path(origin, "http://127.0.0.1:47631.evil.test/path").is_none());
        assert!(app_path(origin, "http://127.0.0.1:47632/path").is_none());
        assert!(app_path(origin, "https://example.com/").is_none());
    }

    #[test]
    fn reads_expected_digest_for_named_release_asset() {
        let json = r#"{"assets":[{"name":"php.tgz","digest":"sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]}"#;
        assert_eq!(
            release_asset_sha256_from_json(json, "php.tgz").unwrap(),
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        );
    }

    #[test]
    fn rejects_release_assets_without_sha256_metadata() {
        let json = r#"{"assets":[{"name":"php.tgz","digest":null}]}"#;
        assert!(release_asset_sha256_from_json(json, "php.tgz").is_err());
    }

    #[test]
    fn wiki_names_are_trimmed_and_cannot_escape_profile_directories() {
        assert_eq!(validate_wiki_name("  Family Archive  ").unwrap(), "Family Archive");
        assert!(validate_wiki_name("").is_err());
        assert!(validate_wiki_name("../Outside").is_err());
        assert!(validate_wiki_name("Family/Archive").is_err());
        assert!(validate_wiki_name("x".repeat(65).as_str()).is_err());
    }

    #[test]
    fn wiki_profiles_use_distinct_dokuwiki_sessions_without_changing_the_default() {
        assert_eq!(profile_session_name("default").unwrap(), None);
        assert_ne!(
            profile_session_name("wiki-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").unwrap(),
            profile_session_name("wiki-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb").unwrap()
        );
    }

    #[test]
    fn renaming_a_wiki_updates_its_backup_folder_and_keeps_backups() {
        let support = std::env::temp_dir().join(format!("archivewiki-rename-{}", super::random_token()));
        let backups = support.join("backups");
        let profile_id = format!("wiki-{}", "a".repeat(32));
        let profile_root = support.join("wikis").join(&profile_id);
        std::fs::create_dir_all(profile_root.join("wiki")).unwrap();
        std::fs::write(profile_root.join("wiki").join("doku.php"), "<?php").unwrap();
        std::fs::write(profile_root.join("name"), "Research").unwrap();
        let old_backup_dir = backups.join(super::profile_folder_name_for("Research", &profile_id));
        std::fs::create_dir_all(&old_backup_dir).unwrap();
        std::fs::write(old_backup_dir.join("wiki-backup.zip"), b"keep this backup").unwrap();
        let new_backup_dir = backups.join(super::profile_folder_name_for("Field Notes", &profile_id));
        std::fs::create_dir_all(&new_backup_dir).unwrap();
        std::fs::write(new_backup_dir.join("wiki-backup.zip"), b"keep the other backup").unwrap();
        let other_id = format!("wiki-{}", "c".repeat(32));
        let other_root = support.join("wikis").join(&other_id);
        std::fs::create_dir_all(other_root.join("wiki")).unwrap();
        std::fs::write(other_root.join("wiki").join("doku.php"), "<?php").unwrap();
        std::fs::write(other_root.join("name"), "Planning").unwrap();

        assert!(rename_wiki_profile(&support, &profile_id, "planning", Some(&backups)).is_err());
        let renamed = rename_wiki_profile(&support, &profile_id, "Field Notes", Some(&backups)).unwrap();
        assert_eq!(renamed.name, "Field Notes");
        assert_eq!(std::fs::read_to_string(profile_root.join("name")).unwrap(), "Field Notes");
        assert!(!old_backup_dir.exists());
        assert_eq!(std::fs::read(new_backup_dir.join("wiki-backup.zip")).unwrap(), b"keep the other backup");
        assert_eq!(std::fs::read(new_backup_dir.join("wiki-backup (1).zip")).unwrap(), b"keep this backup");
        assert!(rename_wiki_profile(&support, &profile_id, "field notes", Some(&backups)).is_ok());

        std::fs::remove_dir_all(support).unwrap();
    }

    #[test]
    fn deleting_a_wiki_protects_the_default_and_active_profiles_and_keeps_backups() {
        let support = std::env::temp_dir().join(format!("archivewiki-delete-{}", super::random_token()));
        let profile_id = format!("wiki-{}", "b".repeat(32));
        let profile_root = support.join("wikis").join(&profile_id);
        std::fs::create_dir_all(profile_root.join("wiki")).unwrap();
        std::fs::write(profile_root.join("wiki").join("doku.php"), "<?php").unwrap();
        std::fs::write(profile_root.join("name"), "Temporary").unwrap();
        let backup_dir = support.join("backups").join("Temporary backup");
        std::fs::create_dir_all(&backup_dir).unwrap();
        std::fs::write(backup_dir.join("archive.zip"), b"keep this backup").unwrap();

        assert!(delete_wiki_profile(&support, "default", &profile_id).is_err());
        assert!(delete_wiki_profile(&support, &profile_id, &profile_id).is_err());
        assert!(delete_wiki_profile(&support, &profile_id, "default").is_ok());
        assert!(!profile_root.exists());
        assert_eq!(std::fs::read(backup_dir.join("archive.zip")).unwrap(), b"keep this backup");

        std::fs::remove_dir_all(support).unwrap();
    }

    #[test]
    fn recent_pages_keep_the_default_key_and_are_namespaced_for_other_wikis() {
        assert_eq!(recent_pages_storage_key("default"), "archivewiki.recent-pages");
        assert_eq!(
            recent_pages_storage_key("wiki-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
            "archivewiki.recent-pages.wiki-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        );
    }

    #[test]
    fn journal_prompts_are_kept_separate_for_each_wiki() {
        assert_eq!(journal_prompts_storage_key("default"), "archivewiki.journal-prompts");
        assert_eq!(
            journal_prompts_storage_key("wiki-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
            "archivewiki.journal-prompts.wiki-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        );
        assert_eq!(
            pending_journal_prompt_storage_key("default"),
            "archivewiki.pending-journal-prompt"
        );
        assert!(APP_UI_SCRIPT.contains("What is one small moment from today worth remembering?"));
        assert!(APP_UI_SCRIPT.contains("Save prompt"));
        assert!(APP_UI_SCRIPT.contains("Prompt: "));
        assert!(APP_UI_SCRIPT.contains("title=\"Return to the Wiki Menu\""));
        assert!(APP_UI_SCRIPT.contains("archivewiki://startup/menu"));
        assert!(APP_UI_SCRIPT.contains("getElementById(\"wiki__text\")"));
        assert!(APP_UI_SCRIPT.contains("addForm.className = \"aw-dos-prompt-add\""));
        assert!(APP_UI_SCRIPT.contains("Add your own prompt"));
        assert!(APP_UI_SCRIPT.contains("Add a prompt after any writing in today's entry."));
        assert!(APP_UI_SCRIPT.contains("if (!window.location.pathname.endsWith(\"/doku.php\")) return;"));
        assert!(super::THEME_CSS.contains("#archivewiki-journal-prompts .aw-dos-prompt-add"));
        assert!(APP_UI_SCRIPT.contains("page.querySelector(\".wrap_aw-journal-actions\")"));
        assert!(APP_UI_SCRIPT.contains("No recent pages yet. Start with "));
        assert!(APP_UI_SCRIPT.contains("action_create_page"));
    }

    #[test]
    fn home_actions_route_to_native_controls() {
        assert!(matches!(
            app_action("/doku.php?id=archivewiki%3Aaction_create_page"),
            Some(super::UserEvent::FocusNewPage)
        ));
        assert!(matches!(
            app_action("/doku.php?id=archivewiki%3Aaction_search"),
            Some(super::UserEvent::SearchArchive)
        ));
        assert!(app_action("/doku.php?id=archivewiki%3Aunknown").is_none());
    }

    #[test]
    fn unchanged_v35_home_page_migrates_and_user_edits_are_preserved() {
        let support = std::env::temp_dir().join(format!("archivewiki-home-v35-{}", super::random_token()));
        let wiki = support.join("wiki");
        let pages = wiki.join("data/pages");
        std::fs::create_dir_all(&pages).unwrap();
        let home = pages.join("start.txt");
        std::fs::write(&home, include_str!("starter/legacy/start_v35.txt")).unwrap();
        std::fs::write(wiki.join(".archivewiki-starter"), "35").unwrap();

        install_starter(&wiki).unwrap();

        assert_eq!(std::fs::read_to_string(&home).unwrap(), include_str!("starter/start.txt"));
        assert_eq!(std::fs::read_to_string(wiki.join(".archivewiki-starter")).unwrap(), super::STARTER_VERSION.to_string());

        let customized = include_str!("starter/legacy/start_v35.txt").replace(
            "A place to keep what matters",
            "My personal Home",
        );
        std::fs::write(&home, &customized).unwrap();
        let update = [(
            "data/pages/start.txt",
            include_str!("starter/legacy/start_v35.txt"),
            include_str!("starter/start.txt"),
        )];
        assert_eq!(super::starter::replace_if_unchanged(&wiki, &update), 0);
        assert_eq!(std::fs::read_to_string(home).unwrap(), customized);
        std::fs::remove_dir_all(support).unwrap();
    }

    #[test]
    fn genealogy_upgrade_removes_customized_ancestor_chart_and_preserves_other_data() {
        let support = std::env::temp_dir().join(format!("archivewiki-genealogy-v36-{}", super::random_token()));
        let wiki = support.join("wiki");
        let pages = wiki.join("data/pages");
        let genealogy = pages.join("genealogy");
        std::fs::create_dir_all(genealogy.join("families")).unwrap();
        std::fs::write(
            genealogy.join("start.txt"),
            include_str!("starter/legacy/genealogy_start_v36.txt").replace(
                "Start with what you know.",
                "My custom Genealogy introduction.",
            ),
        )
        .unwrap();
        std::fs::write(
            genealogy.join("_template.txt"),
            super::GENEALOGY_TEMPLATE_V36,
        )
        .unwrap();
        std::fs::write(
            genealogy.join("families/start.txt"),
            include_str!("starter/legacy/genealogy_families_start_v36.txt"),
        )
        .unwrap();
        let saved_person = "<person>\nname: Parent\n</person>\n";
        std::fs::write(genealogy.join("parent.txt"), saved_person).unwrap();
        let saved_family = "<family>\ntitle: Existing family\nfather: genealogy:parent\n</family>\n";
        std::fs::write(genealogy.join("families/example.txt"), saved_family).unwrap();
        std::fs::write(genealogy.join("chart.txt"), "My customized ancestor chart\n").unwrap();
        std::fs::write(
            genealogy.join("chart_blank.txt"),
            "My customized printable chart\n",
        )
        .unwrap();
        std::fs::write(
            pages.join("start.txt"),
            include_str!("starter/start.txt").replace(
                "[[genealogy:start|Genealogy]]",
                "[[genealogy:start|Family history]]",
            ),
        )
        .unwrap();
        std::fs::write(
            pages.join("sidebar.txt"),
            include_str!("starter/sidebar.txt").replace(
                "[[genealogy:start|Genealogy]]",
                "[[genealogy:start|Family history]]",
            ),
        )
        .unwrap();
        std::fs::write(wiki.join(".archivewiki-starter"), "36").unwrap();

        install_starter(&wiki).unwrap();

        let start = std::fs::read_to_string(genealogy.join("start.txt")).unwrap();
        assert!(start.starts_with("====== Genealogy ======"));
        assert!(start.contains("My custom Genealogy introduction."));
        assert!(start.contains("[[genealogy:families:start|Open Family Group Sheets]]"));
        assert!(!start.contains("genealogy:chart"));
        let template = std::fs::read_to_string(genealogy.join("_template.txt")).unwrap();
        assert_eq!(template, include_str!("starter/genealogy_template.txt"));
        assert!(!template.contains("pedigree"));
        let family_groups = std::fs::read_to_string(genealogy.join("families/start.txt")).unwrap();
        assert!(family_groups.starts_with("====== Family Group Sheets ======"));
        assert!(family_groups.contains("one family unit or partnership per sheet"));
        assert!(std::fs::read_to_string(pages.join("start.txt"))
            .unwrap()
            .contains("[[genealogy:start|Genealogy]]"));
        assert!(std::fs::read_to_string(pages.join("sidebar.txt"))
            .unwrap()
            .contains("[[genealogy:start|Genealogy]]"));
        assert!(!genealogy.join("chart.txt").exists());
        assert_eq!(
            std::fs::read_to_string(genealogy.join("chart_blank.txt")).unwrap(),
            "My customized printable chart\n"
        );
        assert_eq!(
            std::fs::read_to_string(genealogy.join("parent.txt")).unwrap(),
            saved_person
        );
        assert_eq!(
            std::fs::read_to_string(genealogy.join("families/example.txt")).unwrap(),
            saved_family
        );
        assert_eq!(
            std::fs::read_to_string(wiki.join(".archivewiki-starter")).unwrap(),
            super::STARTER_VERSION.to_string()
        );
        std::fs::remove_dir_all(support).unwrap();
    }

    #[test]
    fn genealogy_v37_upgrade_removes_the_ancestor_chart_page() {
        let support = std::env::temp_dir().join(format!("archivewiki-genealogy-v37-{}", super::random_token()));
        let wiki = support.join("wiki");
        let genealogy = wiki.join("data/pages/genealogy");
        std::fs::create_dir_all(genealogy.join("families")).unwrap();
        let saved_page = "This chart page should be removed.\n";
        std::fs::write(genealogy.join("chart.txt"), saved_page).unwrap();
        let saved_person = "<person>\nname: Parent\n</person>\n";
        std::fs::write(genealogy.join("parent.txt"), saved_person).unwrap();
        std::fs::write(wiki.join(".archivewiki-starter"), "37").unwrap();

        install_starter(&wiki).unwrap();

        assert!(!genealogy.join("chart.txt").exists());
        assert_eq!(
            std::fs::read_to_string(genealogy.join("parent.txt")).unwrap(),
            saved_person
        );
        assert_eq!(
            std::fs::read_to_string(wiki.join(".archivewiki-starter")).unwrap(),
            super::STARTER_VERSION.to_string()
        );
        std::fs::remove_dir_all(support).unwrap();
    }

    #[test]
    fn genealogy_v38_pages_migrate_only_when_unchanged_and_keep_family_records() {
        let support = std::env::temp_dir().join(format!(
            "archivewiki-genealogy-v38-{}",
            super::random_token()
        ));
        let pristine = support.join("pristine");
        let customized = support.join("customized");
        for (wiki, customize_start) in [(&pristine, false), (&customized, true)] {
            let genealogy = wiki.join("data/pages/genealogy");
            std::fs::create_dir_all(genealogy.join("families")).unwrap();
            let mut start = include_str!("starter/legacy/genealogy_start_v38.txt").to_owned();
            if customize_start {
                start = start.replace("Build your family history", "My personal genealogy");
            }
            std::fs::write(genealogy.join("start.txt"), start).unwrap();
            std::fs::write(
                genealogy.join("_template.txt"),
                include_str!("starter/legacy/genealogy_template_v38.txt"),
            )
            .unwrap();
            std::fs::write(
                genealogy.join("families/start.txt"),
                include_str!("starter/legacy/genealogy_families_start_v38.txt"),
            )
            .unwrap();
            std::fs::write(
                genealogy.join("person.txt"),
                "<person>\nname: Saved Person\n</person>\n",
            )
            .unwrap();
            std::fs::write(
                genealogy.join("families/saved.txt"),
                "<family>\ntitle: Saved Family\nfather: genealogy:person\n</family>\n",
            )
            .unwrap();
            std::fs::write(wiki.join(".archivewiki-starter"), "38").unwrap();
            install_starter(wiki).unwrap();
        }

        let start =
            std::fs::read_to_string(pristine.join("data/pages/genealogy/start.txt")).unwrap();
        assert!(start.contains("[[genealogy:families:start|Create a Family Group Sheet]]"));
        assert!(start.contains("{{people>recent}}"));
        assert!(start.contains("A simple way to begin"));
        let family_start =
            std::fs::read_to_string(pristine.join("data/pages/genealogy/families/start.txt"))
                .unwrap();
        assert!(family_start.contains("{{families>recent}}"));
        assert!(
            family_start.contains("Existing profiles stay unchanged unless you explicitly choose")
        );
        let template =
            std::fs::read_to_string(pristine.join("data/pages/genealogy/_template.txt")).unwrap();
        assert!(!template.contains("Family and relationships"));
        assert!(template.contains("Add a short account of this person's life."));
        assert_eq!(
            std::fs::read_to_string(customized.join("data/pages/genealogy/start.txt")).unwrap(),
            include_str!("starter/legacy/genealogy_start_v38.txt")
                .replace("Build your family history", "My personal genealogy")
        );
        for wiki in [&pristine, &customized] {
            let genealogy = wiki.join("data/pages/genealogy");
            assert!(std::fs::read_to_string(genealogy.join("person.txt"))
                .unwrap()
                .contains("Saved Person"));
            assert!(
                std::fs::read_to_string(genealogy.join("families/saved.txt"))
                    .unwrap()
                    .contains("Saved Family")
            );
            assert_eq!(std::fs::read_to_string(wiki.join(".archivewiki-starter")).unwrap(), super::STARTER_VERSION.to_string());
        }
        std::fs::remove_dir_all(support).unwrap();
    }

    #[test]
    fn genealogy_v39_migration_removes_chart_links_from_customized_start_page() {
        let support = std::env::temp_dir().join(format!(
            "archivewiki-genealogy-v39-{}",
            super::random_token()
        ));
        let start = support.join("data/pages/genealogy/start.txt");
        std::fs::create_dir_all(start.parent().unwrap()).unwrap();
        std::fs::write(
            &start,
            concat!(
                "====== My Genealogy ======\n\n",
                "Keep my introduction and notes.\n\n",
                "  * [[genealogy:chart|Build a family tree]] — follow parents and earlier generations one step at a time.\n",
                "  * Family trees focus on parents and ancestors. Living relatives are marked in the tree, and the redacted view hides their names.\n",
            ),
        )
        .unwrap();
        std::fs::write(support.join(".archivewiki-starter"), "39").unwrap();

        install_starter(&support).unwrap();

        let migrated = std::fs::read_to_string(start).unwrap();
        assert!(migrated.contains("====== My Genealogy ======"));
        assert!(migrated.contains("Keep my introduction and notes."));
        assert!(!migrated.contains("genealogy:chart"));
        assert!(!migrated.contains("Family trees focus"));
        assert_eq!(std::fs::read_to_string(support.join(".archivewiki-starter")).unwrap(), super::STARTER_VERSION.to_string());
        std::fs::remove_dir_all(support).unwrap();
    }

    #[test]
    fn portfolio_sections_are_integrated_without_losing_saved_records() {
        let support = std::env::temp_dir().join(format!("archivewiki-portfolio-{}", super::random_token()));
        let wiki = support.join("wiki");
        let pages = wiki.join("data/pages");
        std::fs::create_dir_all(pages.join("portfolio")).unwrap();
        std::fs::write(pages.join("start.txt"), include_str!("starter/legacy/start_v29.txt")).unwrap();
        std::fs::write(pages.join("sidebar.txt"), include_str!("starter/legacy/sidebar_v29.txt")).unwrap();
        std::fs::write(
            pages.join("portfolio/start.txt"),
            include_str!("starter/legacy/portfolio_start_v30.txt"),
        )
        .unwrap();
        std::fs::write(
            pages.join("portfolio/profile.txt"),
            include_str!("starter/legacy/portfolio_profile_v30.txt"),
        )
        .unwrap();
        std::fs::write(
            pages.join("portfolio/residential.txt"),
            include_str!("starter/legacy/portfolio_residential_v30.txt"),
        )
        .unwrap();
        std::fs::write(
            pages.join("portfolio/employment.txt"),
            include_str!("starter/legacy/portfolio_employment_v30.txt"),
        )
        .unwrap();
        std::fs::write(
            pages.join("portfolio/credentials.txt"),
            include_str!("starter/legacy/portfolio_credentials_v30.txt"),
        )
        .unwrap();
        let saved_job = pages.join("portfolio/employment/job_0001.txt");
        std::fs::create_dir_all(saved_job.parent().unwrap()).unwrap();
        std::fs::write(&saved_job, "====== My saved job ======\n").unwrap();
        std::fs::write(wiki.join(".archivewiki-starter"), "30").unwrap();

        install_starter(&wiki).unwrap();

        assert!(std::fs::read_to_string(pages.join("portfolio/start.txt")).unwrap().contains("====== Portfolio ======"));
        assert!(std::fs::read_to_string(pages.join("sidebar.txt")).unwrap().contains("[[portfolio:start|Portfolio]]"));
        assert!(std::fs::read_to_string(pages.join("start.txt")).unwrap().contains("[[portfolio:start|Portfolio]]"));
        assert!(std::fs::read_to_string(pages.join("start.txt")).unwrap().contains("====== Home ======"));
        let profile = std::fs::read_to_string(pages.join("portfolio/profile.txt")).unwrap();
        assert!(profile.contains("===== Experience ====="));
        assert!(profile.contains("===== Education & credentials ====="));
        assert!(profile.contains("===== Residential history ====="));
        assert!(profile.contains("action template portfolio:employment:entry_template"));
        assert!(profile.contains("{{topic>portfolio:employment?employment&table&header&firsthl&date&nouser&desc}}"));
        assert!(profile.contains("{{awportfolio>credential}}"));
        assert!(profile.contains("{{awportfolio>residential}}"));
        assert!(profile.contains("The table shows each address and its move-in/move-out dates"));
        assert!(std::fs::read_to_string(pages.join("portfolio/employment.txt"))
            .unwrap()
            .contains("[[portfolio:profile|Open your professional profile]]"));
        assert_eq!(std::fs::read_to_string(saved_job).unwrap(), "====== My saved job ======\n");
        assert_eq!(std::fs::read_to_string(wiki.join(".archivewiki-starter")).unwrap(), super::STARTER_VERSION.to_string());
        std::fs::remove_dir_all(support).unwrap();
    }

    #[test]
    fn portfolio_v31_profile_and_residence_template_upgrade_without_losing_records() {
        let support = std::env::temp_dir().join(format!("archivewiki-portfolio-v31-{}", super::random_token()));
        let wiki = support.join("wiki");
        let pages = wiki.join("data/pages");
        std::fs::create_dir_all(pages.join("portfolio/residential")).unwrap();
        std::fs::write(
            pages.join("portfolio/profile.txt"),
            include_str!("starter/legacy/portfolio_profile_v31.txt"),
        )
        .unwrap();
        std::fs::write(
            pages.join("portfolio/residential/entry_template.txt"),
            include_str!("starter/legacy/portfolio_residential_entry_template_v31.txt"),
        )
        .unwrap();
        let saved_residence = pages.join("portfolio/residential/residence_0001.txt");
        std::fs::write(&saved_residence, "====== My saved residence ======\n").unwrap();
        std::fs::write(wiki.join(".archivewiki-starter"), "31").unwrap();

        install_starter(&wiki).unwrap();

        let profile = std::fs::read_to_string(pages.join("portfolio/profile.txt")).unwrap();
        assert!(profile.contains("{{topic>portfolio:employment?employment&table&header&firsthl&date&nouser&desc}}"));
        assert!(profile.contains("{{awportfolio>credential}}"));
        assert!(profile.contains("{{awportfolio>residential}}"));
        assert!(std::fs::read_to_string(pages.join("portfolio/residential/entry_template.txt"))
            .unwrap()
            .contains("====== @@Street address@@ — @@City, state, ZIP@@ ======"));
        assert_eq!(std::fs::read_to_string(saved_residence).unwrap(), "====== My saved residence ======\n");
        assert_eq!(std::fs::read_to_string(wiki.join(".archivewiki-starter")).unwrap(), super::STARTER_VERSION.to_string());
        std::fs::remove_dir_all(support).unwrap();
    }

    #[test]
    fn portfolio_v32_profile_upgrade_shows_record_content_in_the_tables() {
        let support = std::env::temp_dir().join(format!("archivewiki-portfolio-v32-{}", super::random_token()));
        let wiki = support.join("wiki");
        let pages = wiki.join("data/pages");
        std::fs::create_dir_all(pages.join("portfolio/employment")).unwrap();
        let customized_profile = include_str!("starter/legacy/portfolio_profile_v32.txt")
            .replace("Use the page's **Edit** button", "In this profile, use the page's **Edit** button");
        std::fs::write(pages.join("portfolio/profile.txt"), customized_profile).unwrap();
        let saved_job = pages.join("portfolio/employment/job_0001.txt");
        std::fs::write(&saved_job, "====== Acme — Archivist ======\n\n| Employer | Acme |\n| Job title | Archivist |\n").unwrap();
        std::fs::write(wiki.join(".archivewiki-starter"), "32").unwrap();

        install_starter(&wiki).unwrap();

        let profile = std::fs::read_to_string(pages.join("portfolio/profile.txt")).unwrap();
        assert!(profile.contains("In this profile, use the page's **Edit** button"));
        assert!(profile.contains("{{topic>portfolio:employment?employment&table&header&firsthl&date&nouser&desc}}"));
        assert!(profile.contains("{{awportfolio>credential}}"));
        assert!(profile.contains("{{awportfolio>residential}}"));
        assert_eq!(
            std::fs::read_to_string(saved_job).unwrap(),
            "====== Acme — Archivist ======\n\n| Employer | Acme |\n| Job title | Archivist |\n"
        );
        assert_eq!(std::fs::read_to_string(wiki.join(".archivewiki-starter")).unwrap(), super::STARTER_VERSION.to_string());
        std::fs::remove_dir_all(support).unwrap();
    }

    #[test]
    fn offline_help_requires_a_regular_file_and_prefers_bundle() {
        let root = std::env::temp_dir().join(format!("archivewiki-help-{}", super::random_token()));
        std::fs::create_dir_all(&root).unwrap();
        let bundle = root.join("ArchiveWiki User Guide.html");
        let source = root.join("source.html");
        assert!(super::user_guide_path(&root, None).is_err());
        std::fs::write(&source, "<!doctype html><h1>Guide</h1>").unwrap();
        assert_eq!(super::user_guide_path(&root, Some(&source)).unwrap(), source);
        std::os::unix::fs::symlink(&source, &bundle).unwrap();
        assert!(super::user_guide_path(&root, None).is_err());
        std::fs::remove_file(&bundle).unwrap();
        std::fs::write(&bundle, "<!doctype html><h1>Bundled guide</h1>").unwrap();
        assert_eq!(super::user_guide_path(&root, Some(&source)).unwrap(), bundle);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn startup_routes_new_wikis_to_setup_and_existing_wikis_to_the_login_page() {
        assert_eq!(initial_wiki_route(false, false), "/install.php");
        assert_eq!(initial_wiki_route(false, true), "/install.php");
        assert_eq!(initial_wiki_route(true, false), "/doku.php");
        assert_eq!(initial_wiki_route(true, true), "/doku.php?do=login");
    }

    #[test]
    fn startup_screen_actions_are_recognized_without_accepting_other_custom_urls() {
        assert_eq!(startup_action("archivewiki://startup/open/default", true), Some("open/default"));
        assert_eq!(startup_action("archivewiki://startup/open/wiki-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", true), Some("open/wiki-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
        assert_eq!(startup_action("archivewiki://startup/open/default", false), None);
        assert_eq!(startup_action("archivewiki://startup/open", true), None);
        assert_eq!(startup_action("archivewiki://startup/open/default/../anything", true), None);
        assert_eq!(startup_action("archivewiki://startup/open/default?x=y", true), None);
        assert_eq!(startup_action("archivewiki://startup/create", true), Some("create"));
        assert_eq!(startup_action("archivewiki://startup/continue", true), Some("continue"));
        assert_eq!(startup_action("archivewiki://startup/help", true), Some("help"));
        assert_eq!(startup_action("archivewiki://startup/help", false), None);
        assert_eq!(startup_action("archivewiki://startup/menu", false), Some("menu"));
        assert_eq!(startup_action("archivewiki://startup/open", false), None);
        assert_eq!(startup_action("archivewiki://startup/unknown", true), None);
        assert_eq!(startup_action("https://example.com/", true), None);
        assert_eq!(startup_action("archivewiki://startup/quit", false), None);
    }

    #[test]
    fn navigation_toolbar_is_installed_before_wiki_page_specific_ui() {
        let init = APP_UI_SCRIPT
            .split("function initializeAppUi()")
            .nth(1)
            .expect("app UI initializer");
        let startup_guard = init.find("aw-dos-startup").expect("startup menu guard");
        let toolbar = init.find("installToolbar();").expect("toolbar installation");
        let dokuwiki_guard = init
            .find("window.location.pathname.endsWith(\"/doku.php\")")
            .expect("DokuWiki-only UI guard");
        assert!(startup_guard < toolbar && toolbar < dokuwiki_guard);
    }

    #[test]
    fn startup_menu_adapts_to_profile_state_and_escapes_wiki_names() {
        let root = std::env::temp_dir().join(format!("archivewiki-startup-menu-{}", super::random_token()));
        let default = WikiProfile {
            id: "default".to_owned(),
            name: "Default Wiki".to_owned(),
            root: root.join("default"),
            wiki: root.join("default/wiki"),
        };
        let first_launch = startup_html(&default, std::slice::from_ref(&default), false, "fixture-token");
        assert!(first_launch.contains("class=\"aw-dos-window\""));
        assert!(first_launch.contains("href=\"archivewiki://startup/help\">User Guide (Offline)"));
        assert!(first_launch.contains("var startupToken = \"fixture-token\";"));
        assert!(first_launch.contains("--aw-terminal-background: #101b13"));
        assert!(first_launch.contains("data-selected"));
        assert!(!first_launch.contains("autofocus"));
        assert!(first_launch.contains("aria-describedby=\"aw-startup-help-create\""));
        assert!(first_launch.contains("id=\"aw-startup-help-create\" hidden"));
        assert!(first_launch.contains("case \"ArrowDown\":"));
        assert!(first_launch.contains(":root[data-aw-theme=\"dark\"]"));
        assert!(!first_launch.contains("__STARTUP_"));
        assert!(first_launch.contains("Create your first wiki"));
        assert!(first_launch.contains("href=\"archivewiki://startup/create\""));
        assert!(first_launch.contains("Import a backup"));
        assert!(!first_launch.contains("archivewiki://startup/continue"));
        assert!(!first_launch.contains("archivewiki://startup/open"));
        assert!(!first_launch.contains("Open an existing wiki"));

        let configured_root = root.join("configured");
        let configured = WikiProfile {
            id: "wiki-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
            name: "<Research & Notes>".to_owned(),
            root: configured_root.clone(),
            wiki: configured_root.join("wiki"),
        };
        std::fs::create_dir_all(configured.wiki.join("conf")).unwrap();
        std::fs::write(configured.wiki.join("conf/local.php"), "<?php").unwrap();
        std::fs::write(configured.wiki.join("doku.php"), "<?php").unwrap();
        std::fs::create_dir_all(&default.wiki).unwrap();
        std::fs::write(default.wiki.join("doku.php"), "<?php").unwrap();
        let returning = startup_html(&configured, &[configured.clone(), default.clone()], false, "fixture-token");
        assert!(returning.contains("Continue with &lt;Research &amp; Notes&gt;"));
        assert!(returning.contains("Other wikis"));
        assert!(returning.contains("Finish setting up Default Wiki"));
        assert!(returning.contains("href=\"archivewiki://startup/open/default\""));
        assert!(returning.contains("class=\"aw-dos-quit\""));
        assert!(!returning.contains("Log in to an existing wiki"));

        let unfinished = startup_html(&default, &[default.clone(), configured.clone()], false, "fixture-token");
        assert!(unfinished.contains("Open &lt;Research &amp; Notes&gt;"));
        assert!(unfinished.contains("data-selected href=\"archivewiki://startup/open/wiki-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\""));
        assert!(unfinished.contains("Finish setting up Default Wiki"));
        assert!(!unfinished.contains("Create your first wiki"));
        let switching = startup_html(&configured, &[configured.clone(), default.clone()], true, "fixture-token");
        assert!(switching.contains("Return to &lt;Research &amp; Notes&gt;"));
        assert!(switching.contains("Go back to the page you were using without switching wikis."));
        assert!(switching.contains("data-selected href=\"archivewiki://startup/continue\""));
        assert!(switching.contains("href=\"archivewiki://startup/open/default\""));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn startup_choice_resolves_only_another_available_profile_by_id() {
        let support = std::env::temp_dir().join(format!("archivewiki-startup-choice-{}", super::random_token()));
        let other = "wiki-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let other_root = support.join("wikis").join(other);
        std::fs::create_dir_all(other_root.join("wiki")).unwrap();
        std::fs::write(other_root.join("name"), "Research wiki").unwrap();
        // An incomplete or removed engine is not an eligible target.
        assert!(super::resolve_startup_profile(&support, "default", other).is_err());
        std::fs::write(other_root.join("wiki/doku.php"), "<?php").unwrap();
        let selected = super::resolve_startup_profile(&support, "default", other).unwrap();
        assert_eq!(selected.name, "Research wiki");
        assert!(super::resolve_startup_profile(&support, "default", "Research wiki").is_err());
        assert!(super::resolve_startup_profile(&support, other, other).is_err());
        assert!(super::resolve_startup_profile(&support, other, "default").is_err());
        std::fs::create_dir_all(support.join("wiki")).unwrap();
        std::fs::write(support.join("wiki/doku.php"), "<?php").unwrap();
        assert_eq!(super::resolve_startup_profile(&support, other, "default").unwrap().id, "default");
        std::fs::remove_dir_all(support).unwrap();
    }

    #[test]
    fn reopened_startup_menu_reflects_completed_setup_and_renaming() {
        let support = std::env::temp_dir().join(format!("archivewiki-startup-refresh-{}", super::random_token()));
        let before = super::current_startup_html(&support, "default", false, "fixture-token").unwrap();
        assert!(before.contains("Create your first wiki"));

        std::fs::create_dir_all(support.join("wiki/conf")).unwrap();
        std::fs::write(support.join("wiki/conf/local.php"), "<?php").unwrap();
        std::fs::write(support.join("wikis/default/name"), "New archive title").unwrap();
        let after = super::current_startup_html(&support, "default", false, "fixture-token").unwrap();
        assert!(after.contains("Continue with New archive title"));
        assert!(!after.contains("Create your first wiki"));

        std::fs::remove_dir_all(support).unwrap();
    }

    #[test]
    fn session_token_is_appended_to_wiki_routes_with_or_without_query_parameters() {
        assert_eq!(
            wiki_url_with_session_token("http://127.0.0.1:47631", "/doku.php", "secret"),
            "http://127.0.0.1:47631/doku.php?aw=secret"
        );
        assert_eq!(
            wiki_url_with_session_token("http://127.0.0.1:47631", "/doku.php?do=login", "secret"),
            "http://127.0.0.1:47631/doku.php?do=login&aw=secret"
        );
    }

    #[test]
    fn profile_catalog_preserves_the_legacy_wiki_and_migrates_its_settings() {
        let support = std::env::temp_dir().join(format!("archivewiki-profiles-{}", super::random_token()));
        std::fs::create_dir_all(&support).unwrap();
        std::fs::write(support.join("backup-auto-off"), "").unwrap();
        std::fs::write(support.join("last-auto-backup"), "12345").unwrap();
        let legacy_restore = support.join("restore-previous").join("data");
        std::fs::create_dir_all(&legacy_restore).unwrap();
        std::fs::write(legacy_restore.join("page.txt"), "preserve me").unwrap();

        let profiles_root = support.join("wikis");
        let custom_id = format!("wiki-{}", "a".repeat(32));
        let custom_root = profiles_root.join(&custom_id);
        std::fs::create_dir_all(custom_root.join("wiki")).unwrap();
        std::fs::write(custom_root.join("name"), "Research").unwrap();
        std::fs::write(custom_root.join("wiki").join("doku.php"), "<?php").unwrap();

        let profiles = wiki_profiles(&support).unwrap();
        let default = profiles.iter().find(|profile| profile.id == "default").unwrap();
        assert_eq!(default.wiki, support.join("wiki"));
        assert!(default.root.join("backup-auto-off").is_file());
        assert_eq!(std::fs::read_to_string(default.root.join("last-auto-backup")).unwrap(), "12345");
        assert_eq!(
            std::fs::read_to_string(default.root.join("restore-previous").join("data").join("page.txt")).unwrap(),
            "preserve me"
        );
        assert!(profiles.iter().any(|profile| profile.id == custom_id && profile.name == "Research"));

        std::fs::remove_file(default.root.join("backup-auto-off")).unwrap();
        wiki_profiles(&support).unwrap();
        assert!(!default.root.join("backup-auto-off").exists());
        std::fs::write(support.join("active-wiki"), &custom_id).unwrap();
        let active = active_wiki_profile(&support).unwrap();
        assert_eq!(active.id, custom_id);
        assert_eq!(active.wiki, custom_root.join("wiki"));

        std::fs::remove_dir_all(support).unwrap();
    }
}
