<?php

namespace dokuwiki\Extension {
    class Plugin {}
    class ActionPlugin {}
    class SyntaxPlugin {}
    class EventHandler {}
    class Event {}
}

namespace {
    define('AUTH_READ', 1);
    define('AUTH_EDIT', 2);
    define('AUTH_CREATE', 4);
    $GLOBALS['archivewikiTestPages'] = [];
    $GLOBALS['archivewikiTestAcl'] = [];
    $GLOBALS['archivewikiTestWikiRoot'] = sys_get_temp_dir() . '/archivewiki-genealogy-test-' . getmypid() . '-' . uniqid();
    $conf = ['datadir' => 'unused'];

    function cleanID($id) { return trim((string)$id); }
    function noNS($id) { $parts = explode(':', $id); return end($parts); }
    function getNS($id) { $parts = explode(':', $id); array_pop($parts); return implode(':', $parts); }
    function page_exists($id) { return array_key_exists($id, $GLOBALS['archivewikiTestPages']); }
    function auth_quickaclcheck($id) { return $GLOBALS['archivewikiTestAcl'][$id] ?? 16; }
    function rawWiki($id) { return $GLOBALS['archivewikiTestPages'][$id] ?? ''; }
    function hsc($text) { return htmlspecialchars((string)$text, ENT_QUOTES | ENT_SUBSTITUTE, 'UTF-8'); }
    function wl($id, $more = '', $abs = false, $separator = '&')
    {
        if (is_array($more)) $more = http_build_query($more);
        return '/doku.php?id=' . rawurlencode($id) . ($more !== '' ? $separator . $more : '');
    }
    function wikiFN($id) { return $GLOBALS['archivewikiTestWikiRoot'] . '/' . sha1($id) . '.txt'; }
    function script() { return '/doku.php'; }
    function getSecurityToken() { return 'test-security-token'; }
    function checklock($id) { return false; }
    function saveWikiText($id, $text, $summary) { $GLOBALS['archivewikiTestPages'][$id] = $text; }
    function plugin_load($type, $name) { return $GLOBALS['archivewikiTestHelper'] ?? null; }
    function resolve_pageid($namespace, &$page, &$exists)
    {
        if (strpos($page, ':') === false && $namespace !== '') $page = $namespace . ':' . $page;
        $exists = page_exists($page);
    }
    function search(&$data, $dir, $function, $options, $namespace)
    {
        $prefix = str_replace('/', ':', $namespace) . ':';
        foreach (array_keys($GLOBALS['archivewikiTestPages']) as $id) {
            if (strpos($id, $prefix) !== 0) continue;
            $relative = substr($id, strlen($prefix));
            if (($options['depth'] ?? null) === 0 && strpos($relative, ':') !== false) continue;
            $data[] = ['id' => $id];
        }
    }
    function requireContains($text, $needle)
    {
        if (strpos($text, $needle) === false) {
            fwrite(STDERR, "Expected output to contain: $needle\n");
            exit(1);
        }
    }

    require dirname(__DIR__) . '/vendor/plugins/awgenealogy/helper.php';
    require dirname(__DIR__) . '/vendor/plugins/awgenealogy/action.php';
    require dirname(__DIR__) . '/vendor/plugins/awgenealogy/syntax/person.php';
    require dirname(__DIR__) . '/vendor/plugins/awgenealogy/syntax/directory.php';
    require dirname(__DIR__) . '/vendor/plugins/awgenealogy/syntax/familygroup.php';
    require dirname(__DIR__) . '/vendor/plugins/awgenealogy/syntax/newperson.php';

    mkdir($GLOBALS['archivewikiTestWikiRoot'], 0777, true);
    $GLOBALS['archivewikiTestPages'] = [
        'genealogy:alice' => "<person>\nname: Alice Example\n</person>",
        'genealogy:bob' => "<person>\nname: Bob Example\n</person>",
        'genealogy:child' => "<person>\nname: First Child\n</person>",
        'genealogy:sibling' => "<person>\nname: Second Child\n</person>",
        'genealogy:legacy' => "====== Legacy Person ======\n\nA manually written person page.",
        'genealogy:families:example' => "<family>\ntitle: Example family\nfather: genealogy:alice\nmother: genealogy:bob\nchild_1: genealogy:child\nchild_2: genealogy:sibling\n</family>",
    ];

    $helper = new \helper_plugin_awgenealogy();
    $GLOBALS['archivewikiTestHelper'] = $helper;
    foreach ([
        'genealogy:alice' => 1000000000,
        'genealogy:bob' => 1100000000,
        'genealogy:families:example' => 1200000000,
    ] as $id => $mtime) {
        file_put_contents(wikiFN($id), '');
        touch(wikiFN($id), $mtime);
    }
    $recentPeople = $helper->recentPeople(2);
    if (($recentPeople[0]['id'] ?? '') !== 'genealogy:bob' || ($recentPeople[1]['id'] ?? '') !== 'genealogy:alice') {
        fwrite(STDERR, "Recently updated people were not ordered by modification time.\n");
        exit(1);
    }
    $recentFamilies = $helper->recentFamilies(2);
    if (($recentFamilies[0]['id'] ?? '') !== 'genealogy:families:example') {
        fwrite(STDERR, "Recently updated Family Group Sheets were not ordered by modification time.\n");
        exit(1);
    }
    requireContains($helper->recentListHtml($recentPeople, 'Recently updated people'), 'Updated');

    $recentRenderer = new class { public $info = []; public $doc = ''; };
    $recentDirectorySyntax = new \syntax_plugin_awgenealogy_directory();
    $recentDirectorySyntax->render(
        'xhtml',
        $recentRenderer,
        $recentDirectorySyntax->handle('{{people>recent}}', 0, 0, null)
    );
    requireContains($recentRenderer->doc, 'Alice Example');
    requireContains($recentRenderer->doc, 'Bob Example');
    if (!array_key_exists('cache', $recentRenderer->info) || $recentRenderer->info['cache'] !== false) {
        fwrite(STDERR, "The recent people view is still cacheable.\n");
        exit(1);
    }
    $recentRenderer = new class { public $info = []; public $doc = ''; };
    $recentFamilySyntax = new \syntax_plugin_awgenealogy_familygroup();
    $recentFamilySyntax->render(
        'xhtml',
        $recentRenderer,
        $recentFamilySyntax->handle('{{families>recent}}', 0, 0, null)
    );
    requireContains($recentRenderer->doc, 'Example family');

    $parent = $helper->familyConnectionsHtml('genealogy:alice');
    requireContains($parent, 'Example family');
    requireContains($parent, 'Create a Family Group Sheet with this person');
    requireContains($parent, 'person=genealogy%3Aalice');
    requireContains($parent, 'Parent or partner');
    requireContains($parent, 'Bob Example');
    requireContains($parent, 'First Child');
    requireContains($parent, 'Second Child');

    $child = $helper->familyConnectionsHtml('genealogy:child');
    requireContains($child, 'Parents');
    requireContains($child, 'Alice Example');
    requireContains($child, 'Bob Example');
    requireContains($child, 'Siblings');
    requireContains($child, 'Second Child');

    $familyForm = $helper->familyFormHtml('genealogy:families:example');
    requireContains($familyForm, 'Find or add a person');
    requireContains($familyForm, 'Find or add a person — Parent or partner 1');
    requireContains($familyForm, 'Find or add a person — Parent or partner 2');
    requireContains($familyForm, 'Find or add a child — Child 1');
    requireContains($familyForm, 'Find or add a child — Child 2');
    requireContains($familyForm, 'aria-label="Born — Parent or partner 1"');
    requireContains($familyForm, 'aria-label="Born — Child 2"');
    requireContains($familyForm, 'Remove child 2');
    requireContains($familyForm, '2 child rows of 20.');
    requireContains($familyForm, 'Family Group Sheet title (required)');
    requireContains($familyForm, 'required maxlength="120"');
    requireContains($familyForm, 'data-people=');
    requireContains($familyForm, 'name="father[id]" value="genealogy:alice"');
    requireContains($familyForm, 'name="children[0][id]" value="genealogy:child"');
    requireContains($familyForm, 'name="parent_roles[father]" value="father"');
    requireContains($familyForm, 'name="children[0][relationship]"');
    requireContains($familyForm, 'name="father[born_source]"');
    requireContains($familyForm, 'name="father[update_profile]" value="1"');
    requireContains($familyForm, 'Dates, places, and source citations (optional)');
    requireContains($familyForm, 'Sources and research notes (optional)');
    requireContains($familyForm, 'name="union_source"');
    if (strpos($familyForm, 'How to show this person in ancestor charts') !== false ||
        strpos($familyForm, '<select name="parent_roles[') !== false) {
        fwrite(STDERR, "The Family Group Sheet form still exposes chart controls.\n");
        exit(1);
    }

    $GLOBALS['archivewikiTestPages']['genealogy:families:withnotes'] =
        "<family>\ntitle: Notes retained\nsources: Parish register\nnotes: Confirm spelling\n</family>";
    $familyWithNotesForm = $helper->familyFormHtml('genealogy:families:withnotes');
    requireContains($familyWithNotesForm, '<details class="awg-family-notes" open="open">');
    requireContains($familyWithNotesForm, 'Parish register');

    $newFamilyForm = $helper->familyFormHtml('genealogy:families:start', true);
    requireContains($newFamilyForm, 'name="parent_roles[father]" value="none"');
    // Verify programmatic relationships before JavaScript starts, including two
    // forms on a single page. Every text search has a real label, listbox, status
    // description, and unique IDs. Empty names stay editable; linked names are
    // explicitly readonly until the user clears or opts in to profile changes.
    $markup = $familyForm . $newFamilyForm;
    $doc = new \DOMDocument();
    $priorErrors = libxml_use_internal_errors(true);
    $doc->loadHTML('<?xml encoding="UTF-8"><html><body>' . $markup . '</body></html>');
    libxml_clear_errors();
    libxml_use_internal_errors($priorErrors);
    $xpath = new \DOMXPath($doc);
    $ids = [];
    foreach ($xpath->query('//*[@id]') as $elem) {
        $id = $elem->getAttribute('id');
        if (isset($ids[$id])) throw new \RuntimeException('Duplicate accessibility ID: ' . $id);
        $ids[$id] = true;
    }
    $lookups = $xpath->query('//input[@role="combobox"]');
    if ($lookups->length !== 7) throw new \RuntimeException('Expected seven person lookup inputs across the two family forms.');
    foreach ($lookups as $position => $input) {
        $label = $xpath->query('ancestor::label', $input)->item(0);
        $list = $xpath->query('//*[@id="' . $input->getAttribute('aria-controls') . '"][@role="listbox"]')->item(0);
        $hint = $xpath->query('//*[@id="' . $input->getAttribute('aria-describedby') . '"][@role="status"]')->item(0);
        if (!$label || trim($label->textContent) === '' || !$list || !$hint || !$list->hasAttribute('hidden') ||
            $input->getAttribute('aria-expanded') !== 'false' || $input->getAttribute('aria-autocomplete') !== 'list' ||
            ($position < 4) !== $input->hasAttribute('readonly')) {
            throw new \RuntimeException('Person lookup lacks a persistent label, status, matching listbox, or correct linked state.');
        }
    }
    foreach ($xpath->query('//*[@aria-label and @data-awg-label]') as $elem) {
        if (strpos($elem->getAttribute('aria-label'), $elem->getAttribute('data-awg-label')) !== 0) {
            throw new \RuntimeException('A contextual accessible name does not contain its visible label first.');
        }
    }
    if ($xpath->query('//fieldset[contains(@class,"awg-child-row")]/legend')->length !== 3 ||
        $xpath->query('//button[contains(@class,"awg-remove-child") and normalize-space(text())="Remove child 2"]')->length !== 1 ||
        $xpath->query('//div[contains(@class,"awg-family-result") and @role="status" and @tabindex="-1"]')->length !== 2) {
        throw new \RuntimeException('Child row groups, numbered remove controls, and focusable result statuses must be explicit.');
    }

    $newPersonRenderer = new class { public $info = []; public $doc = ''; };
    $newPersonSyntax = new \syntax_plugin_awgenealogy_newperson();
    $newPersonSyntax->render('xhtml', $newPersonRenderer, true);
    requireContains($newPersonRenderer->doc, 'Person’s name (required)');
    requireContains($newPersonRenderer->doc, 'class="awg-newperson-result" role="status" aria-live="polite" tabindex="-1"');
    if (($newPersonRenderer->info['cache'] ?? null) !== false) throw new \RuntimeException('New person form must not reuse a cached security token.');
    $ID = 'genealogy:families:example';
    $familyRenderer = new class { public $info = []; public $doc = ''; };
    $recentFamilySyntax->render('xhtml', $familyRenderer, ['new' => false]);
    if (($familyRenderer->info['cache'] ?? null) !== false) throw new \RuntimeException('Family form must not cache person options or security tokens.');

    $prefilledFamilyForm = $helper->familyFormHtml('genealogy:families:start', true, 'genealogy:alice');
    requireContains($prefilledFamilyForm, 'Starting with Alice Example.');
    requireContains($prefilledFamilyForm, 'name="father[id]" value="genealogy:alice"');
    $invalidPrefillForm = $helper->familyFormHtml('genealogy:families:start', true, 'genealogy:missing');
    if (strpos($invalidPrefillForm, 'Starting with') !== false) {
        fwrite(STDERR, "An unavailable person was used to prefill a Family Group Sheet.\n");
        exit(1);
    }
    requireContains($newFamilyForm, 'name="parent_roles[mother]" value="none"');
    $newPerson = $helper->newPersonText('genealogy:new_person', 'New Person', []);
    if (strpos($newPerson, 'pedigree') !== false || strpos($newPerson, 'Ancestor chart') !== false) {
        fwrite(STDERR, "New person pages still include a chart section.\n");
        exit(1);
    }
    $newFamily = $helper->newFamilyText(['title' => 'New family']);
    if (strpos($newFamily, 'pedigree') !== false || strpos($newFamily, 'ancestor chart') !== false) {
        fwrite(STDERR, "New Family Group Sheets still include chart language.\n");
        exit(1);
    }
    if (strpos($helper->genealogyNavHtml('people'), 'Ancestor chart') !== false) {
        fwrite(STDERR, "The Genealogy navigation still links to the chart.\n");
        exit(1);
    }

    $chartForm = $helper->formHtml('genealogy:alice', 2, 'genealogy:chart');
    requireContains($chartForm, 'Find an existing person or enter a new name');
    requireContains($chartForm, 'name="p[2][person_id]"');
    requireContains($chartForm, 'data-people=');
    requireContains($chartForm, 'p[1][born_source]');
    $descendants = $helper->descendantsHtml('genealogy:alice', 4);
    requireContains($descendants, 'First Child');
    requireContains($descendants, 'Biological');
    requireContains($descendants, 'Family group');
    $chartPicker = $helper->pickerHtml('genealogy:chart');
    requireContains($chartPicker, 'Alice Example');
    if (strpos($chartPicker, 'Example family') !== false) {
        fwrite(STDERR, "Family group pages were included in the person picker.\n");
        exit(1);
    }
    if (!isset($helper->allPeople()['genealogy:legacy']) || strpos($chartPicker, 'value="genealogy:legacy"') !== false) {
        fwrite(STDERR, "Legacy person pages were not preserved in the directory or were added to the chart picker.\n");
        exit(1);
    }

    class TestPost
    {
        private $data;
        public function __construct(array $data) { $this->data = $data; }
        public function arr($name) { return $this->data[$name] ?? []; }
        public function str($name) { return is_scalar($this->data[$name] ?? null) ? (string)$this->data[$name] : ''; }
        public function int($name, $default = 0) { return isset($this->data[$name]) ? (int)$this->data[$name] : $default; }
    }
    class TestInput
    {
        public $post;
        public $get;
        public function __construct(array $data, array $query = [])
        {
            $this->post = new TestPost($data);
            $this->get = new TestPost($query);
        }
    }
    $GLOBALS['INPUT'] = new TestInput([], ['person' => 'genealogy:alice']);
    $ID = 'genealogy:families:start';
    $familyPageRenderer = new class { public $info = []; public $doc = ''; };
    $newFamilySyntax = new \syntax_plugin_awgenealogy_familygroup();
    $newFamilySyntax->render('xhtml', $familyPageRenderer, ['new' => true]);
    requireContains($familyPageRenderer->doc, 'Starting with Alice Example.');
    unset($GLOBALS['INPUT']);

    $action = new \action_plugin_awgenealogy();
    $saveForm = new \ReflectionMethod($action, 'saveForm');
    $GLOBALS['INPUT'] = new TestInput([
        'gens' => 2,
        'p' => [2 => ['person_id' => 'genealogy:bob', 'name' => 'Bob Example']],
    ]);
    ob_start();
    $saveForm->invoke($action, $helper, 'genealogy:alice');
    $linkedResponse = json_decode(ob_get_clean(), true);
    if (empty($linkedResponse['ok']) || ($linkedResponse['linked'] ?? 0) !== 1) {
        fwrite(STDERR, "Selecting an existing person did not link them to the chart.\n");
        exit(1);
    }
    requireContains(rawWiki('genealogy:alice'), 'father: bob');
    requireContains(rawWiki('genealogy:bob'), 'name: Bob Example');

    $GLOBALS['archivewikiTestPages']['genealogy:alice'] = $helper->setFields(rawWiki('genealogy:alice'), ['father' => '']);
    $GLOBALS['archivewikiTestPages']['genealogy:bob'] = $helper->setFields(rawWiki('genealogy:bob'), ['father' => 'alice']);
    $GLOBALS['INPUT'] = new TestInput([
        'gens' => 2,
        'p' => [2 => ['person_id' => 'genealogy:bob', 'name' => 'Bob Example']],
    ]);
    ob_start();
    $saveForm->invoke($action, $helper, 'genealogy:alice');
    $cycleResponse = json_decode(ob_get_clean(), true);
    if (!empty($cycleResponse['ok']) || strpos(rawWiki('genealogy:alice'), 'father: bob') !== false) {
        fwrite(STDERR, "An ancestor cycle was not rejected before chart changes were saved.\n");
        exit(1);
    }
    $GLOBALS['archivewikiTestPages']['genealogy:bob'] = $helper->setFields(rawWiki('genealogy:bob'), ['father' => '']);

    $GLOBALS['INPUT'] = new TestInput([
        'gens' => 2,
        'p' => [
            2 => ['person_id' => 'genealogy:bob', 'name' => 'Bob Example'],
            3 => ['person_id' => 'genealogy:bob', 'name' => 'Bob Example'],
        ],
    ]);
    ob_start();
    $saveForm->invoke($action, $helper, 'genealogy:alice');
    $duplicateResponse = json_decode(ob_get_clean(), true);
    if (!empty($duplicateResponse['ok']) || strpos(rawWiki('genealogy:alice'), 'father: bob') !== false) {
        fwrite(STDERR, "Duplicate people were not rejected before chart changes were saved.\n");
        exit(1);
    }

    $GLOBALS['INPUT'] = new TestInput([
        'gens' => 2,
        'p' => [1 => [
            'name' => 'Alice Example',
            'born_source' => 'County register, page 12',
            'birthplace_source' => 'Parish book, entry 8',
        ]],
    ]);
    ob_start();
    $saveForm->invoke($action, $helper, 'genealogy:alice');
    $citationResponse = json_decode(ob_get_clean(), true);
    if (empty($citationResponse['ok'])) {
        fwrite(STDERR, "Saving citations from the ancestor form failed.\n");
        exit(1);
    }
    requireContains(rawWiki('genealogy:alice'), 'born_source: County register, page 12');
    requireContains(rawWiki('genealogy:alice'), 'birthplace_source: Parish book, entry 8');
    requireContains($helper->chartHtml('genealogy:alice', 2, false), 'data-born_source="County register, page 12"');

    $GLOBALS['archivewikiTestPages']['genealogy:adopted'] = "<person>\nname: Adopted Child\n</person>";
    $saveFamily = new \ReflectionMethod($action, 'saveFamily');
    $GLOBALS['INPUT'] = new TestInput([
        'title' => 'Adoptive',
        'father' => [
            'id' => 'genealogy:alice', 'name' => 'Alice Example',
            'born_source' => 'County register, page 12', 'birthplace_source' => 'Parish book, entry 8',
        ],
        'parent_roles' => ['father' => 'none'],
        'union_type' => 'co_parenting',
        'union_source' => 'Family record, page 3',
        'children' => [['id' => 'genealogy:adopted', 'name' => 'Adopted Child', 'relationship' => 'adoptive']],
    ]);
    ob_start();
    $saveFamily->invoke($action, $helper, '', true);
    $adoptiveResponse = json_decode(ob_get_clean(), true);
    if (empty($adoptiveResponse['ok'])) {
        fwrite(STDERR, "Saving family relationship metadata failed.\n");
        exit(1);
    }
    $adoptiveFamily = $helper->findFamilyBlock(rawWiki('genealogy:families:Adoptive'));
    if (!$adoptiveFamily || ($adoptiveFamily['fields']['child_1_relationship'] ?? '') !== 'adoptive' ||
        ($adoptiveFamily['fields']['parent1_role'] ?? '') !== 'none') {
        fwrite(STDERR, "Family relationship types or parent chart roles were not persisted.\n");
        exit(1);
    }
    requireContains(rawWiki('genealogy:families:Adoptive'), 'union_source: Family record, page 3');
    $adoptedFields = $helper->findBlock(rawWiki('genealogy:adopted'))['fields'];
    if (trim($adoptedFields['father'] ?? '') !== '' || trim($adoptedFields['mother'] ?? '') !== '') {
        fwrite(STDERR, "A non-biological relationship was incorrectly added to the ancestor chart.\n");
        exit(1);
    }
    $descendants = $helper->descendantsHtml('genealogy:alice', 4);
    requireContains($descendants, 'Adopted Child');
    requireContains($descendants, 'Adoptive');
    $GLOBALS['archivewikiTestPages']['genealogy:alice'] = $helper->setFields(rawWiki('genealogy:alice'), ['living' => 'yes']);
    $GLOBALS['archivewikiTestPages']['genealogy:adopted'] = $helper->setFields(rawWiki('genealogy:adopted'), ['living' => 'yes']);
    $redactedDescendants = $helper->descendantsHtml('genealogy:alice', 4, true);
    requireContains($redactedDescendants, 'Descendants of Living');
    if (strpos($redactedDescendants, 'Alice Example') !== false || strpos($redactedDescendants, 'Adopted Child') !== false) {
        fwrite(STDERR, "Living people were not redacted in the descendants view.\n");
        exit(1);
    }

    $GLOBALS['archivewikiTestPages']['genealogy:mapped'] = "<person>\nname: Role-mapped Child\n</person>";
    $GLOBALS['INPUT'] = new TestInput([
        'title' => 'Rolemapped',
        'father' => [
            'id' => 'genealogy:alice', 'name' => 'Alice Example',
            'born_source' => 'County register, page 12', 'birthplace_source' => 'Parish book, entry 8',
        ],
        'parent_roles' => ['father' => 'mother'],
        'children' => [[
            'id' => 'genealogy:mapped', 'name' => 'Role-mapped Child',
            'relationship' => 'biological', 'update_profile' => '1',
        ]],
    ]);
    ob_start();
    $saveFamily->invoke($action, $helper, '', true);
    $mappedResponse = json_decode(ob_get_clean(), true);
    if (empty($mappedResponse['ok'])) {
        fwrite(STDERR, "Saving a parent role mapping failed.\n");
        exit(1);
    }
    $mappedFields = $helper->findBlock(rawWiki('genealogy:mapped'))['fields'];
    if (trim($mappedFields['mother'] ?? '') !== 'alice' || trim($mappedFields['father'] ?? '') !== '') {
        fwrite(STDERR, "A family parent role was not mapped to the configured ancestor-chart role.\n");
        exit(1);
    }

    $GLOBALS['archivewikiTestPages']['genealogy:bob'] = $helper->setFields(rawWiki('genealogy:bob'), ['father' => 'alice']);
    $familyBefore = rawWiki('genealogy:families:example');
    $aliceBefore = rawWiki('genealogy:alice');
    $GLOBALS['INPUT'] = new TestInput([
        'title' => 'Example family',
        'father' => ['id' => 'genealogy:bob', 'name' => 'Bob Example'],
        'children' => [['id' => 'genealogy:alice', 'name' => 'Alice Example']],
    ]);
    $saveFamily = new \ReflectionMethod($action, 'saveFamily');
    ob_start();
    $saveFamily->invoke($action, $helper, 'genealogy:families:example', false);
    $familyCycleResponse = json_decode(ob_get_clean(), true);
    if (!empty($familyCycleResponse['ok']) || rawWiki('genealogy:families:example') !== $familyBefore ||
        rawWiki('genealogy:alice') !== $aliceBefore) {
        fwrite(STDERR, "A family group that creates an ancestry cycle was not rejected safely.\n");
        exit(1);
    }

    $GLOBALS['archivewikiTestPages']['genealogy:alice'] = $helper->setFields(rawWiki('genealogy:alice'), [
        'born' => '1800',
        'born_source' => 'County register, page 12',
    ]);
    $aliceBeforeLink = rawWiki('genealogy:alice');
    $GLOBALS['INPUT'] = new TestInput([
        'title' => 'Linkonly',
        'father' => ['id' => 'genealogy:alice', 'name' => 'Alice Example', 'born' => '1801'],
        'parent_roles' => ['father' => 'none'],
    ]);
    ob_start();
    $saveFamily->invoke($action, $helper, '', true);
    $linkOnlyResponse = json_decode(ob_get_clean(), true);
    if (empty($linkOnlyResponse['ok']) || rawWiki('genealogy:alice') !== $aliceBeforeLink) {
        fwrite(STDERR, "Linking an existing person changed their profile without opt-in.\n");
        exit(1);
    }

    $childBeforeLink = rawWiki('genealogy:child');
    $GLOBALS['INPUT'] = new TestInput([
        'title' => 'Linkchild',
        'father' => ['id' => 'genealogy:alice', 'name' => 'Alice Example'],
        'parent_roles' => ['father' => 'father'],
        'children' => [[
            'id' => 'genealogy:child', 'name' => 'First Child', 'relationship' => 'biological',
        ]],
    ]);
    ob_start();
    $saveFamily->invoke($action, $helper, '', true);
    $linkChildResponse = json_decode(ob_get_clean(), true);
    if (empty($linkChildResponse['ok']) || rawWiki('genealogy:child') !== $childBeforeLink) {
        fwrite(STDERR, "Linking an existing child changed their profile or parent links without opt-in.\n");
        exit(1);
    }

    $GLOBALS['INPUT'] = new TestInput([
        'title' => 'Updateprofile',
        'father' => [
            'id' => 'genealogy:alice', 'name' => 'Alice Example',
            'born' => '1801', 'born_source' => 'Updated source', 'update_profile' => '1',
        ],
        'parent_roles' => ['father' => 'none'],
    ]);
    ob_start();
    $saveFamily->invoke($action, $helper, '', true);
    $profileUpdateResponse = json_decode(ob_get_clean(), true);
    $aliceAfterOptIn = $helper->findBlock(rawWiki('genealogy:alice'))['fields'];
    if (empty($profileUpdateResponse['ok']) || ($aliceAfterOptIn['born'] ?? '') !== '1801' ||
        ($aliceAfterOptIn['born_source'] ?? '') !== 'Updated source') {
        fwrite(STDERR, "The explicit profile update option did not update the linked person.\n");
        exit(1);
    }

    $aliceBeforeDuplicate = rawWiki('genealogy:alice');
    $GLOBALS['INPUT'] = new TestInput([
        'title' => 'Duplicateentry',
        'father' => ['name' => 'alice'],
        'parent_roles' => ['father' => 'none'],
    ]);
    ob_start();
    $saveFamily->invoke($action, $helper, '', true);
    $duplicateNameResponse = json_decode(ob_get_clean(), true);
    if (!empty($duplicateNameResponse['ok']) || rawWiki('genealogy:alice') !== $aliceBeforeDuplicate) {
        fwrite(STDERR, "An unselected existing person was silently updated or duplicated.\n");
        exit(1);
    }

    $GLOBALS['archivewikiTestAcl']['genealogy:bob'] = 0;
    $private = $helper->familyConnectionsHtml('genealogy:alice');
    requireContains($private, 'Private');
    if (strpos($private, 'Bob Example') !== false) {
        fwrite(STDERR, "Private person name was exposed in family connections.\n");
        exit(1);
    }
    $GLOBALS['archivewikiTestPages']['genealogy:alice'] = $helper->setFields(rawWiki('genealogy:alice'), ['father' => 'bob']);
    $ID = 'genealogy:alice';
    $personSyntax = new \syntax_plugin_awgenealogy_person();
    $personRenderer = new class { public $info = []; public $doc = ''; };
    $personSyntax->render('xhtml', $personRenderer, $helper->findBlock(rawWiki('genealogy:alice'))['fields']);
    requireContains($personRenderer->doc, '<dt>Father</dt><dd>Private</dd>');
    requireContains($personRenderer->doc, 'Updated source');
    if (strpos($personRenderer->doc, 'Bob Example') !== false) {
        fwrite(STDERR, "A private parent name was exposed on the person page.\n");
        exit(1);
    }

    unset(
        $GLOBALS['archivewikiTestPages']['genealogy:families:example'],
        $GLOBALS['archivewikiTestPages']['genealogy:families:Adoptive'],
        $GLOBALS['archivewikiTestPages']['genealogy:families:Rolemapped'],
        $GLOBALS['archivewikiTestPages']['genealogy:families:Linkonly'],
        $GLOBALS['archivewikiTestPages']['genealogy:families:Linkchild'],
        $GLOBALS['archivewikiTestPages']['genealogy:families:Updateprofile'],
        $GLOBALS['archivewikiTestPages']['genealogy:families:withnotes']
    );
    $empty = $helper->familyConnectionsHtml('genealogy:alice');
    requireContains($empty, 'No Family Group Sheets are linked yet.');
    requireContains($empty, 'Create a Family Group Sheet');

    foreach (glob($GLOBALS['archivewikiTestWikiRoot'] . '/*') as $path) unlink($path);
    rmdir($GLOBALS['archivewikiTestWikiRoot']);
    echo "Genealogy workflow checks passed.\n";
}
