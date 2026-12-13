(function (profileName, storageKey) {
  function paragraph(text) {
    var element = document.createElement("p");
    element.textContent = text;
    element.lang = "en";
    return element;
  }

  function details(label, ...content) {
    var group = document.createElement("details");
    var summary = document.createElement("summary");
    summary.textContent = label;
    summary.lang = "en";
    group.append(summary, ...content);
    return group;
  }

  function fieldset(label, ...content) {
    var group = document.createElement("fieldset");
    var legend = document.createElement("legend");
    legend.textContent = label;
    legend.lang = "en";
    group.append(legend, ...content);
    return group;
  }

  function describe(input, message, id) {
    var help = paragraph(message);
    help.id = id;
    help.className = "archivewiki-setup-help";
    input.setAttribute("aria-describedby", [input.getAttribute("aria-describedby"), id].filter(Boolean).join(" "));
    return help;
  }

  function clarifyOptions(group, helpName) {
    // DokuWiki's source paragraphs and repeated [?] links do not identify the
    // radio/checkbox groups or their help destinations for voice navigation.
    var description = group.querySelector(":scope > p");
    if (description) {
      var legend = document.createElement("legend");
      legend.textContent = description.textContent;
      description.replaceWith(legend);
    }
    for (var label of group.querySelectorAll("label")) {
      var link = label.querySelector("a");
      if (!link) continue;
      var option = label.textContent.replace(link.textContent, "").trim();
      link.textContent = helpName || "About " + option;
      link.lang = "en";
      link.classList.add("archivewiki-setup-option-help");
      label.after(link);
    }
    return group;
  }

  function start(title) {
    var main = document.createElement("main");
    main.className = "archivewiki-setup";
    var heading = document.createElement("h1");
    heading.textContent = title;
    heading.lang = "en";
    heading.tabIndex = -1;
    main.appendChild(heading);
    return main;
  }

  function readState() {
    try { return sessionStorage.getItem(storageKey); } catch (_) { return null; }
  }

  function writeState(state) {
    try { sessionStorage.setItem(storageKey, state); } catch (_) {}
  }

  if (location.pathname.endsWith("/doku.php")) {
    if (readState() !== "first-note") return;
    var login = document.getElementById("dw__login");
    if (login) {
      login.before(paragraph("Sign in with the wiki account you just created. Home will offer to start your first note."));
      return;
    }
    var quickNote = document.querySelector(".wrap_aw-home-action a[href*='action_new_note']");
    if (quickNote) {
      quickNote.textContent = "Write your first note";
      quickNote.closest(".wrap_aw-home-actions").before(paragraph("Your wiki is ready. Start with a short note. You can organize it later."));
      quickNote.addEventListener("click", function () {
        try { sessionStorage.removeItem(storageKey); } catch (_) {}
      });
    }
    return;
  }
  if (!location.pathname.endsWith("/install.php")) return;

  var form = document.querySelector('form[method="post"]');
  if (!form) {
    var finished = document.querySelector('a[href="doku.php?id=wiki:welcome"]');
    if (!finished || finished.closest("div").querySelector(":scope > ul")) return;
    var complete = start("Your wiki is ready");
    var signIn = readState() !== "open";
    var next = document.createElement("a");
    next.className = "archivewiki-setup-action";
    next.href = signIn ? "/doku.php?id=start&do=login" : "/doku.php?id=start";
    next.textContent = signIn ? "Sign in to ArchiveWiki" : "Open ArchiveWiki";
    next.lang = "en";
    next.addEventListener("click", function () { writeState("first-note"); });
    complete.append(paragraph(signIn ? "Use the account you just created, then write your first note from Home." : "Open Home to write your first note."), next);
    document.title = "Your wiki is ready · ArchiveWiki";
    document.body.replaceChildren(complete);
    complete.firstChild.focus();
    return;
  }

  var title = form.querySelector("#title");
  var accountIds = ["superuser", "fullname", "email", "password", "confirm"];
  var accountFields = accountIds.map(function (id) { return form.querySelector("#" + id); });
  var acl = form.querySelector("#acl");
  var policy = form.querySelector("#policy");
  var registration = form.querySelector("#allowreg");
  var reporting = form.querySelector("#pop");
  var license = form.querySelector('input[name="d[license]"]');
  var submit = form.querySelector('button[name="submit"]');
  var hiddenInputs = Array.from(form.querySelectorAll('input[type="hidden"]'));
  var knownFields = [title, ...accountFields, acl, policy, registration, reporting, license, submit];
  if (!knownFields.every(Boolean)) return;
  var fieldLabels = accountFields.map(function (input) { return form.querySelector('label[for="' + input.id + '"]'); });
  var privacyLabel = form.querySelector('label[for="policy"]');
  if (!fieldLabels.every(Boolean) || !privacyLabel) return;

  var errors = form.parentElement.querySelector(":scope > ul");
  if (!errors) {
    policy.value = "2";
    reporting.checked = false;
  }

  var setup = start(profileName ? "Set up " + profileName : "Set up ArchiveWiki");
  setup.appendChild(paragraph("Your wiki is stored on this Mac. Set up an account, then choose who can use it."));
  var account = fieldset("Step 1 of 2 · Wiki account", paragraph("Use a separate wiki username and password. All account fields shown below are required."));
  if (profileName && profileName !== "0") {
    title.value = profileName;
    title.type = "hidden";
    account.appendChild(title);
  } else {
    title.required = true;
    if (profileName && !title.value) title.value = profileName;
    account.appendChild(title.closest("label"));
  }
  var accountLabels = ["Wiki username", "Name shown in the wiki", "Email address", "Wiki password", "Confirm wiki password"];
  var autocomplete = ["username", "name", "email", "new-password", "new-password"];
  var credentials = document.createElement("div");
  credentials.className = "archivewiki-setup-credentials";
  accountFields.forEach(function (input, index) {
    var label = fieldLabels[index];
    if (index === 2) input.type = "email";
    if (index === 0 || index === 2) {
      input.autocapitalize = "none";
      input.spellcheck = false;
    }
    input.required = true;
    input.autocomplete = autocomplete[index];
    if (document.documentElement.lang === "en") label.textContent = accountLabels[index];
    credentials.append(label, input);
    if (index === 0) credentials.appendChild(describe(input, "Use a short username without spaces. You will sign in with this name.", "archivewiki-setup-username-help"));
    if (index === 2) credentials.appendChild(describe(input, "The email stays in your wiki. Password reset by email requires mail delivery to be configured.", "archivewiki-setup-email-help"));
    if (index === 3) credentials.appendChild(describe(input, "Keep this password in a safe place, such as a password manager.", "archivewiki-setup-password-help"));
    if (index === 4) credentials.appendChild(describe(input, "Enter the same password again.", "archivewiki-setup-confirm-help"));
  });
  account.append(details("Account options (optional)", acl.closest("label"),
    paragraph("Turning off wiki accounts lets anyone using ArchiveWiki on this Mac read or change pages.")), credentials);

  if (document.documentElement.lang === "en") {
    privacyLabel.textContent = "Who can use this wiki?";
    policy.options[0].text = "Anyone can read or edit";
    policy.options[1].text = "Anyone can read. Sign in to edit.";
    policy.options[2].text = "Sign in to read or edit (recommended)";
    acl.closest("label").lastChild.textContent = " Require wiki accounts";
  }
  var privacyHelp = paragraph("These choices apply to people using ArchiveWiki on this Mac.");
  privacyHelp.id = "archivewiki-setup-privacy-help";
  policy.setAttribute("aria-describedby", privacyHelp.id);
  var privacy = fieldset("Step 2 of 2 · Access", privacyLabel, policy, privacyHelp);
  privacy.appendChild(details("Advanced options (optional)", registration.closest("label"),
    clarifyOptions(license.closest("fieldset")), clarifyOptions(reporting.closest("fieldset"), "About optional usage reporting")));
  // DokuWiki falls back to checked when a failed submission omits the reporting field.
  var reportingOff = document.createElement("input");
  reportingOff.type = "hidden";
  reportingOff.name = reporting.name;
  reportingOff.value = "0";
  var back = document.createElement("button");
  back.type = "button";
  back.textContent = "Back to account";
  back.lang = "en";
  submit.lang = "en";
  var actions = document.createElement("div");
  actions.className = "archivewiki-setup-actions";
  actions.append(back, submit);
  form.replaceChildren(...hiddenInputs, reportingOff, account, privacy, actions);
  form.noValidate = true;
  if (errors) {
    var errorHeading = document.createElement("h2");
    errorHeading.textContent = "Check your setup details";
    errorHeading.lang = "en";
    errorHeading.tabIndex = -1;
    setup.append(errorHeading, errors);
  }
  var languages = document.querySelector('select[name="l"]');
  var oldHelp = document.querySelector('a[href*="web_access_security"]');
  setup.appendChild(form);
  if (languages && oldHelp) {
    var languageForm = languages.form;
    var labelText = Array.from(languageForm.childNodes).find(function (node) { return node.nodeType === 3 && node.textContent.trim(); });
    var languageLabel = document.createElement("label");
    languages.id ||= "archivewiki-installer-language";
    languageLabel.htmlFor = languages.id;
    languageLabel.textContent = labelText ? labelText.textContent.trim().replace(/:\s*$/, "") : "Installer language";
    if (labelText) labelText.remove();
    else languageLabel.lang = "en";
    languages.before(languageLabel);
    languages.removeAttribute("onchange");
    oldHelp.removeAttribute("style");
    oldHelp.textContent = "DokuWiki security guidance";
    oldHelp.lang = "en";
    setup.appendChild(details("Installer language and help",
      paragraph("Choose a language and use the update button before filling in the form. Applying a language reloads setup."),
      languageForm, oldHelp.parentElement));
  }
  document.title = "Set up ArchiveWiki";
  document.body.replaceChildren(setup);

  var password = accountFields[3];
  var confirmation = accountFields[4];
  var invalidField = null;
  var fieldError = null;
  var previousDescription = null;

  function updatePasswordMatch() {
    var mismatch = confirmation.value && password.value !== confirmation.value;
    confirmation.setCustomValidity(mismatch ? "Enter the same password in both fields." : "");
  }

  function clearFieldError() {
    if (!invalidField) return;
    invalidField.removeAttribute("aria-invalid");
    if (previousDescription) invalidField.setAttribute("aria-describedby", previousDescription);
    else invalidField.removeAttribute("aria-describedby");
    fieldError.remove();
    invalidField = null;
    fieldError = null;
  }

  function showFieldError(input) {
    clearFieldError();
    invalidField = input;
    previousDescription = input.getAttribute("aria-describedby");
    fieldError = paragraph(input.validationMessage);
    fieldError.id = "archivewiki-setup-field-error";
    fieldError.className = "archivewiki-setup-field-error";
    if (document.activeElement === input) fieldError.setAttribute("role", "alert");
    input.setAttribute("aria-invalid", "true");
    input.setAttribute("aria-describedby", [fieldError.id, previousDescription].filter(Boolean).join(" "));
    (input === title ? title.closest("label") : input).after(fieldError);
    input.focus();
  }

  function updateAcl() {
    credentials.hidden = !acl.checked;
    accountFields.forEach(function (input) { input.disabled = !acl.checked; });
    policy.disabled = !acl.checked;
    registration.disabled = !acl.checked;
    privacyHelp.textContent = acl.checked
      ? "These choices apply to people using ArchiveWiki on this Mac."
      : "With wiki accounts turned off, anyone using ArchiveWiki on this Mac can read or change pages.";
    if (invalidField?.disabled) clearFieldError();
  }
  function showAccount(show, focus) {
    account.hidden = !show;
    privacy.hidden = show;
    back.hidden = show;
    submit.textContent = show ? "Next: Review access" : "Create wiki";
    if (focus) {
      var legend = (show ? account : privacy).firstChild;
      legend.tabIndex = -1;
      legend.focus();
    }
  }
  acl.addEventListener("change", updateAcl);
  back.addEventListener("click", function () { showAccount(true, true); });
  form.addEventListener("input", function () {
    if (!invalidField) return;
    updatePasswordMatch();
    if (invalidField.validity.valid) clearFieldError();
    else if (fieldError.textContent !== invalidField.validationMessage) fieldError.textContent = invalidField.validationMessage;
  });
  form.addEventListener("submit", function (event) {
    updatePasswordMatch();
    var invalid = [title, ...accountFields].find(function (input) { return input.willValidate && !input.validity.valid; });
    if (invalid) {
      event.preventDefault();
      showAccount(true, false);
      showFieldError(invalid);
    } else if (privacy.hidden) {
      event.preventDefault();
      clearFieldError();
      showAccount(false, true);
    } else {
      writeState(!acl.checked || policy.value === "0" ? "open" : "sign-in");
    }
  });
  updateAcl();
  showAccount(true, false);
  (errors ? setup.querySelector("h2") : setup.firstChild).focus();
})
