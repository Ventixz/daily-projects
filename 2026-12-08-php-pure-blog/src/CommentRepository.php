<?php
declare(strict_types=1);

namespace Blog;

use PDO;

final class CommentRepository
{
    public function __construct(private PDO $pdo)
    {
    }

    /** @return list<array<string, mixed>> oldest first, so a thread reads top to bottom */
    public function forPost(int $postId): array
    {
        $stmt = $this->pdo->prepare(
            'SELECT id, post_id, created_at, name, website, text FROM comment
             WHERE post_id = :post_id ORDER BY created_at, id'
        );
        $stmt->execute(['post_id' => $postId]);
        return $stmt->fetchAll();
    }

    public function add(int $postId, string $name, ?string $website, string $text): int
    {
        $stmt = $this->pdo->prepare(
            'INSERT INTO comment (post_id, created_at, name, website, text)
             VALUES (:post_id, :now, :name, :website, :text)'
        );
        $stmt->execute([
            'post_id' => $postId,
            'now' => Clock::now(),
            'name' => $name,
            'website' => $website === '' ? null : $website,
            'text' => $text,
        ]);
        return (int) $this->pdo->lastInsertId();
    }

    /** Deletes a comment only if it belongs to the given post, so a forged id can't reach another thread. */
    public function delete(int $commentId, int $postId): bool
    {
        $stmt = $this->pdo->prepare('DELETE FROM comment WHERE id = :id AND post_id = :post_id');
        $stmt->execute(['id' => $commentId, 'post_id' => $postId]);
        return $stmt->rowCount() === 1;
    }
}
