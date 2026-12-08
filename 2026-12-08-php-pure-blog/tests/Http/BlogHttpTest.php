<?php
declare(strict_types=1);

namespace Blog\Tests\Http;

use Blog\Database;
use PHPUnit\Framework\TestCase;

/** End-to-end: real HTTP requests to the pages in public/ via `php -S`. */
final class BlogHttpTest extends TestCase
{
    private static Server $server;

    public static function setUpBeforeClass(): void
    {
        self::$server = new Server();
    }

    public static function tearDownAfterClass(): void
    {
        self::$server->stop();
    }

    private function db(): \PDO
    {
        return Database::connect(self::$server->dbPath);
    }

    private function newPost(string $title = 'Fixture post'): int
    {
        $pdo = $this->db();
        $pdo->prepare("INSERT INTO post (title, body, user_id, created_at) VALUES (?, 'body', 1, datetime('now'))")
            ->execute([$title]);
        return (int) $pdo->lastInsertId();
    }

    public function testHomeListsSeededPostsWithCommentCounts(): void
    {
        $res = self::$server->client()->get('/');
        $this->assertSame(200, $res->status);
        $this->assertStringContainsString('Here is my first post', $res->body);
        $this->assertStringContainsString('Now for a second article', $res->body);
        $this->assertStringContainsString('2 comments', $res->body);
    }

    public function testSecurityHeadersAreSent(): void
    {
        $res = self::$server->client()->get('/');
        $this->assertStringContainsString("default-src 'self'", $res->headers['content-security-policy']);
        $this->assertSame('nosniff', $res->headers['x-content-type-options']);
        $this->assertSame('DENY', $res->headers['x-frame-options']);
        $this->assertMatchesRegularExpression('/HttpOnly/i', $res->headers['set-cookie']);
        $this->assertMatchesRegularExpression('/SameSite=Lax/i', $res->headers['set-cookie']);
    }

    public function testSeededCommentHtmlIsEscaped(): void
    {
        $res = self::$server->client()->get('/view-post.php?post_id=1');
        $this->assertSame(200, $res->status);
        $this->assertStringContainsString('&lt;b&gt;Let’s see&lt;/b&gt;', $res->body);
        $this->assertStringNotContainsString('<b>Let', $res->body);
    }

    public function testMissingOrMalformedPostIdIs404(): void
    {
        $client = self::$server->client();
        foreach (['/view-post.php?post_id=9999', '/view-post.php?post_id=abc', '/view-post.php',
                  '/view-post.php?post_id[]=1', '/view-post.php?post_id=-1'] as $path) {
            $this->assertSame(404, $client->get($path)->status, $path);
        }
    }

    public function testVisitorCanCommentAndIsRedirected(): void
    {
        $id = $this->newPost();
        $client = self::$server->client();
        $res = $client->post("/view-post.php?post_id=$id", [
            'csrf' => $client->csrf("/view-post.php?post_id=$id"),
            'name' => 'Visitor <i>',
            'website' => 'https://visitor.example/',
            'text' => "Line one\nline two\n\n<script>alert(1)</script>",
        ]);
        $this->assertSame(303, $res->status);
        $this->assertMatchesRegularExpression("#^/view-post\.php\?post_id=$id\#comment-\d+$#", $res->location());

        $page = $client->get("/view-post.php?post_id=$id")->body;
        $this->assertStringContainsString('Thanks, your comment is up.', $page);
        $this->assertStringContainsString('Visitor &lt;i&gt;', $page);
        $this->assertStringContainsString('<p>Line one<br>' . "\n" . 'line two</p>', $page);
        $this->assertStringContainsString('&lt;script&gt;alert(1)&lt;/script&gt;', $page);
        $this->assertStringContainsString('href="https://visitor.example/" rel="nofollow ugc noopener"', $page);
        // The flash shows once, then is gone.
        $this->assertStringNotContainsString('Thanks, your comment is up.', $client->get("/view-post.php?post_id=$id")->body);
    }

    public function testInvalidCommentIsRejectedAndFormIsRefilled(): void
    {
        $id = $this->newPost();
        $client = self::$server->client();
        $res = $client->post("/view-post.php?post_id=$id", [
            'csrf' => $client->csrf("/view-post.php?post_id=$id"),
            'name' => 'Mallory',
            'website' => 'javascript:alert(document.cookie)',
            'text' => 'click my name',
        ]);
        $this->assertSame(422, $res->status);
        $this->assertStringContainsString('must be a full http:// or https:// address', $res->body);
        $this->assertStringContainsString('value="Mallory"', $res->body);
        $this->assertStringContainsString('click my name</textarea>', $res->body);
        $this->assertStringNotContainsString('href="javascript:', $res->body);
        $count = $this->db()->query("SELECT COUNT(*) FROM comment WHERE post_id = $id")->fetchColumn();
        $this->assertSame(0, (int) $count);
    }

    public function testCommentWithoutCsrfTokenIsRefused(): void
    {
        $id = $this->newPost();
        $client = self::$server->client();
        $client->get("/view-post.php?post_id=$id");
        foreach ([[], ['csrf' => str_repeat('0', 64)]] as $extra) {
            $res = $client->post("/view-post.php?post_id=$id", $extra + ['name' => 'Bot', 'text' => 'spam']);
            $this->assertSame(400, $res->status);
        }
        $count = $this->db()->query("SELECT COUNT(*) FROM comment WHERE post_id = $id")->fetchColumn();
        $this->assertSame(0, (int) $count);
    }

    public function testAdminPagesRedirectToLoginWhenLoggedOut(): void
    {
        $client = self::$server->client();
        foreach (['/edit-post.php', '/edit-post.php?post_id=1', '/list-posts.php'] as $path) {
            $res = $client->get($path);
            $this->assertSame(303, $res->status, $path);
            $this->assertSame('/login.php', $res->location());
        }
        $this->assertStringContainsString('Please log in first.', $client->get('/login.php')->body);
    }

    public function testLoggedOutDeleteDoesNothing(): void
    {
        $id = $this->newPost();
        $client = self::$server->client();
        $res = $client->post('/delete-post.php', ['csrf' => $client->csrf('/login.php'), 'post_id' => (string) $id]);
        $this->assertSame(303, $res->status);
        $this->assertSame('/login.php', $res->location());
        $this->assertSame(200, $client->get("/view-post.php?post_id=$id")->status);
    }

    public function testWrongPasswordGivesOneGenericError(): void
    {
        $client = self::$server->client();
        $res = $client->login('wrong-password');
        $this->assertSame(401, $res->status);
        $this->assertStringContainsString('That username and password don’t match.', $res->body);
        $this->assertStringContainsString('value="admin"', $res->body);
    }

    public function testLoginRotatesSessionIdAndShowsAdminNav(): void
    {
        $client = self::$server->client();
        $client->get('/login.php');
        $before = $client->sessionId();
        $this->assertNotNull($before);

        $res = $client->login();
        $this->assertSame(303, $res->status);
        $this->assertSame('/', $res->location());
        $this->assertNotSame($before, $client->sessionId());

        $home = $client->get('/')->body;
        $this->assertStringContainsString('Welcome back, admin.', $home);
        $this->assertStringContainsString('New post', $home);
        // Already logged in: the login page sends you home.
        $this->assertSame(303, $client->get('/login.php')->status);
    }

    public function testAdminCanCreateEditAndDeletePost(): void
    {
        $client = self::$server->client();
        $client->login();

        $bad = $client->post('/edit-post.php', ['csrf' => $client->csrf('/edit-post.php'), 'title' => ' ', 'body' => 'x']);
        $this->assertSame(422, $bad->status);
        $this->assertStringContainsString('A post needs a title.', $bad->body);

        $res = $client->post('/edit-post.php', [
            'csrf' => $client->csrf('/edit-post.php'),
            'title' => 'Written over HTTP',
            'body' => "First paragraph.\n\nSecond paragraph.",
        ]);
        $this->assertSame(303, $res->status);
        $this->assertMatchesRegularExpression('#^/view-post\.php\?post_id=(\d+)$#', $res->location());
        $id = (int) substr($res->location(), strlen('/view-post.php?post_id='));
        $page = $client->get("/view-post.php?post_id=$id")->body;
        $this->assertStringContainsString("<p>First paragraph.</p>\n<p>Second paragraph.</p>", $page);

        $edit = $client->get("/edit-post.php?post_id=$id");
        $this->assertStringContainsString('value="Written over HTTP"', $edit->body);
        $res = $client->post("/edit-post.php?post_id=$id", [
            'csrf' => $client->csrf("/edit-post.php?post_id=$id"),
            'title' => 'Edited title',
            'body' => 'New body',
        ]);
        $this->assertSame(303, $res->status);
        $page = $client->get("/view-post.php?post_id=$id")->body;
        $this->assertStringContainsString('Edited title', $page);
        $this->assertStringContainsString('edited', $page);

        $this->db()->exec("INSERT INTO comment (post_id, created_at, name, text) VALUES ($id, datetime('now'), 'A', 'c')");
        $res = $client->post('/delete-post.php', ['csrf' => $client->csrf('/list-posts.php'), 'post_id' => (string) $id]);
        $this->assertSame(303, $res->status);
        $this->assertSame('/list-posts.php', $res->location());
        $this->assertSame(404, $client->get("/view-post.php?post_id=$id")->status);
        $this->assertSame(0, (int) $this->db()->query("SELECT COUNT(*) FROM comment WHERE post_id = $id")->fetchColumn());
        $this->assertSame(404, $client->get("/edit-post.php?post_id=$id")->status);
    }

    public function testAdminCanDeleteCommentOnlyFromItsOwnPost(): void
    {
        $a = $this->newPost('A');
        $b = $this->newPost('B');
        $pdo = $this->db();
        $pdo->exec("INSERT INTO comment (post_id, created_at, name, text) VALUES ($a, datetime('now'), 'X', 'on A')");
        $commentId = (int) $pdo->lastInsertId();

        $client = self::$server->client();
        $client->login();
        $csrf = $client->csrf("/view-post.php?post_id=$a");
        $wrong = $client->post('/delete-comment.php', ['csrf' => $csrf, 'post_id' => (string) $b, 'comment_id' => (string) $commentId]);
        $this->assertSame(404, $wrong->status);

        $res = $client->post('/delete-comment.php', ['csrf' => $csrf, 'post_id' => (string) $a, 'comment_id' => (string) $commentId]);
        $this->assertSame(303, $res->status);
        $this->assertSame(0, (int) $this->db()->query("SELECT COUNT(*) FROM comment WHERE id = $commentId")->fetchColumn());
    }

    public function testDeleteAndLogoutRefuseGet(): void
    {
        $client = self::$server->client();
        $client->login();
        $this->assertSame(405, $client->get('/delete-post.php?post_id=1')->status);
        $this->assertSame(405, $client->get('/logout.php')->status);
        $this->assertStringContainsString('New post', $client->get('/')->body, 'still logged in');
    }

    public function testLogout(): void
    {
        $client = self::$server->client();
        $client->login();
        $res = $client->post('/logout.php', ['csrf' => $client->csrf('/')]);
        $this->assertSame(303, $res->status);
        $home = $client->get('/')->body;
        $this->assertStringContainsString('You are logged out.', $home);
        $this->assertStringContainsString('Log in', $home);
        $this->assertSame(303, $client->get('/list-posts.php')->status);
    }

    public function testUninstalledBlogSays503(): void
    {
        $server = new Server(install: false);
        try {
            $res = $server->client()->get('/');
            $this->assertSame(503, $res->status);
            $this->assertStringContainsString('php bin/install.php', $res->body);
        } finally {
            $server->stop();
        }
    }
}
