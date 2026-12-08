<?php
declare(strict_types=1);

namespace Blog;

use PDO;

final class PostRepository
{
    public function __construct(private PDO $pdo)
    {
    }

    /**
     * Newest first, with each post's comment count in a single query
     * (no extra query per post on the home page).
     *
     * @return list<array<string, mixed>>
     */
    public function all(): array
    {
        return $this->pdo->query(<<<'SQL'
            SELECT p.id, p.title, p.body, p.created_at, p.updated_at, u.username AS author,
                   (SELECT COUNT(*) FROM comment c WHERE c.post_id = p.id) AS comment_count
            FROM post p JOIN user u ON u.id = p.user_id
            ORDER BY p.created_at DESC, p.id DESC
            SQL)->fetchAll();
    }

    /** @return array<string, mixed>|null */
    public function find(int $id): ?array
    {
        $stmt = $this->pdo->prepare(<<<'SQL'
            SELECT p.id, p.title, p.body, p.created_at, p.updated_at, p.user_id, u.username AS author
            FROM post p JOIN user u ON u.id = p.user_id
            WHERE p.id = :id
            SQL);
        $stmt->execute(['id' => $id]);
        $row = $stmt->fetch();
        return $row === false ? null : $row;
    }

    public function create(string $title, string $body, int $userId): int
    {
        $stmt = $this->pdo->prepare(
            'INSERT INTO post (title, body, user_id, created_at) VALUES (:title, :body, :user_id, :now)'
        );
        $stmt->execute(['title' => $title, 'body' => $body, 'user_id' => $userId, 'now' => Clock::now()]);
        return (int) $this->pdo->lastInsertId();
    }

    public function update(int $id, string $title, string $body): bool
    {
        $stmt = $this->pdo->prepare(
            'UPDATE post SET title = :title, body = :body, updated_at = :now WHERE id = :id'
        );
        $stmt->execute(['title' => $title, 'body' => $body, 'now' => Clock::now(), 'id' => $id]);
        return $stmt->rowCount() === 1;
    }

    /** Deletes the post; its comments go with it via ON DELETE CASCADE. */
    public function delete(int $id): bool
    {
        $stmt = $this->pdo->prepare('DELETE FROM post WHERE id = :id');
        $stmt->execute(['id' => $id]);
        return $stmt->rowCount() === 1;
    }
}
