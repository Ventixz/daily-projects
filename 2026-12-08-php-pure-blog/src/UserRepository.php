<?php
declare(strict_types=1);

namespace Blog;

use PDO;

final class UserRepository
{
    public const MIN_PASSWORD_LENGTH = 10;

    public function __construct(private PDO $pdo)
    {
    }

    public function create(string $username, string $password): int
    {
        if (strlen($password) < self::MIN_PASSWORD_LENGTH) {
            throw new \InvalidArgumentException(
                'Password must be at least ' . self::MIN_PASSWORD_LENGTH . ' characters.'
            );
        }
        $stmt = $this->pdo->prepare(
            'INSERT INTO user (username, password_hash, created_at) VALUES (:username, :hash, :now)'
        );
        $stmt->execute([
            'username' => $username,
            'hash' => password_hash($password, PASSWORD_DEFAULT),
            'now' => Clock::now(),
        ]);
        return (int) $this->pdo->lastInsertId();
    }

    public function count(): int
    {
        return (int) $this->pdo->query('SELECT COUNT(*) FROM user')->fetchColumn();
    }

    /**
     * Returns the user when the password matches, otherwise null.
     *
     * An unknown username still costs one password_verify() call, so response time
     * doesn't reveal which usernames exist.
     *
     * @return array{id: int, username: string}|null
     */
    public function authenticate(string $username, string $password): ?array
    {
        $stmt = $this->pdo->prepare(
            'SELECT id, username, password_hash FROM user WHERE username = :username AND is_enabled = 1'
        );
        $stmt->execute(['username' => $username]);
        $row = $stmt->fetch();

        if ($row === false) {
            password_verify($password, self::dummyHash());
            return null;
        }
        if (!password_verify($password, $row['password_hash'])) {
            return null;
        }
        if (password_needs_rehash($row['password_hash'], PASSWORD_DEFAULT)) {
            $this->pdo->prepare('UPDATE user SET password_hash = :hash WHERE id = :id')
                ->execute(['hash' => password_hash($password, PASSWORD_DEFAULT), 'id' => $row['id']]);
        }
        return ['id' => (int) $row['id'], 'username' => $row['username']];
    }

    private static function dummyHash(): string
    {
        static $hash = null;
        return $hash ??= password_hash('not-a-real-password', PASSWORD_DEFAULT);
    }
}
