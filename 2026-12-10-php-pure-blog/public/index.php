<?php
declare(strict_types=1);

// Front controller. Run with: php -S 127.0.0.1:8000 -t public public/index.php

// Let the built-in server hand out real files (style.css) itself.
if (PHP_SAPI === 'cli-server' && is_file(__DIR__ . parse_url($_SERVER['REQUEST_URI'], PHP_URL_PATH))) {
    return false;
}

require dirname(__DIR__) . '/src/autoload.php';

use Blog\App;
use Blog\Db;
use Blog\Request;

$dbPath = getenv('BLOG_DB') ?: dirname(__DIR__) . '/data/blog.sqlite';
if (!is_file($dbPath)) {
    http_response_code(503);
    header('Content-Type: text/plain; charset=utf-8');
    echo "The blog is not installed yet. Run: php bin/install.php\n";
    return;
}

$req = Request::fromGlobals();
session_set_cookie_params([
    'lifetime' => 0,
    'path' => '/',
    'httponly' => true,      // JavaScript can't read the session cookie
    'secure' => $req->https, // only over HTTPS when served over HTTPS
    'samesite' => 'Lax',     // not sent on cross-site POSTs: a second line of defence behind the CSRF token
]);
session_name('blog_session');
ini_set('session.use_strict_mode', '1'); // refuse session ids the server didn't create
session_start();

$app = new App(Db::open($dbPath), getenv('BLOG_TITLE') ?: 'A Pure PHP Blog');
$res = $app->handle($req, $_SESSION);

if ($res->destroySession) {
    $_SESSION = [];
    $p = session_get_cookie_params();
    setcookie(session_name(), '', ['expires' => time() - 3600] + array_intersect_key($p, array_flip(['path', 'domain', 'secure', 'httponly', 'samesite'])));
    session_destroy();
} elseif ($res->regenerateSession) {
    session_regenerate_id(true);
}
$res->send();
