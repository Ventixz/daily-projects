<?php
declare(strict_types=1);

namespace Blog;

use PDO;

final class Posts
{
    public const TITLE_MAX = 200;
    public const BODY_MAX = 50_000;

    public function __construct(private PDO $pdo)
    {
    }

    /** @return array{title:string, body:string} trimmed input, or throws ValidationError */
    public static function validate(array $in): array
    {
        $title = trim((string)($in['title'] ?? ''));
        $body = trim((string)($in['body'] ?? ''));
        $errors = [];
        if ($title === '') {
            $errors['title'] = 'A title is required.';
        } elseif (mb_strlen($title) > self::TITLE_MAX) {
            $errors['title'] = 'Keep the title under ' . self::TITLE_MAX . ' characters.';
        }
        if ($body === '') {
            $errors['body'] = 'The post needs some text.';
        } elseif (mb_strlen($body) > self::BODY_MAX) {
            $errors['body'] = 'The post is too long.';
        }
        if ($errors) {
            throw new ValidationError($errors);
        }
        return ['title' => $title, 'body' => $body];
    }

    public function create(int $userId, array $in): int
    {
        $v = self::validate($in);
        $st = $this->pdo->prepare('INSERT INTO posts (title, body, user_id) VALUES (:t, :b, :u)');
        $st->execute([':t' => $v['title'], ':b' => $v['body'], ':u' => $userId]);
        return (int)$this->pdo->lastInsertId();
    }

    public function update(int $id, array $in): bool
    {
        $v = self::validate($in);
        $st = $this->pdo->prepare(
            "UPDATE posts SET title = :t, body = :b, updated_at = datetime('now') WHERE id = :id"
        );
        $st->execute([':t' => $v['title'], ':b' => $v['body'], ':id' => $id]);
        return $st->rowCount() === 1;
    }

    /** Deletes the post; its comments go with it through ON DELETE CASCADE. */
    public function delete(int $id): bool
    {
        $st = $this->pdo->prepare('DELETE FROM posts WHERE id = :id');
        $st->execute([':id' => $id]);
        return $st->rowCount() === 1;
    }

    public function find(int $id): ?array
    {
        $st = $this->pdo->prepare(
            'SELECT p.*, u.username AS author FROM posts p JOIN users u ON u.id = p.user_id WHERE p.id = :id'
        );
        $st->execute([':id' => $id]);
        return $st->fetch() ?: null;
    }

    public function count(): int
    {
        return (int)$this->pdo->query('SELECT COUNT(*) FROM posts')->fetchColumn();
    }

    /**
     * One page of posts, newest first, with the comment count of each — in a single query,
     * so the home page doesn't run one COUNT per post (the N+1 problem).
     */
    public function page(int $page, int $perPage): array
    {
        $st = $this->pdo->prepare(<<<SQL
            SELECT p.id, p.title, p.body, p.created_at, p.updated_at, u.username AS author,
                   (SELECT COUNT(*) FROM comments c WHERE c.post_id = p.id) AS comment_count
            FROM posts p JOIN users u ON u.id = p.user_id
            ORDER BY p.created_at DESC, p.id DESC
            LIMIT :lim OFFSET :off
            SQL);
        $st->bindValue(':lim', $perPage, PDO::PARAM_INT);
        $st->bindValue(':off', max(0, ($page - 1) * $perPage), PDO::PARAM_INT);
        $st->execute();
        return $st->fetchAll();
    }
}
