<?php
// Router for PHP's built-in server. Mirrors DokuWiki's .htaccess protections, refuses any request whose Host
// header is not loopback (DNS-rebinding guard), and requires a per-launch secret so that only the ArchiveWiki
// window (not other apps or web pages on this Mac) can use the wiki. DokuWiki's one-time password-reset link
// is the sole unauthenticated exception, so it can be opened from the user's mail app in a browser.
$host = strtolower(preg_replace('/:\d+$/', '', $_SERVER['HTTP_HOST'] ?? ''));
$uri  = $_SERVER['REQUEST_URI'] ?? '/';
$parsedPath = parse_url($uri, PHP_URL_PATH);
$path = is_string($parsedPath) ? rawurldecode($parsedPath) : '';

function archivewiki_private_path($relative)
{
    // Most Mac volumes are case insensitive. A URL with another spelling
    // must not bypass the protected-root or hidden-file policy.
    return preg_match('#^/(?:data|conf|bin|inc|vendor)(?:/|$)#i', $relative) === 1
        || preg_match('#/\.#', $relative) === 1;
}

function archivewiki_safe_document_path($path)
{
    if ($path === '' || $path[0] !== '/' || str_starts_with($path, '//') ||
        preg_match('/[\x00-\x1f\x7f]/', $path) ||
        str_contains($path, '\\') || str_contains($path, '..') ||
        archivewiki_private_path(preg_replace('#/+#', '/', $path))) {
        return false;
    }
    // Check the nearest existing ancestor, including script paths followed
    // by PATH_INFO. Even an allowed URL must not resolve through a symlink
    // into private wiki storage or outside the document root.
    $root = realpath($_SERVER['DOCUMENT_ROOT'] ?? '');
    if ($root === false) return false;
    $candidate = $root . $path;
    while ($candidate !== $root) {
        $resolved = realpath($candidate);
        if ($resolved !== false) {
            if ($resolved === $root) return true;
            if (!str_starts_with($resolved, $root . '/')) return false;
            return !archivewiki_private_path(substr($resolved, strlen($root)));
        }
        if (is_link($candidate)) return false; // dangling link or unresolved target
        $parent = dirname($candidate);
        if ($parent === $candidate || ($parent !== $root && !str_starts_with($parent, $root . '/'))) {
            return false;
        }
        $candidate = $parent;
    }
    return true;
}


function archivewiki_valid_password_reset_token($token)
{
    return is_string($token) && preg_match('/\A[a-f0-9]{32}\z/', $token) === 1;
}

function archivewiki_is_password_reset_request($path)
{
    if ($path !== '/doku.php' || !in_array($_SERVER['REQUEST_METHOD'] ?? '', ['GET', 'POST'], true)) {
        return false;
    }

    $action = $_GET['do'] ?? $_POST['do'] ?? '';
    $token = $_GET['pwauth'] ?? $_POST['pwauth'] ?? $_POST['token'] ?? '';
    return $action === 'resendpwd' && archivewiki_valid_password_reset_token($token);
}

function archivewiki_is_password_reset_asset($path, $host)
{
    if (($_SERVER['REQUEST_METHOD'] ?? '') !== 'GET') {
        return false;
    }

    $referer = parse_url($_SERVER['HTTP_REFERER'] ?? '');
    if (!is_array($referer) || strtolower($referer['host'] ?? '') !== $host || ($referer['path'] ?? '') !== '/doku.php') {
        return false;
    }
    $request = parse_url('http://' . ($_SERVER['HTTP_HOST'] ?? ''));
    if (($referer['port'] ?? 80) !== ($request['port'] ?? 80)) {
        return false;
    }
    parse_str($referer['query'] ?? '', $referer_query);
    if (($referer_query['do'] ?? '') !== 'resendpwd' || !archivewiki_valid_password_reset_token($referer_query['pwauth'] ?? '')) {
        return false;
    }

    if ($path === '/lib/exe/fetch.php') {
        parse_str($_SERVER['QUERY_STRING'] ?? '', $asset_query);
        return in_array($asset_query['media'] ?? '', [
            'wiki:logo.svg', 'logo.svg', 'wiki:logo.png', 'logo.png', 'wiki:logo_dark.png', 'logo_dark.png',
        ], true);
    }

    return in_array($path, ['/lib/exe/css.php', '/lib/exe/js.php', '/lib/exe/manifest.php'], true)
        || preg_match('#^/lib/(?:images|tpl|plugins)/.*\.(?:css|js|png|jpe?g|gif|svg|ico|webp|woff2?|ttf)$#i', $path) === 1;
}

if (!in_array($host, ['127.0.0.1', 'localhost'], true)
    || !str_starts_with($uri, '/') || str_starts_with($uri, '//')
    || !archivewiki_safe_document_path($path)) {
    http_response_code(403);
    echo 'Forbidden';
    return true;
}

$password_reset_request = archivewiki_is_password_reset_request($path);
$password_reset_asset = archivewiki_is_password_reset_asset($path, $host);
$token = getenv('ARCHIVEWIKI_TOKEN');
if ($token) {
    $given  = isset($_GET['aw']) && is_string($_GET['aw']) ? $_GET['aw'] : '';
    $cookie = isset($_COOKIE['aw_session']) && is_string($_COOKIE['aw_session']) ? $_COOKIE['aw_session'] : '';
    if ($given !== '' && hash_equals($token, $given)) {
        // First request from the app: set the session cookie, then reload the same URL without the secret.
        setcookie('aw_session', $token, ['path' => '/', 'httponly' => true, 'samesite' => 'Strict']);
        $q = $_GET;
        unset($q['aw']);
        header('Location: ' . (parse_url($uri, PHP_URL_PATH) ?: '/') . ($q ? '?' . http_build_query($q) : ''));
        return true;
    }
    if (($cookie === '' || !hash_equals($token, $cookie)) && !$password_reset_request && !$password_reset_asset) {
        http_response_code(403);
        echo 'Forbidden';
        return true;
    }
}

// All authorized wiki requests share this per-profile lock. Backup capture holds
// it exclusively only while copying the source tree; the request keeps its
// handle until shutdown, including stock DokuWiki scripts served by this router.
$backup_lock_path = getenv('ARCHIVEWIKI_BACKUP_LOCK');
if ($backup_lock_path !== false && $backup_lock_path !== '') {
    $backup_lock = @fopen($backup_lock_path, 'rb');
    if (!$backup_lock || !flock($backup_lock, LOCK_SH)) {
        if (is_resource($backup_lock)) fclose($backup_lock);
        http_response_code(503);
        header('Retry-After: 2');
        echo 'ArchiveWiki could not prepare this request. Try again in a moment.';
        return true;
    }
    register_shutdown_function(static function () use ($backup_lock) {
        flock($backup_lock, LOCK_UN);
        fclose($backup_lock);
    });
}

if ($password_reset_request) {
    header('Cache-Control: no-store, private');
}

$continue_draft = $path === '/doku.php' && ($_POST['aw_continue_draft'] ?? null) === '1';
if ($continue_draft || str_starts_with($path, '/_archivewiki/')) {
    // PHP's built-in server skips auto_prepend_file when this router handles a request itself.
    // Use the same profile-specific session as the stock wiki before loading DokuWiki.
    $session_preload = ini_get('auto_prepend_file');
    if ($session_preload && $session_preload !== 'none') require_once $session_preload;
}

function archivewiki_draft_snapshot(\dokuwiki\Draft $draft): ?array
{
    $filename = $draft->getDraftFilename();
    if (!$draft->isDraftAvailable()) return null;
    // Use the base revision stored by DokuWiki, rather than the draft file's own timestamp.
    $contents = io_readFile($filename, false);
    if (!$contents) return null;
    $stored = @unserialize($contents, ['allowed_classes' => false]);
    if (!is_array($stored) || !is_string($stored['text'] ?? null) ||
        !is_string($stored['prefix'] ?? null) || !is_string($stored['suffix'] ?? null)) {
        return null;
    }
    return [
        'text' => cleanText(con($stored['prefix'], $stored['text'], $stored['suffix'], true)),
        'base' => is_int($stored['date'] ?? null) ? $stored['date'] : null,
        'editedAt' => (int) @filemtime($filename),
    ];
}

function archivewiki_draft_summary(string $id, array $draft): array
{
    $limit = \dokuwiki\Utf8\PhpString::substr(...);
    $preview = $limit($draft['text'], 0, 6000);
    $title = '';
    if (preg_match('/^[ \t]*(={2,6})[ \t]+(.+?)[ \t]+\1[ \t]*$/m', $preview, $heading, PREG_OFFSET_CAPTURE)) {
        $title = $heading[2][0];
        $preview = substr_replace($preview, '', $heading[0][1], strlen($heading[0][0]));
    }
    if ($title === '' && page_exists($id)) $title = p_get_first_heading($id) ?? '';
    if ($title === '') {
        $title = preg_match('/^journal:note_\d{4}-\d{2}-\d{2}_\d{6}(?:_[a-f0-9]{8})?$/', $id)
            ? 'Untitled Quick Note'
            : str_replace('_', ' ', noNS($id));
    }
    $preview = preg_replace('/^[ \t]*(?:\{\{[^\n]*\}\}[ \t]*$|[*-][ \t]+)/m', '', $preview) ?? $preview;
    $preview = preg_replace('/^[ \t]*(={2,6})[ \t]+(.+?)[ \t]+\1[ \t]*$/m', '$2', $preview) ?? $preview;
    $preview = preg_replace_callback(
        '~<nowiki>(?<literal>.*?)</nowiki>|(?<punctuation>[.!?;:]?)\[\[[^\[\]|\r\n]+\|(?<label>[^\[\]\r\n]+)\]\]|\*\*|__~s',
        static function (array $token): string {
            if (!isset($token['label'])) return $token['literal'] ?? '';
            // A link inserted after a sentence can be adjacent to its punctuation in the draft.
            $separator = $token['punctuation'] === '' ? '' : $token['punctuation'] . ' ';
            return $separator . $token['label'];
        },
        $preview
    ) ?? $preview;
    $excerpt = trim(preg_replace('/\s+/u', ' ', $preview) ?? '');
    return [
        'id' => $id,
        'title' => $limit($title, 0, 150),
        'excerpt' => $limit($excerpt, 0, 180) . ($limit($excerpt, 180, 1) === '' ? '' : '…'),
        'editedAt' => $draft['editedAt'],
    ];
}

if ($continue_draft) {
    header('Cache-Control: no-store, private');
    require_once $_SERVER['DOCUMENT_ROOT'] . '/inc/init.php';
    $id = cleanID($INPUT->post->str('id'));
    $exists = $id !== '' && page_exists($id);
    if ($id === '' || !checkSecurityToken() ||
        auth_quickaclcheck($id) < ($exists ? AUTH_EDIT : AUTH_CREATE)) {
        http_response_code(403);
        echo 'This draft could not be opened. Return to Home and try again.';
        return true;
    }
    $client = $INPUT->server->str('REMOTE_USER') ?: clientIP(true);
    $draft = archivewiki_draft_snapshot(new \dokuwiki\Draft($id, $client));
    $current = $exists ? (int) @filemtime(wikiFN($id)) : 0;
    if ($draft === null) {
        msg('This draft is no longer available.', -1);
        $action = 'show';
        if (!$exists) $id = $conf['start'];
    } elseif ($draft['base'] !== $current || ($exists && $current === 0)) {
        msg('The saved page changed after this draft started. Compare the two versions before continuing.', -1);
        $action = 'draft';
    } else {
        $action = 'recover';
        // A nonzero date still detects a conflict if another session creates this new page.
        $INPUT->post->set('date', max(1, $current));
        $INPUT->post->set('wikitext', $draft['text']);
    }
    // Serve the native /doku.php editor or comparison in this request with server-owned inputs.
    foreach (['rev', 'at', 'range', 'prefix', 'suffix', 'summary', 'idx', 'changecheck'] as $parameter) {
        $INPUT->remove($parameter);
    }
    if ($action !== 'recover') $INPUT->remove('wikitext');
    $INPUT->post->set('id', $id);
    $INPUT->post->set('do', $action);
    unset($_SERVER['HTTP_X_DOKUWIKI_DO']);
    require $_SERVER['DOCUMENT_ROOT'] . '/doku.php';
    return true;
}

if ($path === '/_archivewiki/drafts') {
    header('Cache-Control: no-store, private');
    header('Content-Type: application/json; charset=utf-8');
    $method = $_SERVER['REQUEST_METHOD'] ?? '';
    if (!in_array($method, ['GET', 'POST'], true)) {
        http_response_code(405);
        header('Allow: GET, POST');
        return true;
    }

    require_once $_SERVER['DOCUMENT_ROOT'] . '/inc/init.php';
    $client = $INPUT->server->str('REMOTE_USER') ?: clientIP(true);
    $indexFile = getCacheName("archivewiki drafts\n$client", '.aw-drafts');
    $ids = is_file($indexFile) ? json_decode(io_readFile($indexFile, false), true) : [];
    $ids = is_array($ids) ? array_filter($ids, 'is_string') : [];

    if ($method === 'POST') {
        $ID = cleanID($INPUT->post->str('id'));
        $exists = $ID !== '' && page_exists($ID);
        if ($ID === '' || !checkSecurityToken() ||
            auth_quickaclcheck($ID) < ($exists ? AUTH_EDIT : AUTH_CREATE)) {
            http_response_code(403);
            return true;
        }
        if ($INPUT->post->str('release') === '1') {
            unlock($ID);
            http_response_code(204);
            return true;
        }

        $INFO = pageinfo();
        if (!$exists && $INPUT->post->int('date') === 1) {
            // The native editor keeps a nonzero conflict sentinel until the first page save.
            $INPUT->post->set('date', 0);
        }
        $draft = new \dokuwiki\Draft($ID, $client);
        if (!$draft->saveDraft()) {
            http_response_code(409);
            return true;
        }
        $ids = array_values(array_unique(array_merge([$ID], $ids)));
        if (!io_saveFile($indexFile, json_encode(array_slice($ids, 0, 100)), false)) {
            http_response_code(500);
            return true;
        }
        echo json_encode(['saved' => true]);
        return true;
    }

    $details = $INPUT->get->str('details') === '1';
    $drafts = [];
    foreach ($ids as $id) {
        if (auth_quickaclcheck($id) < (page_exists($id) ? AUTH_EDIT : AUTH_CREATE)) continue;
        $draft = new \dokuwiki\Draft($id, $client);
        if ($details) {
            $snapshot = archivewiki_draft_snapshot($draft);
            if ($snapshot !== null) $drafts[] = archivewiki_draft_summary($id, $snapshot);
        } elseif ($draft->isDraftAvailable()) {
            $drafts[] = $id;
        }
        if (count($drafts) >= 10) break;
    }
    echo json_encode($details ? ['drafts' => $drafts, 'sectok' => getSecurityToken()] : $drafts, JSON_INVALID_UTF8_SUBSTITUTE);
    return true;
}

if ($path === '/_archivewiki/page-titles') {
    header('Cache-Control: no-store, private');
    header('Content-Type: application/json; charset=utf-8');
    $method = $_SERVER['REQUEST_METHOD'] ?? '';
    if (!in_array($method, ['GET', 'POST'], true)) {
        http_response_code(405);
        header('Allow: GET, POST');
        echo '[]';
        return true;
    }

    require_once $_SERVER['DOCUMENT_ROOT'] . '/inc/init.php';
    if ($method === 'GET') {
        $query = $_GET['q'] ?? '';
        if (!is_string($query) || strlen($query) > 480 || !preg_match('//u', $query)) {
            http_response_code(422);
            echo '[]';
            return true;
        }
        $query = trim($query);
        // Search visible headings as well as IDs, regardless of the wiki's navigation display settings.
        $pages = $query === '' ? [] : (new \dokuwiki\Search\MetadataSearch())->pageLookup($query, true, true);
        $pages = array_slice($pages, 0, 50, true);
    } else {
        $pages = [];
        $ids = $_POST['page'] ?? [];
        if (is_array($ids)) {
            foreach (array_slice($ids, 0, 50) as $id) {
                if (is_string($id) && $id !== '' && strlen($id) <= 480 && cleanID($id) === $id) {
                    $pages[$id] = null;
                }
            }
        }
    }

    $matches = [];
    foreach (\dokuwiki\Search\MetadataSearch::filterPages($pages) as $id => $title) {
        $id = (string) $id;
        $title = $title ?: p_get_first_heading($id, METADATA_DONT_RENDER);
        $matches[] = [
            'id' => $id,
            'title' => $title ?: str_replace('_', ' ', noNSorNS($id)),
        ];
    }
    echo json_encode($matches, JSON_UNESCAPED_UNICODE | JSON_INVALID_UTF8_SUBSTITUTE);
    return true;
}

if ($path === '/_archivewiki/page-check') {
    header('Cache-Control: no-store');
    header('Content-Type: application/json; charset=utf-8');

    if (($_SERVER['REQUEST_METHOD'] ?? '') !== 'POST') {
        http_response_code(405);
        header('Allow: POST');
        echo json_encode(['error' => 'Use POST to check a page title.']);
        return true;
    }

    $title = $_POST['title'] ?? null;
    if (!is_string($title) || trim($title) === '' || strlen($title) > 480) {
        http_response_code(422);
        echo json_encode(['error' => 'Enter a page title up to 120 characters long.']);
        return true;
    }

    $titleLength = preg_match_all('/./us', $title);
    if ($titleLength === false || $titleLength > 120) {
        http_response_code(422);
        echo json_encode(['error' => 'Enter a page title up to 120 characters long.']);
        return true;
    }

    require_once $_SERVER['DOCUMENT_ROOT'] . '/inc/init.php';
    $title = str_replace([':', ';', '/', '\\'], ' ', trim($title));
    $id = cleanID($title);
    if ($id === '' || strlen($id) > 220 || strpos($id, ':') !== false) {
        http_response_code(422);
        echo json_encode(['error' => 'Use a shorter title containing letters or numbers.']);
        return true;
    }

    echo json_encode([
        'id' => $id,
        'exists' => page_exists($id),
    ], JSON_UNESCAPED_UNICODE);
    return true;
}

if ($path === '/_archivewiki/note-filing') {
    header('Cache-Control: no-store, private');
    header('Content-Type: application/json; charset=utf-8');
    $method = $_SERVER['REQUEST_METHOD'] ?? '';
    if (!in_array($method, ['GET', 'POST'], true)) {
        http_response_code(405);
        header('Allow: GET, POST');
        return true;
    }

    require_once $_SERVER['DOCUMENT_ROOT'] . '/inc/init.php';
    $sections = ['journal', 'reference', 'genealogy', 'portfolio'];
    $section = $INPUT->str('section');
    $notePattern = '/\Anote_\d{4}-\d{2}-\d{2}_\d{6}_[a-f0-9]{8}\z/';
    if ($method === 'GET' && $INPUT->has('section')) {
        if (!in_array($section, $sections, true)) {
            http_response_code(422);
            echo '[]';
            return true;
        }
        $notes = [];
        $files = glob($conf['datadir'] . '/' . $section . '/note_*.txt') ?: [];
        rsort($files, SORT_STRING);
        foreach ($files as $file) {
            $name = basename($file, '.txt');
            if (!preg_match($notePattern, $name)) continue;
            $id = "$section:$name";
            if (isHiddenPage($id) || auth_quickaclcheck($id) < AUTH_READ) continue;
            $notes[] = ['id' => $id, 'title' => p_get_first_heading($id) ?: str_replace('_', ' ', $name)];
            if (count($notes) === 20) break;
        }
        echo json_encode($notes, JSON_UNESCAPED_UNICODE | JSON_INVALID_UTF8_SUBSTITUTE);
        return true;
    }

    $source = $INPUT->str('id');
    $basename = noNS($source);
    $sourceSection = getNS($source);
    $rename = plugin_load('action', 'move_rename');
    if (!in_array($sourceSection, $sections, true) || !preg_match($notePattern, $basename) ||
        !page_exists($source) || auth_quickaclcheck($source) < AUTH_EDIT || !$rename) {
        http_response_code(403);
        echo json_encode(['error' => 'This note is unavailable for filing.']);
        return true;
    }
    if ($method === 'GET') {
        if (!$rename->renameOkay($source)) {
            http_response_code(409);
            echo json_encode(['error' => 'Finish editing this note before filing it.']);
            return true;
        }
        $options = [];
        foreach ($sections as $candidate) {
            if ($candidate === $sourceSection) continue;
            $destination = "$candidate:$basename";
            if (!page_exists($destination) && auth_quickaclcheck($destination) >= AUTH_CREATE) {
                $options[] = $candidate;
            }
        }
        echo json_encode(['sections' => $options, 'token' => getSecurityToken()]);
        return true;
    }

    if (!checkSecurityToken() || !in_array($section, $sections, true) || $sourceSection === $section) {
        http_response_code(403);
        echo json_encode(['error' => 'Choose an available section and try again.']);
        return true;
    }
    $destination = "$section:$basename";
    if (auth_quickaclcheck($destination) < AUTH_CREATE || page_exists($destination)) {
        http_response_code(409);
        echo json_encode(['error' => 'This note cannot be moved to that section. Choose another section.']);
        return true;
    }

    $client = $INPUT->server->str('REMOTE_USER') ?: clientIP(true);
    if (is_file(getCacheName("$client\n$source", '.draft'))) {
        http_response_code(409);
        echo json_encode(['error' => 'Save or discard the draft before moving this note.']);
        return true;
    }

    $move = plugin_load('helper', 'move_op');
    $plan = plugin_load('helper', 'move_plan');
    $lock = @fopen($conf['metadir'] . '/.archivewiki-note-filing.lock', 'c');
    if (!$lock || !flock($lock, LOCK_EX | LOCK_NB)) {
        http_response_code(409);
        echo json_encode(['error' => 'Filing is busy. Try again in a moment.']);
        return true;
    }
    try {
        // Reuse the wiki's move operation so revisions and relationships follow the note.
        if (!$move || !$plan || $plan->isCommited() || !$rename->renameOkay($source) ||
            !$move->movePage($source, $destination) || !page_exists($destination) || page_exists($source)) {
            http_response_code(409);
            echo json_encode(['error' => 'The move could not be confirmed. Search for the note by title before trying again.']);
        } else {
            echo json_encode(['id' => $destination]);
        }
    } catch (Throwable $error) {
        error_log('ArchiveWiki note filing: ' . $error->getMessage());
        http_response_code(500);
        echo json_encode(['error' => 'The move could not be confirmed. Search for the note by title before trying again.']);
    } finally {
        fclose($lock);
    }
    return true;
}

return false; // let the built-in server handle it normally
