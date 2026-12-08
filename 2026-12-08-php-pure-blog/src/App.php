<?php
declare(strict_types=1);

namespace Blog;

use PDO;

/** The little bit of glue every page in public/ shares. */
final class App
{
    private static ?PDO $pdo = null;

    public static function boot(): void
    {
        header('X-Content-Type-Options: nosniff');
        header('X-Frame-Options: DENY');
        header("Content-Security-Policy: default-src 'self'; form-action 'self'; frame-ancestors 'none'");
        header('Referrer-Policy: same-origin');
        Session::start();
    }

    public static function db(): PDO
    {
        if (self::$pdo === null) {
            $path = Database::defaultPath();
            if (!is_file($path)) {
                self::fail(503, 'Not installed', 'Run <code>php bin/install.php</code> to create the database.');
            }
            self::$pdo = Database::connect($path);
            if (!Database::isInstalled(self::$pdo)) {
                self::fail(503, 'Not installed', 'Run <code>php bin/install.php</code> to create the database.');
            }
        }
        return self::$pdo;
    }

    /** @param array<string, mixed> $vars */
    public static function render(string $template, array $vars = [], int $status = 200): never
    {
        http_response_code($status);
        $vars['currentUser'] = Session::user();
        $vars['flashes'] = Session::takeFlashes();
        $vars['csrf'] = Session::csrfToken();
        $vars['content'] = self::capture(__DIR__ . '/../templates/' . $template . '.php', $vars);
        echo self::capture(__DIR__ . '/../templates/layout.php', $vars);
        exit;
    }

    public static function redirect(string $path): never
    {
        header('Location: ' . $path, true, 303);
        exit;
    }

    public static function requirePost(): void
    {
        if ($_SERVER['REQUEST_METHOD'] !== 'POST') {
            header('Allow: POST');
            self::fail(405, 'Method not allowed', 'This address only accepts form submissions.');
        }
        if (!Session::checkCsrf($_POST['csrf'] ?? null)) {
            self::fail(400, 'Form expired', 'Please go back, reload the page and try again.');
        }
    }

    /** @return array{id: int, username: string} */
    public static function requireLogin(): array
    {
        $user = Session::user();
        if ($user === null) {
            Session::flash('Please log in first.');
            self::redirect('/login.php');
        }
        return $user;
    }

    public static function intParam(array $source, string $key): ?int
    {
        $value = $source[$key] ?? null;
        if (!is_string($value) || !ctype_digit($value) || strlen($value) > 18) {
            return null;
        }
        return (int) $value;
    }

    public static function stringParam(array $source, string $key): string
    {
        $value = $source[$key] ?? '';
        return is_string($value) ? $value : '';
    }

    public static function notFound(): never
    {
        self::fail(404, 'Not found', 'That post does not exist, or it has been deleted.');
    }

    /** $message is trusted HTML written in this codebase, never user input. */
    public static function fail(int $status, string $title, string $message): never
    {
        self::render('error', ['title' => $title, 'message' => $message], $status);
    }

    /** @param array<string, mixed> $vars */
    private static function capture(string $file, array $vars): string
    {
        extract($vars, EXTR_SKIP);
        ob_start();
        require $file;
        return (string) ob_get_clean();
    }
}
