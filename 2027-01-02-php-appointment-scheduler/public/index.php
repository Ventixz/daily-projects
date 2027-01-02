<?php
declare(strict_types=1);

$path = rawurldecode((string) parse_url($_SERVER['REQUEST_URI'], PHP_URL_PATH));
if (PHP_SAPI === 'cli-server' && in_array($path, ['/style.css', '/zone.js'], true)) {
    return false; // the built-in server sends the file itself
}
ini_set('display_errors', '0');
header_remove('X-Powered-By');
require __DIR__ . '/../src/load.php';

try {
    $db = getenv('SCHEDULER_DB') ?: __DIR__ . '/../data/scheduler.sqlite';
    if (!is_file($db)) {
        throw new RuntimeException('no database yet: run php bin/setup.php');
    }
    $app = new App(new Config(require getenv('SCHEDULER_CONFIG') ?: __DIR__ . '/../config.php'), new Store($db));

    // Only the owner's pages need a session, so visitors get no cookie at all.
    $session = [];
    $admin = $path === '/admin' || str_starts_with($path, '/admin/');
    if ($admin) {
        session_start(['name' => 'scheduler', 'cookie_httponly' => true, 'cookie_samesite' => 'Lax', 'cookie_path' => '/admin',
            'cookie_secure' => !empty($_SERVER['HTTPS']) && $_SERVER['HTTPS'] !== 'off', 'use_strict_mode' => true, 'cache_limiter' => '']);
        $session = $_SESSION;
    }
    $response = $app->handle(new Request($_SERVER['REQUEST_METHOD'], $path, $_GET, $_POST), $session, time());
    if ($admin) {
        if ($response->newSession) {
            session_regenerate_id(true); // a session id known before the login is worth nothing after it
        }
        $_SESSION = $session;
    }
} catch (Throwable $e) {
    error_log((string) $e);
    $response = new Response("Something went wrong on our side. The server's log says more.\n", 500, ['Content-Type' => 'text/plain; charset=utf-8']);
}

http_response_code($response->status);
foreach ($response->headers as $name => $value) {
    header("$name: $value");
}
echo $response->body;
