<?php

use dokuwiki\Extension\SyntaxPlugin;

/** Form-based family group sheets and a local index of those sheets. */
class syntax_plugin_awgenealogy_familygroup extends SyntaxPlugin
{
    public function getType() { return 'substition'; }
    public function getPType() { return 'block'; }
    public function getSort() { return 160; }

    public function connectTo($mode)
    {
        $this->Lexer->addSpecialPattern('\{\{familygroup>new\}\}', $mode, 'plugin_awgenealogy_familygroup');
        $this->Lexer->addSpecialPattern('\{\{familygroup>\}\}', $mode, 'plugin_awgenealogy_familygroup');
        $this->Lexer->addSpecialPattern('\{\{families>\}\}', $mode, 'plugin_awgenealogy_familygroup');
        $this->Lexer->addSpecialPattern('\{\{families>recent\}\}', $mode, 'plugin_awgenealogy_familygroup');
        $this->Lexer->addSpecialPattern('<family>.*?</family>', $mode, 'plugin_awgenealogy_familygroup');
    }

    public function handle($match, $state, $pos, $handler)
    {
        if (strpos($match, '<family>') === 0) return ['suppress' => true];
        if ($match === '{{families>recent}}') return ['recent' => true];
        if ($match === '{{families>}}') return ['directory' => true];
        return ['new' => $match === '{{familygroup>new}}'];
    }

    public function render($format, $renderer, $data)
    {
        if ($format !== 'xhtml') return true;
        if (!empty($data['suppress'])) return true;
        global $ID;
        /** @var helper_plugin_awgenealogy $h */
        $h = plugin_load('helper', 'awgenealogy');
        if (!empty($data['recent'])) {
            $renderer->info['cache'] = false;
            $renderer->doc .= $h->recentListHtml($h->recentFamilies(), 'Recently updated Family Group Sheets');
            return true;
        }
        if (!empty($data['directory'])) {
            $renderer->info['cache'] = false;
            $families = $h->allFamilies();
            if (!$families) {
                $renderer->doc .= $h->genealogyNavHtml('families') .
                    '<p class="awg-family-empty">No Family Group Sheets yet. Create one using the form above.</p>';
                return true;
            }
            $renderer->doc .= $h->genealogyNavHtml('families') .
                '<div class="awg-family-directory"><label><span>Find a Family Group Sheet by name, date, or place</span>' .
                '<input type="search" class="awg-family-search" placeholder="Search names, dates, or places" autocomplete="off" /></label>' .
                '<p class="awg-family-count" role="status">' . count($families) . (count($families) === 1 ? ' Family Group Sheet' : ' Family Group Sheets') . '</p><ul>';
            foreach ($families as $id => $title) {
                $block = $h->findFamilyBlock(rawWiki($id));
                $fields = $block['fields'] ?? [];
                $members = [];
                foreach (['father', 'mother'] as $role) {
                    $pid = $h->resolveRef($fields[$role] ?? '', $id);
                    if ($pid !== '') {
                        $person = $h->getPerson($pid);
                        $members[] = !empty($person['private']) ? 'Private' : ($person['fields']['name'] ?? $h->titleFromId($pid));
                    }
                }
                $relationships = [];
                foreach ($fields as $key => $ref) {
                    if (!preg_match('/^child_[0-9]+$/', $key)) continue;
                    $pid = $h->resolveRef($ref, $id);
                    $person = $pid !== '' ? $h->getPerson($pid) : null;
                    if ($person) {
                        $members[] = !empty($person['private']) ? 'Private' : ($person['fields']['name'] ?? $h->titleFromId($pid));
                        $number = substr($key, strlen('child_'));
                        $relationships[] = $h->childRelationshipLabel($fields['child_' . $number . '_relationship'] ?? 'biological');
                    }
                }
                $unionType = $h->unionTypeLabel($fields['union_type'] ?? '');
                $search = implode(' ', array_merge([$title, $unionType, $fields['marriage_date'] ?? '', $fields['marriage_place'] ?? '', $fields['union_source'] ?? ''], $relationships, $members));
                $needle = function_exists('mb_strtolower') ? mb_strtolower($search, 'UTF-8') : strtolower($search);
                $renderer->doc .= '<li data-search="' . hsc($needle) . '"><a href="' . wl($id) . '">' . hsc($title) . '</a>' .
                    ($unionType !== '' ? '<small class="awg-family-union">' . hsc($unionType) . '</small>' : '') .
                    ($relationships ? '<small class="awg-family-union">' . hsc(implode(' · ', array_unique($relationships))) . '</small>' : '') .
                    ($members ? '<span>' . hsc(implode(' · ', $members)) . '</span>' : '') . '</li>';
            }
            $renderer->doc .= '</ul><p class="awg-family-none" hidden>No Family Group Sheets match that search.</p></div>';
            return true;
        }

        $isNew = !empty($data['new']);
        if ($isNew && $ID !== 'genealogy:families:start') {
            $renderer->doc .= '<p class="awg-family-empty">Create a Family Group Sheet from the Family Group Sheets page.</p>';
            return true;
        }
        if (!$isNew && !$h->findFamilyBlock(rawWiki($ID))) {
            $renderer->doc .= '<p class="awg-family-empty">This page does not contain a Family Group Sheet yet.</p>';
            return true;
        }
        global $INPUT;
        $prefillPerson = $isNew && isset($INPUT->get) ? $INPUT->get->str('person') : '';
        $renderer->info['cache'] = false;
        $renderer->doc .= $h->familyFormHtml($ID, $isNew, $prefillPerson);
        return true;
    }
}
