/* ArchiveWiki Genealogy: fill in or edit a person right on the chart (no pop-up dialogs). */
jQuery(function () {
    var $ = jQuery;
    var personLookupId = 0;
    var formResultId = 0;

    function clearFieldError($field) {
        var errorId = $field.data('awg-error-id');
        if (errorId) {
            var descriptions = ($field.attr('aria-describedby') || '').split(/\s+/).filter(function (id) { return id && id !== errorId; });
            if (descriptions.length) $field.attr('aria-describedby', descriptions.join(' '));
            else $field.removeAttr('aria-describedby');
            $('#' + errorId).removeClass('awg-bad').text('');
            $field.removeData('awg-error-id');
        }
        $field.removeAttr('aria-invalid');
    }

    function invalidResult($result, message, $field) {
        $result.addClass('awg-bad').text(message);
        if ($field && $field.length) {
            if (!$result.attr('id')) $result.attr('id', 'awg-form-result-' + (++formResultId));
            var id = $result.attr('id'), descriptions = ($field.attr('aria-describedby') || '').split(/\s+/).filter(Boolean);
            if (descriptions.indexOf(id) === -1) descriptions.push(id);
            $field.data('awg-error-id', id).attr({'aria-invalid': 'true', 'aria-describedby': descriptions.join(' ')}).trigger('focus');
        } else {
            // A server/network error does not identify one field. Put the error
            // in keyboard focus and keep the form and all entered values intact.
            $result.trigger('focus');
        }
    }

    $('.awg-newperson').on('input', '[name=name]', function () {
        clearFieldError($(this));
    }).on('submit', function (e) {
        e.preventDefault();
        var $form = $(this), $button = $form.find('button[type=submit]'), $result = $form.find('.awg-newperson-result');
        var $name = $form.find('[name=name]');
        if ($button.attr('aria-disabled') === 'true') return;
        $result.removeClass('awg-bad awg-good').text('');
        if (!$.trim($name.val())) {
            invalidResult($result, 'Enter a name to continue.', $name);
            return;
        }
        // Keep the visible command and keyboard focus stable while saving. The
        // guard above handles repeat activations, including Enter in an input.
        $button.attr('aria-disabled', 'true');
        $result.text('Creating person page…');
        $.post(DOKU_BASE + 'lib/exe/ajax.php', $form.serialize(), null, 'json')
            .done(function (r) {
                if (r && r.ok && r.url) { window.location.href = r.url; return; }
                $button.removeAttr('aria-disabled');
                invalidResult($result, (r && r.message) || 'Could not create the person page.');
            })
            .fail(function () {
                $button.removeAttr('aria-disabled');
                invalidResult($result, 'Could not create the person page. Your entries are still here. Try again.');
            });
    });

    $('.awg-people-search').on('input', function () {
        var query = $.trim($(this).val().toLocaleLowerCase()), shown = 0, $list = $(this).closest('.awg-directory');
        $list.find('.awg-person-row').each(function () {
            var match = $(this).attr('data-search').toLocaleLowerCase().indexOf(query) !== -1;
            $(this).toggle(match);
            if (match) shown++;
        });
        $list.find('.awg-directory-count').text(shown + (shown === 1 ? ' person' : ' people'));
        $list.find('.awg-directory-none').prop('hidden', shown !== 0);
    });

    $('.awg-family-search').on('input', function () {
        var query = $.trim($(this).val().toLocaleLowerCase()), shown = 0, $list = $(this).closest('.awg-family-directory');
        $list.find('li[data-search]').each(function () {
            var match = $(this).attr('data-search').toLocaleLowerCase().indexOf(query) !== -1;
            $(this).toggle(match);
            if (match) shown++;
        });
        $list.find('.awg-family-count').text(shown + (shown === 1 ? ' Family Group Sheet' : ' Family Group Sheets'));
        $list.find('.awg-family-none').prop('hidden', shown !== 0);
    });

    function closePersonList($lookup) {
        $lookup.find('.awg-person-suggestions').prop('hidden', true).empty();
        $lookup.find('.awg-person-input').attr('aria-expanded', 'false').removeAttr('aria-activedescendant');
        $lookup.data('matches', []).data('active-index', -1);
    }

    function setProfileEditable($record, editable) {
        $record.find('.awg-person-profile-fields input[type=text]').prop('readonly', !editable);
        // HTML select controls have no readonly state. Disable rather than imply
        // they are locked; they are omitted from submission when not opted in.
        $record.find('.awg-person-profile-fields select').prop('disabled', !editable);
        $record.find('.awg-person-input').prop('readonly', !editable);
    }

    function clearPerson($lookup, resetRelationship) {
        var $record = $lookup.closest('.awg-family-member, .awg-child-row, .awg-card');
        var linkOnly = $lookup.attr('data-link-only') === 'true';
        $lookup.find('.awg-person-id').val('');
        $record.find('input[type=text]').val('').prop('readonly', false).removeAttr('aria-invalid');
        $record.find('.awg-person-profile-fields select').prop('disabled', false);
        $record.find('.awg-person-profile-update').prop('hidden', true).find('input').prop('checked', false).val('1');
        $record.find('.awg-family-details, .awg-fact-sources').prop('open', false);
        if (resetRelationship) $record.find('select[name$="[relationship]"]').val('biological');
        $lookup.find('.awg-person-clear').prop('hidden', true);
        closePersonList($lookup);
        $lookup.find('.awg-person-message').text(linkOnly
            ? 'Choose a match to link that person. If there is no match, saving will create a new person page.'
            : 'Choose a match to link an existing person. Otherwise, a new person page will be created when you save.');
    }

    $('.awg-family-editor, .awg-formwrap').each(function () {
        var $container = $(this), people = [];
        try {
            people = JSON.parse($container.attr('data-people') || '[]');
        } catch (error) {
            $container.find('.awg-person-message').text('Person search is unavailable. You can still enter a new name.');
        }

        $container.find('.awg-person-lookup').each(function () {
            var $lookup = $(this), $id = $lookup.find('.awg-person-id'),
                $message = $lookup.find('.awg-person-message'), linkOnly = $lookup.attr('data-link-only') === 'true';
            if ($id.val()) {
                $lookup.find('.awg-person-clear').prop('hidden', false);
                if (linkOnly) {
                    $message.text('This existing person will be linked; their details will not be changed.');
                } else {
                    var $record = $lookup.closest('.awg-family-member, .awg-child-row');
                    $record.find('.awg-person-profile-update').prop('hidden', false).find('input').prop('checked', false);
                    setProfileEditable($record, false);
                    $message.text('Linked. Use Clear person selection to choose someone else, or opt in below to update this profile.');
                }
            }
        });

        function selectedElsewhere(id, $current) {
            var selected = false;
            $container.find('.awg-person-id').not($current.find('.awg-person-id')).each(function () {
                if ($(this).val() === id) selected = true;
            });
            $container.find('.awg-card[data-id]').not($current.closest('.awg-card')).each(function () {
                if ($(this).attr('data-id') === id) selected = true;
            });
            return selected;
        }

        function activateMatch($lookup, index) {
            var $options = $lookup.find('.awg-person-option');
            index = Math.max(-1, Math.min(index, $options.length - 1));
            $lookup.data('active-index', index);
            $options.attr('aria-selected', 'false').removeClass('awg-person-active');
            var $input = $lookup.find('.awg-person-input');
            if (index === -1) {
                $input.removeAttr('aria-activedescendant');
                return;
            }
            var $option = $options.eq(index);
            $option.attr('aria-selected', 'true').addClass('awg-person-active');
            $input.attr('aria-activedescendant', $option.attr('id'));
            if ($option[0] && $option[0].scrollIntoView) $option[0].scrollIntoView({block: 'nearest'});
        }

        function showMatches($lookup, query) {
            var $list = $lookup.find('.awg-person-suggestions'), $input = $lookup.find('.awg-person-input');
            var all = people.filter(function (person) {
                return person.name.toLocaleLowerCase().indexOf(query) !== -1 && !selectedElsewhere(person.id, $lookup);
            }), matches = all.slice(0, 8);
            closePersonList($lookup);
            if (!matches.length) {
                $lookup.find('.awg-person-message').text('No available matches. Saving will create a new person page.');
                return;
            }
            $lookup.data('matches', matches);
            matches.forEach(function (person, index) {
                var details = [];
                if (person.born) details.push('born ' + person.born);
                if (person.died) details.push('died ' + person.died);
                var label = person.name + (details.length ? ' · ' + details.join(', ') : '');
                $('<div class="awg-person-option" role="option" aria-selected="false"/>')
                    .attr({id: $list.attr('id') + '-' + index, 'data-index': index}).text(label).appendTo($list);
            });
            $lookup.find('.awg-person-message').text((all.length > matches.length ? 'Showing the first ' : '') + matches.length +
                (matches.length === 1 ? ' match. ' : ' matches. ') + 'Use the Down or Up Arrow and Enter to choose an existing person, or continue typing to refine your search.');
            $list.prop('hidden', false);
            $input.attr('aria-expanded', 'true');
        }

        function chooseMatch($lookup, index) {
            var person = ($lookup.data('matches') || [])[index];
            if (!person) return;
            var $record = $lookup.closest('.awg-family-member, .awg-child-row, .awg-card');
            $lookup.find('.awg-person-id').val(person.id);
            $lookup.find('.awg-person-input').val(person.name);
            $record.find('.awg-family-details').prop('open', true);
            ['name', 'born', 'birthplace', 'born_source', 'birthplace_source', 'died', 'deathplace', 'died_source', 'deathplace_source', 'sex'].forEach(function (field) {
                var $field = $record.find('[name$="[' + field + ']"]');
                if ($field.length) $field.val(person[field] || '');
            });
            if ($lookup.attr('data-link-only') === 'true') {
                $record.find('input[type=text]').prop('readonly', true);
                $lookup.find('.awg-person-message').text('Selected ' + person.name + '. This person will be linked; their details will not be changed.');
            } else {
                $record.find('.awg-person-profile-update').prop('hidden', false).find('input').prop('checked', false).val('1');
                setProfileEditable($record, false);
                $lookup.find('.awg-person-message').text('Selected ' + person.name + '. Their profile stays unchanged unless you choose to update it below.');
            }
            $lookup.find('.awg-person-clear').prop('hidden', false);
            closePersonList($lookup);
            $lookup.find('input').trigger('change');
            // Focus stays in the combobox during keyboard selection; also restore
            // it after a click so focus never falls into the removed option list.
            $lookup.find('.awg-person-input').trigger('focus');
        }

        $container.on('input', '.awg-person-input', function () {
            var $input = $(this), $lookup = $input.closest('.awg-person-lookup'), query = $.trim($input.val()).toLocaleLowerCase();
            if ($lookup.find('.awg-person-id').val()) {
                // An opted-in name correction edits the selected profile; it must
                // not accidentally change which existing person is linked.
                closePersonList($lookup);
                return;
            }
            if (query.length < 2) {
                closePersonList($lookup);
                $lookup.find('.awg-person-message').text('Type at least two letters to search, or enter a new name.');
                return;
            }
            showMatches($lookup, query);
        }).on('keydown', '.awg-person-input', function (event) {
            if (event.originalEvent && event.originalEvent.isComposing) return;
            var $input = $(this), $lookup = $input.closest('.awg-person-lookup');
            var open = $input.attr('aria-expanded') === 'true', index = $lookup.data('active-index');
            if (!open && !$input.prop('readonly') && !$lookup.find('.awg-person-id').val() &&
                (event.key === 'ArrowDown' || event.key === 'ArrowUp')) {
                var query = $.trim($input.val()).toLocaleLowerCase();
                if (query.length >= 2) showMatches($lookup, query);
                open = $input.attr('aria-expanded') === 'true';
                index = event.key === 'ArrowUp' ? $lookup.find('.awg-person-option').length : -1;
            }
            if (open && (event.key === 'ArrowDown' || event.key === 'ArrowUp')) {
                event.preventDefault();
                var current = typeof index === 'number' ? index : -1;
                if (event.key === 'ArrowUp' && current < 0) current = $lookup.find('.awg-person-option').length;
                activateMatch($lookup, current + (event.key === 'ArrowDown' ? 1 : -1));
            } else if (open && event.key === 'Enter') {
                event.preventDefault();
                if (index >= 0) chooseMatch($lookup, index);
                else $lookup.find('.awg-person-message').text('Use Down Arrow and Enter to select a match, or press Tab to continue with the name you typed.');
            } else if (open && event.key === 'Escape') {
                event.preventDefault();
                event.stopPropagation();
                closePersonList($lookup);
                $lookup.find('.awg-person-message').text('Suggestions closed. You can reopen them with Down Arrow.');
            } else if (open && event.key === 'Tab') {
                closePersonList($lookup);
            }
        }).on('mousedown', '.awg-person-option', function (event) {
            // Keep DOM focus on the textbox as required by an editable combobox.
            event.preventDefault();
        }).on('click', '.awg-person-option', function () {
            chooseMatch($(this).closest('.awg-person-lookup'), parseInt($(this).attr('data-index'), 10));
        }).on('click', '.awg-person-clear', function () {
            var $lookup = $(this).closest('.awg-person-lookup');
            clearPerson($lookup, false);
            $lookup.find('.awg-person-input').trigger('change').trigger('focus');
        }).on('focusout', '.awg-person-input', function () {
            var $lookup = $(this).closest('.awg-person-lookup');
            setTimeout(function () {
                if (document.activeElement !== $lookup.find('.awg-person-input')[0]) closePersonList($lookup);
            }, 0);
        });

        $container.on('change', '.awg-person-profile-update input', function () {
            var $checkbox = $(this), $record = $checkbox.closest('.awg-family-member, .awg-child-row');
            var $lookup = $record.find('.awg-person-lookup');
            setProfileEditable($record, $checkbox.prop('checked'));
            $lookup.find('.awg-person-message').text($checkbox.prop('checked')
                ? 'Changes to the name and details below will update this person’s profile when you save. To link a different person, clear the selection first.'
                : 'Linked. Their profile stays unchanged unless you choose to update it below.');
        });
    });

    function updateChildRows($group, message) {
        var $rows = $group.find('.awg-child-row');
        $rows.each(function (index) {
            var $row = $(this), child = 'Child ' + (index + 1);
            $row.children('legend').text(child);
            $row.find('.awg-remove-child').text('Remove child ' + (index + 1));
            $row.find('[data-awg-label]').each(function () {
                var $element = $(this), name = $element.attr('data-awg-label') + ' — ' + child;
                if ($element.is('span, button')) $element.text(name);
                else $element.attr('aria-label', name);
            });
            $row.find('.awg-person-suggestions').attr('aria-label', $row.find('.awg-person-label').text() + ' matches');
        });
        $group.find('.awg-add-child').prop('disabled', $rows.length >= 20);
        $group.find('.awg-child-status').text((message ? message + ' ' : '') + $rows.length +
            ($rows.length === 1 ? ' child row' : ' child rows') + ' of 20.');
    }

    $('.awg-family-editor').on('click', '.awg-add-child', function () {
        var $group = $(this).closest('.awg-family-children'), $rows = $group.find('.awg-child-rows'),
            $last = $rows.children('.awg-child-row').last();
        if ($rows.children('.awg-child-row').length >= 20) return;
        var index = 0;
        $rows.find('[name^="children["]').each(function () {
            var match = $(this).attr('name').match(/^children\[(\d+)\]/);
            if (match) index = Math.max(index, parseInt(match[1], 10) + 1);
        });
        var $row = $last.clone();
        $row.find('[name]').each(function () {
            var $input = $(this), name = $input.attr('name').replace(/children\[\d+\]/, 'children[' + index + ']');
            $input.attr('name', name);
        });
        var $picker = $row.find('.awg-person-lookup'), uid = 'awg-added-person-' + (++personLookupId);
        $picker.find('.awg-person-suggestions').attr('id', uid + '-options');
        $picker.find('.awg-person-message').attr('id', uid + '-hint');
        $picker.find('.awg-person-input').attr({'aria-controls': uid + '-options', 'aria-describedby': uid + '-hint'});
        clearPerson($picker, true);
        $rows.append($row);
        updateChildRows($group, 'Child row added.');
        $row.find('.awg-person-input').trigger('focus');
    });

    $('.awg-family-editor').on('click', '.awg-remove-child', function () {
        var $group = $(this).closest('.awg-family-children'), $rows = $group.find('.awg-child-rows'),
            $row = $(this).closest('.awg-child-row'), $focus;
        var formerNumber = $rows.children('.awg-child-row').index($row) + 1;
        if ($rows.children('.awg-child-row').length > 1) {
            $focus = $row.next().length ? $row.next() : $row.prev();
            $row.remove();
            updateChildRows($group, 'Child ' + formerNumber + ' removed from this form.');
        } else {
            clearPerson($row.find('.awg-person-lookup'), true);
            $focus = $row;
            updateChildRows($group, 'Child 1 cleared. An empty row remains.');
        }
        $focus.find('.awg-person-input').trigger('focus');
    });

    $('.awg-family-form').each(function () {
        try {
            var message = sessionStorage.getItem('awgFamilySaved');
            if (message) {
                $(this).find('.awg-family-result').addClass('awg-good').text(message);
                sessionStorage.removeItem('awgFamilySaved');
            }
        } catch (ignore) {}
    }).on('input', '[name=title]', function () {
        clearFieldError($(this));
    }).on('submit', function (e) {
        e.preventDefault();
        var $form = $(this), $button = $form.find('button[type=submit]'), $result = $form.find('.awg-family-result');
        var $title = $form.find('[name=title]');
        if ($button.attr('aria-disabled') === 'true') return;
        $result.removeClass('awg-bad awg-good').text('');
        if (!$.trim($title.val())) {
            invalidResult($result, 'Give this Family Group Sheet a title.', $title);
            return;
        }
        $button.attr('aria-disabled', 'true');
        $result.text('Saving Family Group Sheet…');
        $.post(DOKU_BASE + 'lib/exe/ajax.php', $form.serialize(), null, 'json')
            .done(function (r) {
                if (r && r.ok && r.url) {
                    try { sessionStorage.setItem('awgFamilySaved', r.message || 'Family Group Sheet saved.'); } catch (ignore) {}
                    window.location.href = r.url;
                    return;
                }
                $button.removeAttr('aria-disabled');
                invalidResult($result, (r && r.message) || 'Could not save this Family Group Sheet.');
            })
            .fail(function () {
                $button.removeAttr('aria-disabled');
                invalidResult($result, 'Could not save this Family Group Sheet. Your entries are still here. Try again.');
            });
    });

    function field(name, label, value) {
        return $('<input type="text" class="edit"/>').attr({name: name, placeholder: label, title: label}).val(value || '');
    }

    function openForm($box, mode, vals) {
        if ($box.data('awg-open')) return;
        $box.data('awg-open', true);
        var $old = $box.children().not('.awg-num').detach();
        var $f = $('<div class="awg-form"/>');
        var $name = field('name', 'Full name', vals.name);
        var $born = field('born', 'Born (date)', vals.born);
        var $bp = field('birthplace', 'Birthplace', vals.birthplace);
        var $died = field('died', 'Died (date)', vals.died);
        var $dp = field('deathplace', 'Place of death', vals.deathplace);
        var $bornSource = field('born_source', 'Birth date source', vals.born_source);
        var $birthplaceSource = field('birthplace_source', 'Birthplace source', vals.birthplace_source);
        var $diedSource = field('died_source', 'Death date source', vals.died_source);
        var $deathplaceSource = field('deathplace_source', 'Place of death source', vals.deathplace_source);
        var $err = $('<div class="awg-err"/>');
        var $save = $('<button type="button" class="button"/>').text('Save');
        var $cancel = $('<button type="button" class="button"/>').text('Cancel');
        var $sources = $('<details class="awg-fact-sources"><summary>Attach sources to dates and places (optional)</summary></details>')
            .append($('<label class="awg-family-field"/>').append($('<span/>').text('Birth date source'), $bornSource))
            .append($('<label class="awg-family-field"/>').append($('<span/>').text('Birthplace source'), $birthplaceSource))
            .append($('<label class="awg-family-field"/>').append($('<span/>').text('Death date source'), $diedSource))
            .append($('<label class="awg-family-field"/>').append($('<span/>').text('Place of death source'), $deathplaceSource));
        [$bornSource, $birthplaceSource, $diedSource, $deathplaceSource].forEach(function ($source) {
            $source.attr('maxlength', 500);
        });
        $f.append($name, $('<div class="awg-row"/>').append($born, $bp), $('<div class="awg-row"/>').append($died, $dp), $sources, $err, $save, $cancel);
        $box.append($f);
        $box.closest('.awg-chart').css('overflow', 'visible');
        $name.focus();

        function close() {
            $f.remove();
            $box.append($old);
            $box.data('awg-open', false);
        }
        $cancel.on('click', close);
        $f.on('keydown', function (e) { if (e.which === 27) close(); if (e.which === 13) $save.click(); });
        $save.on('click', function () {
            $err.text('');
            if ($.trim($name.val()) === '') { $err.text('Please enter a name.'); return; }
            var data = {
                call: 'awgenealogy',
                mode: mode,
                id: mode === 'add' ? vals.child : vals.id,
                sectok: $box.closest('.awg-chart').data('sectok'),
                name: $name.val(), born: $born.val(), birthplace: $bp.val(), born_source: $bornSource.val(),
                birthplace_source: $birthplaceSource.val(), died: $died.val(), deathplace: $dp.val(),
                died_source: $diedSource.val(), deathplace_source: $deathplaceSource.val()
            };
            if (mode === 'add') data.role = vals.role;
            $save.prop('disabled', true);
            $.post(DOKU_BASE + 'lib/exe/ajax.php', data, null, 'json')
                .done(function (r) {
                    if (r && r.ok) { window.location.reload(); }
                    else { $err.text((r && r.message) || 'Could not save.'); $save.prop('disabled', false); }
                })
                .fail(function (xhr) { $err.text('Could not save (' + xhr.status + ').'); $save.prop('disabled', false); });
        });
    }

    $(document).on('click', '.awg-chart .awg-add', function (e) {
        e.preventDefault();
        var $box = $(this).closest('.awg-box');
        openForm($box, 'add', {child: $box.data('child'), role: $box.data('role')});
    });
    $(document).on('click', '.awg-chart .awg-edit', function (e) {
        e.preventDefault();
        var $box = $(this).closest('.awg-box');
        openForm($box, 'update', {
            id: $box.data('id'), name: $box.attr('data-name'), born: $box.attr('data-born'),
            birthplace: $box.attr('data-birthplace'), born_source: $box.attr('data-born_source'),
            birthplace_source: $box.attr('data-birthplace_source'), died: $box.attr('data-died'),
            deathplace: $box.attr('data-deathplace'), died_source: $box.attr('data-died_source'),
            deathplace_source: $box.attr('data-deathplace_source')
        });
    });

    // ---------------------------------------------------------------- fillable form view
    $('.awg-formwrap').each(function () {
        var $w = $(this);
        var $form = $w.find('form.awg-form');
        var $save = $form.find('.awg-save');
        var $msg = $form.find('.awg-msg');
        var $dirty = $form.find('.awg-dirty');
        var $sections = $form.find('.awg-gensec');
        var step = 0;

        function showStep(next) {
            step = Math.max(0, Math.min($sections.length - 1, next));
            $sections.hide().eq(step).show();
            $stepLabel.text('Generation ' + (step + 1) + ' of ' + $sections.length + ' · ' +
                $.trim($sections.eq(step).find('h3').text()).replace(/^Generation \d+ · /, ''));
            $previous.prop('disabled', step === 0);
            $next.text(step === $sections.length - 1 ? 'Last generation' : 'Next generation →')
                .prop('disabled', step === $sections.length - 1);
            $choices.find('button').removeClass('awg-current').attr('aria-current', null).eq(step)
                .addClass('awg-current').attr('aria-current', 'step');
        }

        var $steps = $('<nav class="awg-stepper" aria-label="Ancestor chart generations"/>');
        var $previous = $('<button type="button" class="button awg-step-prev">← Previous</button>');
        var $stepLabel = $('<strong class="awg-step-label" aria-live="polite"/>');
        var $next = $('<button type="button" class="button awg-step-next"/>');
        var $choices = $('<div class="awg-step-choices"/>');
        $sections.each(function (i) {
            var label = $.trim($(this).find('h3').text()).replace(/^Generation \d+ · /, '');
            var $choice = $('<button type="button"/>').text(i + 1).attr('aria-label', 'Show ' + label);
            $choice.on('click', function () { showStep(i); });
            $choices.append($choice);
        });
        $steps.append($previous, $choices, $stepLabel, $next);
        $sections.first().before($steps);
        $previous.on('click', function () { showStep(step - 1); });
        $next.on('click', function () { showStep(step + 1); });
        showStep(0);

        try {
            var savedMessage = sessionStorage.getItem('awgGenealogySaved');
            if (savedMessage) {
                $msg.addClass('awg-good').text(savedMessage);
                sessionStorage.removeItem('awgGenealogySaved');
            }
        } catch (ignore) {}

        function card(n) { return $form.find('.awg-card[data-n="' + n + '"]'); }
        function nameOf($c) { return $.trim($c.find('input[name$="[name]"]').val() || ''); }
        function hasPerson($c) { return !!$c.attr('data-id') || nameOf($c) !== ''; }

        // A card unlocks once the person below it (its child on the chart) has a name.
        function refresh() {
            $form.find('.awg-card').each(function () {
                var $c = $(this), n = parseInt($c.attr('data-n'), 10);
                if (n === 1 || $c.attr('data-id')) { return; }
                var $p = card(Math.floor(n / 2));
                var open = hasPerson($p) && !$p.hasClass('awg-blocked');
                $c.toggleClass('awg-blocked', !open);
                $c.find('input').prop('disabled', !open);
                $c.find('.awg-hint').text(open ? 'Not created yet' : 'Fill in the previous generation first.');
            });
        }
        refresh();

        $form.on('input change', 'input', function () {
            $save.prop('disabled', false);
            $dirty.text('Unsaved changes');
            $msg.removeClass('awg-bad awg-good').text('');
            refresh();
        });

        $form.on('submit', function (e) {
            e.preventDefault();
            $form.find('.awg-err').remove();
            $form.find('.awg-card').removeClass('awg-has-error');
            $msg.removeClass('awg-bad awg-good').text('');
            var data = $form.serializeArray();
            data.push(
                {name: 'call', value: 'awgenealogy'}, {name: 'mode', value: 'saveform'},
                {name: 'id', value: $w.attr('data-root')}, {name: 'gens', value: $w.attr('data-gens')},
                {name: 'sectok', value: $w.attr('data-sectok')}
            );
            $save.prop('disabled', true);
            $dirty.text('Saving…');
            $.post(DOKU_BASE + 'lib/exe/ajax.php', data, null, 'json')
                .done(function (r) {
                    if (r && r.ok) {
                        var saved = r.message || 'Changes saved.';
                        if (r.created || r.updated || r.linked) saved += ' ' +
                            (r.created ? r.created + (r.created === 1 ? ' person added. ' : ' people added. ') : '') +
                            (r.updated ? r.updated + (r.updated === 1 ? ' person updated. ' : ' people updated. ') : '') +
                            (r.linked ? r.linked + (r.linked === 1 ? ' existing person linked.' : ' existing people linked.') : '');
                        try { sessionStorage.setItem('awgGenealogySaved', saved); } catch (ignore) {}
                        window.location.reload();
                        return;
                    }
                    $msg.addClass('awg-bad').text((r && r.message) || 'Could not save.');
                    var first = null;
                    $.each((r && r.errors) || {}, function (n, text) {
                        var $c = card(n);
                        $c.addClass('awg-has-error').append($('<div class="awg-err"/>').text(text));
                        if (!first) { first = $c; }
                    });
                    if (first && first[0] && first[0].scrollIntoView) { first[0].scrollIntoView({block: 'center'}); }
                    $save.prop('disabled', false);
                    $dirty.text('Unsaved changes');
                })
                .fail(function (xhr) {
                    $msg.addClass('awg-bad').text('Could not save (' + xhr.status + ').');
                    $save.prop('disabled', false);
                    $dirty.text('Unsaved changes');
                });
        });
    });
});
