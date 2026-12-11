function installNoteFiling(pageId) {
  const sectionNames = { journal: "Journal", reference: "Reference", genealogy: "Genealogy", portfolio: "Portfolio" };
  const page = document.querySelector("#dokuwiki__content .page");
  const heading = page?.querySelector("h1");
  if (!heading || document.getElementById("dw__login")) return;
  const route = "/_archivewiki/note-filing";
  const pageUrl = id => "/doku.php?" + new URLSearchParams({ id });
  const sectionPage = pageId.match(/^(journal|reference|genealogy|portfolio):start$/);
  const movedNoteKey = "archivewiki.note-move-complete";

  async function result(response) {
    const data = await response.json();
    if (!response.ok) throw new Error(data.error || "The request could not be completed. Try again.");
    return data;
  }

  if (sectionPage) {
    // The default Journal already lists the notes it contains.
    if (sectionPage[1] === "journal") return;
    fetch(route + "?" + new URLSearchParams({ section: sectionPage[1] }))
      .then(result)
      .then(notes => {
        if (!Array.isArray(notes) || !notes.length) return;
        const section = document.createElement("section");
        const title = document.createElement("h2");
        title.textContent = "Recent notes in this section";
        const list = document.createElement("ul");
        for (const note of notes) {
          const item = document.createElement("li");
          const link = document.createElement("a");
          link.href = pageUrl(note.id);
          link.textContent = note.title;
          item.append(link);
          list.append(item);
        }
        section.append(title, list);
        page.append(section);
      }).catch(() => {});
    return;
  }

  const source = pageId.match(/^(journal|reference|genealogy|portfolio):(note_\d{4}-\d{2}-\d{2}_\d{6}_[a-f0-9]{8})$/);
  if (!source) return;
  let movedHere = false;
  try {
    movedHere = sessionStorage.getItem(movedNoteKey) === pageId;
    if (movedHere) sessionStorage.removeItem(movedNoteKey);
  } catch (_) {}
  let filingAnchor = heading;
  if (movedHere) {
    const confirmation = document.createElement("p");
    confirmation.textContent = "Note moved to " + sectionNames[source[1]] + ".";
    confirmation.setAttribute("role", "status");
    confirmation.setAttribute("aria-label", confirmation.textContent);
    confirmation.tabIndex = -1;
    heading.after(confirmation);
    confirmation.focus();
    filingAnchor = confirmation;
  }
  if (!window.JSINFO?.move_renameokay) return;
  const panel = document.createElement("details");
  const summary = document.createElement("summary");
  summary.textContent = "File this note";
  const form = document.createElement("form");
  const current = document.createElement("p");
  current.id = "archivewiki-note-filing-context";
  current.textContent = "Currently in " + sectionNames[source[1]] + ". The note will use the destination section’s access rules.";
  const label = document.createElement("label");
  label.textContent = "Destination section";
  const select = document.createElement("select");
  select.id = "archivewiki-note-destination";
  select.required = true;
  label.htmlFor = select.id;
  const placeholder = document.createElement("option");
  placeholder.value = "";
  placeholder.textContent = "Choose a section";
  select.append(placeholder);
  const submit = document.createElement("button");
  submit.type = "submit";
  submit.textContent = "Move note";
  const status = document.createElement("p");
  status.id = "archivewiki-note-filing-status";
  status.setAttribute("role", "status");
  select.setAttribute("aria-describedby", current.id);
  const controls = document.createElement("p");
  controls.append(label, " ", select, " ", submit);
  form.append(current, controls, status);
  panel.append(summary, form);
  filingAnchor.after(panel);

  let token;
  let loading = false;
  let moving = false;
  function updateControls() {
    select.disabled = loading || moving || select.options.length === 1;
    submit.disabled = select.disabled || !select.value;
  }
  select.addEventListener("change", updateControls);
  panel.addEventListener("toggle", async () => {
    if (!panel.open || loading || token !== undefined) return;
    loading = true;
    updateControls();
    status.textContent = "Checking available sections…";
    try {
      const settings = await result(await fetch(route + "?" + new URLSearchParams({ id: pageId })));
      token = settings.token;
      for (const section of settings.sections) {
        const option = document.createElement("option");
        option.value = section;
        option.textContent = sectionNames[section];
        select.append(option);
      }
      status.textContent = settings.sections.length ? "" : "There are no other available sections for this note.";
    } catch (error) {
      status.textContent = "Could not check destinations. Close and reopen File this note to try again.";
    } finally {
      loading = false;
      updateControls();
    }
  });

  form.addEventListener("submit", async event => {
    event.preventDefault();
    if (submit.disabled) return;
    const destination = select.value;
    const submittedWithFocus = document.activeElement === submit;
    moving = true;
    updateControls();
    status.textContent = "Moving note to " + sectionNames[destination] + "…";
    try {
      const moved = await result(await fetch(route, {
        method: "POST",
        body: new URLSearchParams({ id: pageId, section: destination, sectok: token })
      }));
      if (moved.id !== destination + ":" + source[2]) {
        throw new Error("The move could not be confirmed. Search for the note by title before trying again.");
      }
      try {
        localStorage.setItem(recentPagesKey, JSON.stringify(readRecentPages().filter(note => note.id !== pageId)));
      } catch (_) {}
      try { sessionStorage.setItem(movedNoteKey, moved.id); } catch (_) {}
      location.href = pageUrl(moved.id);
    } catch (error) {
      status.textContent = error.message || "Could not move this note. Search for it by title before trying again.";
      moving = false;
      updateControls();
      if (submittedWithFocus && document.activeElement === document.body && panel.open) submit.focus();
    }
  });
  updateControls();
}
