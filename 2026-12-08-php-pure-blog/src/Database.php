<?php
declare(strict_types=1);

namespace Blog;

use PDO;

final class Database
{
    /** Where the blog keeps its data unless BLOG_DB says otherwise. */
    public static function defaultPath(): string
    {
        $env = getenv('BLOG_DB');
        return $env !== false && $env !== '' ? $env : dirname(__DIR__) . '/data/blog.sqlite';
    }

    public static function connect(string $path): PDO
    {
        $pdo = new PDO('sqlite:' . $path, null, null, [
            PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION,
            PDO::ATTR_DEFAULT_FETCH_MODE => PDO::FETCH_ASSOC,
            PDO::ATTR_EMULATE_PREPARES => false,
        ]);
        // SQLite ships with foreign keys OFF for every new connection; without this,
        // ON DELETE CASCADE in the schema is silently ignored.
        $pdo->exec('PRAGMA foreign_keys = ON');
        $pdo->exec('PRAGMA busy_timeout = 5000');
        return $pdo;
    }

    public static function isInstalled(PDO $pdo): bool
    {
        $row = $pdo->query("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'post'")->fetch();
        return $row !== false;
    }

    public static function install(PDO $pdo): void
    {
        $pdo->exec(<<<'SQL'
            CREATE TABLE IF NOT EXISTS user (
                id            INTEGER PRIMARY KEY,
                username      TEXT    NOT NULL UNIQUE COLLATE NOCASE,
                password_hash TEXT    NOT NULL,
                created_at    TEXT    NOT NULL,
                is_enabled    INTEGER NOT NULL DEFAULT 1
            );
            CREATE TABLE IF NOT EXISTS post (
                id         INTEGER PRIMARY KEY,
                title      TEXT    NOT NULL,
                body       TEXT    NOT NULL,
                user_id    INTEGER NOT NULL REFERENCES user(id),
                created_at TEXT    NOT NULL,
                updated_at TEXT
            );
            CREATE TABLE IF NOT EXISTS comment (
                id         INTEGER PRIMARY KEY,
                post_id    INTEGER NOT NULL REFERENCES post(id) ON DELETE CASCADE,
                created_at TEXT    NOT NULL,
                name       TEXT    NOT NULL,
                website    TEXT,
                text       TEXT    NOT NULL
            );
            CREATE INDEX IF NOT EXISTS comment_post_id ON comment(post_id);
            SQL);
    }
}
