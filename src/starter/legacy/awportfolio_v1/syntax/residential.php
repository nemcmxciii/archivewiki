<?php

use dokuwiki\Extension\SyntaxPlugin;

class syntax_plugin_awportfolio_residential extends SyntaxPlugin
{
    public function getType() { return 'substition'; }
    public function getPType() { return 'block'; }
    public function getSort() { return 160; }

    public function connectTo($mode)
    {
        $this->Lexer->addSpecialPattern('\{\{awportfolio>residential\}\}', $mode, 'plugin_awportfolio_residential');
    }

    public function handle($match, $state, $pos, $handler)
    {
        return true;
    }

    public function render($format, $renderer, $data)
    {
        if ($format !== 'xhtml') return true;

        /** @var helper_plugin_tag $tag */
        $tag = $this->loadHelper('tag');
        /** @var helper_plugin_pagelist $pagelist */
        $pagelist = $this->loadHelper('pagelist');
        if (!$tag || !$pagelist) return false;

        $pages = $tag->getTopic('portfolio:residential', null, 'residence');
        if (!$pages) return true;

        $renderer->info['cache'] = false;
        $pagelist->setFlags(['table', 'header', 'firsthl', 'date', 'nouser', 'desc']);
        $pagelist->startList('aw-dos-portfolio-records');

        foreach ($pages as $page) {
            $page['desc'] = $this->residenceSummary($page['id']);
            $pagelist->addPage($page);
        }

        $renderer->doc .= $pagelist->finishList();
        return true;
    }

    private function residenceSummary($id)
    {
        $fields = [];
        foreach (explode("\n", rawWiki($id)) as $line) {
            $line = trim($line);
            if (!str_starts_with($line, '|') || !str_ends_with($line, '|')) continue;

            $cells = explode('|', $line);
            if (count($cells) < 4) continue;

            $label = trim($cells[1]);
            if (!in_array($label, ['Street address', 'Unit or apartment', 'City, state, ZIP', 'Dates lived here'], true)) {
                continue;
            }
            $fields[$label] = trim(implode('|', array_slice($cells, 2, -1)));
        }

        $address = implode(', ', array_filter([
            $fields['Street address'] ?? '',
            $fields['Unit or apartment'] ?? '',
            $fields['City, state, ZIP'] ?? '',
        ], static fn($value) => $value !== ''));
        $dates = $fields['Dates lived here'] ?? '';

        return trim($address . ($dates !== '' ? ' — ' . $dates : ''));
    }
}
