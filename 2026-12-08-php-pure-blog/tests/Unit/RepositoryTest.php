<?php
declare(strict_types=1);

namespace Blog\Tests\Unit;

use Blog\{CommentRepository, Database, PostRepository, UserRepository};
use PDO;
use PHPUnit\Framework\TestCase;

final class RepositoryTest extends TestCase
{
    private PDO $pdo;
    private PostRepository $posts;
    private CommentRepository $comments;
    private int $userId;

    protected function setUp(): void
    {
        $this->pdo = Database::connect(':memory:');
        Database::install($this->pdo);
        $this->posts = new PostRepository($this->pdo);
        $this->comments = new CommentRepository($this->pdo);
        $this->userId = (new UserRepository($this->pdo))->create('admin', 'correct horse');
    }

    public function testInstallIsIdempotent(): void
    {
        Database::install($this->pdo);
        $this->assertTrue(Database::isInstalled($this->pdo));
    }

    public function testFreshDatabaseIsNotInstalled(): void
    {
        $this->assertFalse(Database::isInstalled(Database::connect(':memory:')));
    }

    public function testCreateAndFindPost(): void
    {
        $id = $this->posts->create('Hello', 'World', $this->userId);
        $post = $this->posts->find($id);
        $this->assertSame('Hello', $post['title']);
        $this->assertSame('World', $post['body']);
        $this->assertSame('admin', $post['author']);
        $this->assertNull($post['updated_at']);
    }

    public function testFindMissingPostReturnsNull(): void
    {
        $this->assertNull($this->posts->find(999));
    }

    public function testAllListsNewestFirstWithCommentCounts(): void
    {
        $old = $this->posts->create('Old', 'x', $this->userId);
        $this->pdo->exec("UPDATE post SET created_at = '2020-01-01 00:00:00' WHERE id = $old");
        $new = $this->posts->create('New', 'y', $this->userId);
        $this->comments->add($old, 'A', null, 'one');
        $this->comments->add($old, 'B', null, 'two');

        $all = $this->posts->all();
        $this->assertSame([$new, $old], array_map('intval', array_column($all, 'id')));
        $this->assertSame([0, 2], array_map('intval', array_column($all, 'comment_count')));
    }

    public function testUpdateSetsUpdatedAt(): void
    {
        $id = $this->posts->create('T', 'B', $this->userId);
        $this->assertTrue($this->posts->update($id, 'T2', 'B2'));
        $post = $this->posts->find($id);
        $this->assertSame('T2', $post['title']);
        $this->assertNotNull($post['updated_at']);
        $this->assertFalse($this->posts->update(999, 'x', 'y'));
    }

    public function testDeletingPostCascadesToComments(): void
    {
        $id = $this->posts->create('T', 'B', $this->userId);
        $this->comments->add($id, 'A', null, 'hi');
        $this->assertTrue($this->posts->delete($id));
        $this->assertSame(0, (int) $this->pdo->query('SELECT COUNT(*) FROM comment')->fetchColumn());
        $this->assertFalse($this->posts->delete($id));
    }

    public function testCommentOnMissingPostIsRejectedByForeignKey(): void
    {
        $this->expectException(\PDOException::class);
        $this->comments->add(12345, 'A', null, 'orphan');
    }

    public function testCommentsAreOldestFirstAndEmptyWebsiteIsNull(): void
    {
        $id = $this->posts->create('T', 'B', $this->userId);
        $first = $this->comments->add($id, 'A', '', 'first');
        $second = $this->comments->add($id, 'B', 'https://b.example', 'second');
        $rows = $this->comments->forPost($id);
        $this->assertSame([$first, $second], array_map('intval', array_column($rows, 'id')));
        $this->assertNull($rows[0]['website']);
        $this->assertSame('https://b.example', $rows[1]['website']);
    }

    public function testCommentDeleteRequiresMatchingPost(): void
    {
        $a = $this->posts->create('A', 'a', $this->userId);
        $b = $this->posts->create('B', 'b', $this->userId);
        $c = $this->comments->add($a, 'X', null, 'on A');
        $this->assertFalse($this->comments->delete($c, $b));
        $this->assertTrue($this->comments->delete($c, $a));
        $this->assertSame([], $this->comments->forPost($a));
    }

    public function testSqlInjectionInDataIsStoredLiterally(): void
    {
        $title = "Robert'); DROP TABLE post;--";
        $id = $this->posts->create($title, 'b', $this->userId);
        $this->assertSame($title, $this->posts->find($id)['title']);
        $this->assertTrue(Database::isInstalled($this->pdo));
    }
}
