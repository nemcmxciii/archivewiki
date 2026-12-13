<?php

use dokuwiki\Extension\SyntaxPlugin;

class syntax_plugin_awportfolio_records extends SyntaxPlugin
{
    public function getType() { return 'substition'; }
    public function getPType() { return 'block'; }
    public function getSort() { return 160; }

    public function connectTo($mode)
    {
        $this->Lexer->addSpecialPattern('\{\{awportfolio>(?:residential|credential)\}\}', $mode, 'plugin_awportfolio_records');
    }

    public function handle($match, $state, $pos, $handler)
    {
        if (preg_match('/\{\{awportfolio>(residential|credential)\}\}/', $match, $matches)) {
            return $matches[1];
        }
        return '';
    }

    public function render($format, $renderer, $data)
    {
        if ($format !== 'xhtml') return true;

        /** @var helper_plugin_tag $tag */
        $tag = $this->loadHelper('tag');
        /** @var helper_plugin_pagelist $pagelist */
        $pagelist = $this->loadHelper('pagelist');
        if (!$tag || !$pagelist) return false;

        $renderer->info['cache'] = false;
        if ($data === 'residential') {
            $pages = $tag->getTopic('portfolio:residential', null, 'residence');
        } elseif ($data === 'credential') {
            $pages = $tag->getTopic('portfolio:credentials', null, 'credential');
        } else {
            return false;
        }
        $caption = $data === 'residential' ? 'Residential history records' : 'Credential records';
        $empty = $data === 'residential' ? 'No residential history records yet.' : 'No credential records yet.';
        if (!$pages) {
            $renderer->doc .= '<p class="aw-dos-portfolio-empty">' . hsc($empty) . '</p>';
            return true;
        }

        $pagelist->setFlags(['table', 'header', 'firsthl', 'date', 'nouser', 'desc']);
        $pagelist->setHeader([
            'page' => $data === 'residential' ? 'Residence' : 'Credential',
            'date' => 'Wiki page date',
            'desc' => $data === 'residential' ? 'Address and dates lived here' : 'Credential and renewal details',
        ]);
        $pagelist->startList('aw-dos-portfolio-records');

        foreach ($pages as $page) {
            $page['desc'] = $data === 'residential'
                ? $this->residenceSummary($page['id'])
                : $this->credentialSummary($page['id']);
            $pagelist->addPage($page);
        }

        $table = $pagelist->finishList();
        $renderer->doc .= $table === ''
            ? '<p class="aw-dos-portfolio-empty">' . hsc($empty) . '</p>'
            : $this->accessibleTable($table, $caption);
        return true;
    }

    /**
     * Pagelist provides links, summaries, metadata and sorting. Its generated table
     * has no name, no row header cells, and no explicit header associations.
     * Add these semantics without reconstructing or changing any record data.
     */
    private function accessibleTable($table, $caption)
    {
        $table = preg_replace_callback('/<table\b[^>]*>/',
            static fn($match) => $match[0] . '<caption>' . hsc($caption) . '</caption>', $table, 1);
        $table = str_replace('<th class=', '<th scope="col" class=', $table);
        return preg_replace('/<td class="page">(.*?)<\/td>/s', '<th scope="row" class="page">$1</th>', $table);
    }

    private function residenceSummary($id)
    {
        $fields = $this->recordFields($id);

        $address = implode(', ', array_filter([
            $this->cleanValue($fields['Street address'] ?? ''),
            $this->cleanValue($fields['Unit or apartment'] ?? ''),
            $this->cleanValue($fields['City, state, ZIP'] ?? ''),
        ], static fn($value) => $value !== ''));
        $dates = $this->dateRange($fields['Dates lived here'] ?? '');

        return trim($address . ($dates !== '' ? ' — ' . $dates : ''));
    }

    private function credentialSummary($id)
    {
        $fields = $this->recordFields($id);
        $summary = [];
        foreach ([
            'Credential or program name' => 'Credential/program',
            'School or issuing organization' => 'School/issuer',
            'Date earned or completed' => 'Earned/completed',
            'Expiration or renewal date' => 'Expiration/renewal',
        ] as $field => $label) {
            $value = $this->cleanValue($fields[$field] ?? '');
            if ($value !== '') $summary[] = $label . ': ' . $value;
        }
        return implode(' · ', $summary);
    }

    private function cleanValue($value)
    {
        $value = trim($value);
        if ($value === '00/0000' || (str_starts_with($value, '@@') && str_ends_with($value, '@@'))) {
            return '';
        }
        return $value;
    }

    private function dateRange($value)
    {
        $parts = preg_split('/\s+–\s+/u', trim($value));
        $dates = array_map(fn($date) => $this->cleanValue($date), $parts);
        return implode(' – ', array_filter($dates, static fn($date) => $date !== ''));
    }

    private function recordFields($id)
    {
        $fields = [];
        foreach (explode("\n", rawWiki($id)) as $line) {
            $line = trim($line);
            if (!str_starts_with($line, '|') || !str_ends_with($line, '|')) continue;

            $cells = explode('|', $line);
            if (count($cells) < 4) continue;

            $fields[trim($cells[1])] = trim(implode('|', array_slice($cells, 2, -1)));
        }
        return $fields;
    }

}
