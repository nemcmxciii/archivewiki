<?php

namespace dokuwiki\Extension {
    class SyntaxPlugin {}
}

namespace {
    $GLOBALS['archivewikiTestPages'] = [];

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

    echo "Portfolio summaries omit form placeholders and retain entered values.\n";
}
