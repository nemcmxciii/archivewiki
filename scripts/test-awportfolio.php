<?php

namespace dokuwiki\Extension {
    class SyntaxPlugin {
        public function loadHelper($name) { return $GLOBALS['archivewikiPortfolioTestHelpers'][$name] ?? null; }
    }
}

namespace {
    $GLOBALS['archivewikiTestPages'] = [];

    function hsc($text) { return htmlspecialchars((string)$text, ENT_QUOTES | ENT_SUBSTITUTE, 'UTF-8'); }

    function rawWiki($id)
    {
        return $GLOBALS['archivewikiTestPages'][$id] ?? '';
    }

    function assertSummary($actual, $expected, $case)
    {
        if ($actual !== $expected) {
            fwrite(STDERR, "$case summary mismatch.\nExpected: $expected\nActual: $actual\n");
            exit(1);
        }
    }

    require dirname(__DIR__) . '/vendor/plugins/awportfolio/syntax/records.php';

    $plugin = (new ReflectionClass('syntax_plugin_awportfolio_records'))->newInstanceWithoutConstructor();
    foreach (['residenceSummary', 'credentialSummary'] as $methodName) {
        $methods[$methodName] = new ReflectionMethod($plugin, $methodName);
    }

    $GLOBALS['archivewikiTestPages']['credential:placeholders'] = <<<WIKI
| Credential or program name | Safety Certificate |
| School or issuing organization | Harbor Institute |
| Date earned or completed | 00/0000 |
| Expiration or renewal date | @@Expiration or renewal date (optional)@@ |
| License or certificate number and state | XX-42 |
WIKI;
    assertSummary(
        $methods['credentialSummary']->invoke($plugin, 'credential:placeholders'),
        'Credential/program: Safety Certificate · School/issuer: Harbor Institute',
        'Credential placeholders'
    );

    $GLOBALS['archivewikiTestPages']['credential:complete'] = <<<WIKI
| Credential or program name | Safety Certificate |
| School or issuing organization | Harbor Institute |
| Date earned or completed | 06/2024 |
| Expiration or renewal date | 06/2027 |
WIKI;
    assertSummary(
        $methods['credentialSummary']->invoke($plugin, 'credential:complete'),
        'Credential/program: Safety Certificate · School/issuer: Harbor Institute · Earned/completed: 06/2024 · Expiration/renewal: 06/2027',
        'Credential fields'
    );

    $GLOBALS['archivewikiTestPages']['residence:placeholders'] = <<<WIKI
| Street address | 12 Main Street |
| Unit or apartment | @@Unit or apartment@@ |
| City, state, ZIP | Example City |
| Dates lived here | 03/2024 – @@To (MM/YYYY; leave blank if current)@@ |
| Housing type | Rent |
WIKI;
    assertSummary(
        $methods['residenceSummary']->invoke($plugin, 'residence:placeholders'),
        '12 Main Street, Example City — 03/2024',
        'Residential placeholders'
    );

    // The real pagelist helper supplies table contents and sorting. This fixture
    // checks the custom plugin's semantic wrapper and meaningful empty state.
    $tag = new class {
        public $pages = [['id' => 'credential:complete']];
        public function getTopic($namespace, $sort, $tag) { return $this->pages; }
    };
    $pagelist = new class {
        public $headers = [];
        public $pages = [];
        public function setFlags($flags) { if (!in_array('header', $flags)) throw new \RuntimeException('Missing table header flag.'); }
        public function setHeader($headers) { $this->headers = $headers; }
        public function startList($class) { $this->pages = []; }
        public function addPage($page) { $this->pages[] = $page; }
        public function finishList() {
            $html = '<div class="table"><table class="inline plgn__pglist aw-dos-portfolio-records"><tr>';
            foreach ($this->headers as $class => $text) $html .= '<th class="' . $class . '">' . hsc($text) . '</th>';
            $html .= '</tr>';
            foreach ($this->pages as $page) {
                $html .= '<tr><td class="page"><a href="?id=' . hsc($page['id']) . '">Safety Certificate</a></td>' .
                    '<td class="date">2026-12-12</td><td class="desc">' . hsc($page['desc']) . '</td></tr>';
            }
            return $html . '</table></div>';
        }
    };
    $GLOBALS['archivewikiPortfolioTestHelpers'] = ['tag' => $tag, 'pagelist' => $pagelist];
    $renderer = new class { public $info = []; public $doc = ''; };
    if (!$plugin->render('xhtml', $renderer, 'credential')) throw new \RuntimeException('Could not render a credential table.');
    $required = [
        '<caption>Credential records</caption>',
        '<th scope="col" class="page">Credential</th>',
        '<th scope="col" class="date">Wiki page date</th>',
        '<th scope="col" class="desc">Credential and renewal details</th>',
        '<th scope="row" class="page"><a',
        'Safety Certificate</a></th>',
        'Credential/program: Safety Certificate',
    ];
    foreach ($required as $markup) {
        if (!str_contains($renderer->doc, $markup)) throw new \RuntimeException('Missing accessible portfolio table markup: ' . $markup);
    }
    if (($renderer->info['cache'] ?? null) !== false) throw new \RuntimeException('Portfolio records must not use a cached list.');
    $tag->pages = [];
    $renderer = new class { public $info = []; public $doc = ''; };
    $plugin->render('xhtml', $renderer, 'residential');
    if (!str_contains($renderer->doc, 'No residential history records yet.') || ($renderer->info['cache'] ?? null) !== false) {
        throw new \RuntimeException('The empty portfolio list must explain its state and remain uncached.');
    }

    echo "Portfolio summaries retain entered values, with labeled tables and explicit empty states.\n";
}
