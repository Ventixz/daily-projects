<?php
declare(strict_types=1);

namespace Blog;

use PDO;

final class Users
{
    /** Failed logins allowed per username inside the window before it is locked. */
    public const MAX_FAILURES = 5;
    public const WINDOW_SECONDS = 900;

    /** @var callable():int */
    private $clock;

    public function __construct(private PDO $pdo, ?callable $clock = null)
    {
        $this->clock = $clock ?? static fn(): int => time();
    }

    public function create(string $username, string $password): int
    {
        $username = trim($username);
        if (!preg_match('/^[A-Za-z0-9_.-]{3,32}$/', $username)) {
            throw new ValidationError(['username' => 'Usernames are 3–32 letters, digits, dot, dash or underscore.']);
        }
        if (strlen($password) < 10) {
            throw new ValidationError(['password' => 'Passwords need at least 10 characters.']);
        }
        $st = $this->pdo->prepare('INSERT INTO users (username, password_hash) VALUES (:u, :h)');
        $st->execute([':u' => $username, ':h' => password_hash($password, PASSWORD_DEFAULT)]);
        return (int)$this->pdo->lastInsertId();
    }

    public function find(int $id): ?array
    {
        $st = $this->pdo->prepare('SELECT id, username, is_enabled FROM users WHERE id = :id');
        $st->execute([':id' => $id]);
        return $st->fetch() ?: null;
    }

    public function isLocked(string $username): bool
    {
        $st = $this->pdo->prepare('SELECT COUNT(*) FROM login_failures WHERE username = :u AND at > :since');
        $st->execute([':u' => $username, ':since' => ($this->clock)() - self::WINDOW_SECONDS]);
        return (int)$st->fetchColumn() >= self::MAX_FAILURES;
    }

    /**
     * Returns the user id on success, null on any failure. Unknown user, wrong password,
     * disabled account and lockout all look the same to the caller, so the login form can't be
     * used to find out which usernames exist.
     */
    public function attempt(string $username, string $password): ?int
    {
        $username = trim($username);
        if ($username === '' || $this->isLocked($username)) {
            return null;
        }
        $st = $this->pdo->prepare('SELECT id, password_hash, is_enabled FROM users WHERE username = :u');
        $st->execute([':u' => $username]);
        $row = $st->fetch();

        // Verify against a dummy hash when the user doesn't exist, so both paths cost one bcrypt.
        static $dummy = null;
        $dummy ??= password_hash('not-a-real-password', PASSWORD_DEFAULT);
        $ok = password_verify($password, $row['password_hash'] ?? $dummy) && $row && $row['is_enabled'];

        if (!$ok) {
            $this->pdo->prepare('INSERT INTO login_failures (username, at) VALUES (:u, :t)')
                ->execute([':u' => $username, ':t' => ($this->clock)()]);
            return null;
        }
        $this->pdo->prepare('DELETE FROM login_failures WHERE username = :u')->execute([':u' => $username]);
        if (password_needs_rehash($row['password_hash'], PASSWORD_DEFAULT)) {
            $this->pdo->prepare('UPDATE users SET password_hash = :h WHERE id = :id')
                ->execute([':h' => password_hash($password, PASSWORD_DEFAULT), ':id' => $row['id']]);
        }
        return (int)$row['id'];
    }
}
