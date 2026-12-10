<?php
declare(strict_types=1);

namespace Blog;

use PDO;

final class Comments
{
    public const NAME_MAX = 80;
    public const TEXT_MAX = 5_000;

    public function __construct(private PDO $pdo)
    {
    }

    /** @return array{name:string, website:?string, text:string} */
    public static function validate(array $in): array
    {
        $name = trim((string)($in['name'] ?? ''));
        $website = trim((string)($in['website'] ?? ''));
        $text = trim((string)($in['text'] ?? ''));
        $errors = [];
        if ($name === '') {
            $errors['name'] = 'Please give a name.';
        } elseif (mb_strlen($name) > self::NAME_MAX) {
            $errors['name'] = 'That name is too long.';
        }
        if ($website !== '') {
            // filter_var alone accepts "javascript:alert(1)" as a valid URL, and that would
            // become a clickable XSS link. Only allow http and https.
            $scheme = strtolower((string)parse_url($website, PHP_URL_SCHEME));
            if (!filter_var($website, FILTER_VALIDATE_URL) || !in_array($scheme, ['http', 'https'], true)) {
                $errors['website'] = 'The website must be an http:// or https:// address.';
            } elseif (strlen($website) > 300) {
                $errors['website'] = 'That address is too long.';
            }
        }
        if ($text === '') {
            $errors['text'] = 'The comment is empty.';
        } elseif (mb_strlen($text) > self::TEXT_MAX) {
            $errors['text'] = 'Keep comments under ' . self::TEXT_MAX . ' characters.';
        }
        if ($errors) {
            throw new ValidationError($errors);
        }
        return ['name' => $name, 'website' => $website === '' ? null : $website, 'text' => $text];
    }

    public function add(int $postId, array $in): int
    {
        $v = self::validate($in);
        $st = $this->pdo->prepare(
            'INSERT INTO comments (post_id, name, website, text) VALUES (:p, :n, :w, :t)'
        );
        $st->execute([':p' => $postId, ':n' => $v['name'], ':w' => $v['website'], ':t' => $v['text']]);
        return (int)$this->pdo->lastInsertId();
    }

    public function forPost(int $postId): array
    {
        $st = $this->pdo->prepare('SELECT * FROM comments WHERE post_id = :p ORDER BY id');
        $st->execute([':p' => $postId]);
        return $st->fetchAll();
    }

    public function find(int $id): ?array
    {
        $st = $this->pdo->prepare('SELECT * FROM comments WHERE id = :id');
        $st->execute([':id' => $id]);
        return $st->fetch() ?: null;
    }

    public function delete(int $id): bool
    {
        $st = $this->pdo->prepare('DELETE FROM comments WHERE id = :id');
        $st->execute([':id' => $id]);
        return $st->rowCount() === 1;
    }
}
