<?php
declare(strict_types=1);

namespace Blog;

use PDO;

/** Opens the SQLite database and creates the schema if it's missing. */
final class Db
{
    public static function open(string $path): PDO
    {
        $pdo = new PDO('sqlite:' . $path, null, null, [
            PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION,
            PDO::ATTR_DEFAULT_FETCH_MODE => PDO::FETCH_ASSOC,
            // Real prepared statements, and integers come back as ints.
            PDO::ATTR_EMULATE_PREPARES => false,
            PDO::ATTR_STRINGIFY_FETCHES => false,
        ]);
        // SQLite leaves foreign keys OFF unless you ask, per connection. Without this
        // ON DELETE CASCADE silently does nothing and deleting a post orphans its comments.
        $pdo->exec('PRAGMA foreign_keys = ON');
        $pdo->exec('PRAGMA busy_timeout = 3000');
        if ($path !== ':memory:') {
            $pdo->exec('PRAGMA journal_mode = WAL');
        }
        self::migrate($pdo);
        return $pdo;
    }

    public static function migrate(PDO $pdo): void
    {
        $pdo->exec(<<<SQL
            CREATE TABLE IF NOT EXISTS users (
                id            INTEGER PRIMARY KEY,
                username      TEXT NOT NULL UNIQUE COLLATE NOCASE,
                password_hash TEXT NOT NULL,
                is_enabled    INTEGER NOT NULL DEFAULT 1,
                created_at    TEXT NOT NULL DEFAULT (datetime('now'))
            );
            CREATE TABLE IF NOT EXISTS posts (
                id         INTEGER PRIMARY KEY,
                title      TEXT NOT NULL,
                body       TEXT NOT NULL,
                user_id    INTEGER NOT NULL REFERENCES users(id),
                created_at TEXT NOT NULL DEFAULT (datetime('now')),
                updated_at TEXT
            );
            CREATE INDEX IF NOT EXISTS posts_created ON posts(created_at DESC, id DESC);
            CREATE TABLE IF NOT EXISTS comments (
                id         INTEGER PRIMARY KEY,
                post_id    INTEGER NOT NULL REFERENCES posts(id) ON DELETE CASCADE,
                name       TEXT NOT NULL,
                website    TEXT,
                text       TEXT NOT NULL,
                created_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            CREATE INDEX IF NOT EXISTS comments_post ON comments(post_id, id);
            CREATE TABLE IF NOT EXISTS login_failures (
                username TEXT NOT NULL COLLATE NOCASE,
                at       INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS login_failures_user ON login_failures(username, at);
            SQL);
    }
}
