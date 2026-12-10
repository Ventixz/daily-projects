<?php
declare(strict_types=1);

// Framework-free test runner: php tests/run.php
// Unit tests on the model classes, request-level tests through App::handle, and one
// end-to-end test that starts a real `php -S` server and drives it with cookies.

require __DIR__ . '/../src/autoload.php';

use Blog\App;
use Blog\Comments;
use Blog\Db;
use Blog\Posts;
use Blog\Request;
use Blog\Response;
use Blog\Users;
use Blog\ValidationError;

$checks = 0;
$failures = [];
$current = '';

function check(bool $cond, string $what): void
{
    global $checks, $failures, $current;
    $checks++;
    if (!$cond) {
        $failures[] = "[$current] $what";
    }
}

function throws(callable $fn, string $class, string $what, ?string $field = null): void
{
    try {
        $fn();
        check(false, "$what (no exception)");
    } catch (\Throwable $e) {
        $ok = $e instanceof $class && ($field === null || isset($e->errors[$field]));
        check($ok, "$what (got " . get_class($e) . ': ' . $e->getMessage() . ')');
    }
}

/** A fresh in-memory blog with one author. */
function blog(?callable $clock = null): array
{
    $pdo = Db::open(':memory:');
    $users = new Users($pdo, $clock);
    $uid = $users->create('ada', 'correct-horse-1');
    return [$pdo, new App($pdo, 'Test Blog', $users), $uid];
}

/** Minimal "browser" over App::handle that keeps a session and fills in the CSRF token. */
final class Client
{
    public array $session = [];

    public function __construct(private App $app)
    {
    }

    public function get(string $url): Response
    {
        $parts = parse_url($url);
        parse_str($parts['query'] ?? '', $q);
        return $this->app->handle(new Request('GET', $parts['path'], $q), $this->session);
    }

    public function post(string $path, array $data = [], bool $withCsrf = true): Response
    {
        if ($withCsrf) {
            $this->session['csrf'] ??= bin2hex(random_bytes(32));
            $data += ['csrf' => $this->session['csrf']];
        }
        return $this->app->handle(new Request('POST', $path, [], $data), $this->session);
    }

    public function login(string $u = 'ada', string $p = 'correct-horse-1'): Response
    {
        return $this->post('/login', ['username' => $u, 'password' => $p]);
    }
}

$tests = [];

// ---- helpers -----------------------------------------------------------------

$tests['e() escapes quotes and tags, and survives invalid UTF-8'] = function () {
    check(e('<a href="x" onclick=\'y\'>&') === '&lt;a href=&quot;x&quot; onclick=&apos;y&apos;&gt;&amp;', 'all five escaped');
    check(e("bad \xC3\x28 byte") !== '', 'invalid UTF-8 is substituted, not turned into an empty string');
    check(e(null) === '', 'null is empty');
};

$tests['paragraphs() splits on blank lines and escapes before adding markup'] = function () {
    $html = paragraphs("One\nline two\r\n\r\n\n<script>x</script>");
    check($html === "<p>One<br>\nline two</p>\n<p>&lt;script&gt;x&lt;/script&gt;</p>", 'got: ' . $html);
    check(paragraphs("   \n\n ") === '', 'whitespace only gives nothing');
};

$tests['excerpt() cuts at a word boundary'] = function () {
    check(excerpt('short text') === 'short text', 'short text untouched');
    $long = str_repeat('word ', 100);
    $x = excerpt($long, 22);
    check($x === 'word word word word…', "got '$x'");
    check(excerpt("üñí cödé " . str_repeat('ß', 300), 10) === 'üñí cödé…', 'multibyte safe');
};

$tests['safeNext() only allows local paths'] = function () {
    check(App::safeNext('/admin/posts/3/edit') === '/admin/posts/3/edit', 'local path kept');
    foreach (['//evil.example', '/\\evil.example', 'https://evil.example', 'evil', '', "/ok\r\nSet-Cookie: x"] as $bad) {
        check(App::safeNext($bad) === '', 'rejected ' . json_encode($bad));
    }
};

// ---- models ------------------------------------------------------------------

$tests['posts: create, find, update, validation'] = function () {
    [$pdo, , $uid] = blog();
    $posts = new Posts($pdo);
    $id = $posts->create($uid, ['title' => '  Hi  ', 'body' => ' Body ']);
    $p = $posts->find($id);
    check($p['title'] === 'Hi' && $p['body'] === 'Body', 'trimmed on save');
    check($p['author'] === 'ada', 'author joined in');
    check($p['updated_at'] === null, 'not edited yet');
    check($posts->update($id, ['title' => 'Hi 2', 'body' => 'B2']), 'update reports a change');
    check($posts->find($id)['updated_at'] !== null, 'updated_at set');
    check(!$posts->update(999, ['title' => 'x', 'body' => 'y']), 'update of missing post is false');
    throws(fn() => $posts->create($uid, ['title' => '', 'body' => 'x']), ValidationError::class, 'empty title', 'title');
    throws(fn() => $posts->create($uid, ['title' => 'x', 'body' => " \n "]), ValidationError::class, 'blank body', 'body');
    throws(fn() => $posts->create($uid, ['title' => str_repeat('é', 201), 'body' => 'x']), ValidationError::class, 'long title (counted in characters)', 'title');
    check(Posts::validate(['title' => str_repeat('é', 200), 'body' => 'x'])['title'] !== '', '200 multibyte chars is fine');
};

$tests['posts: SQL injection in input is stored as text'] = function () {
    [$pdo, , $uid] = blog();
    $posts = new Posts($pdo);
    $evil = "x'); DROP TABLE posts; --";
    $id = $posts->create($uid, ['title' => $evil, 'body' => $evil]);
    check($posts->find($id)['title'] === $evil, 'stored verbatim');
    check($posts->count() === 1, 'table still there');
};

$tests['posts: pagination is newest first and counts comments in one query'] = function () {
    [$pdo, , $uid] = blog();
    $posts = new Posts($pdo);
    $comments = new Comments($pdo);
    $ids = [];
    for ($i = 1; $i <= 7; $i++) {
        $ids[] = $posts->create($uid, ['title' => "P$i", 'body' => 'b']);
    }
    // Same created_at second for all of them: the id tiebreak keeps the order stable.
    $comments->add($ids[6], ['name' => 'a', 'text' => 'c1']);
    $comments->add($ids[6], ['name' => 'b', 'text' => 'c2']);
    $p1 = $posts->page(1, 5);
    $p2 = $posts->page(2, 5);
    check(array_column($p1, 'title') === ['P7', 'P6', 'P5', 'P4', 'P3'], 'page 1: ' . implode(',', array_column($p1, 'title')));
    check(array_column($p2, 'title') === ['P2', 'P1'], 'page 2');
    check($p1[0]['comment_count'] === 2 && $p1[1]['comment_count'] === 0, 'comment counts');
};

$tests['comments: validation, website scheme allowlist'] = function () {
    check(Comments::validate(['name' => 'A', 'text' => 't', 'website' => ''])['website'] === null, 'empty website stored as NULL');
    check(Comments::validate(['name' => 'A', 'text' => 't', 'website' => 'https://ex.am/ple'])['website'] === 'https://ex.am/ple', 'https ok');
    foreach (['javascript:alert(1)', 'JaVaScRiPt://%0aalert(1)', 'data:text/html,hi', 'ftp://x.test', 'not a url'] as $bad) {
        throws(fn() => Comments::validate(['name' => 'A', 'text' => 't', 'website' => $bad]), ValidationError::class, "website $bad", 'website');
    }
    throws(fn() => Comments::validate(['name' => '', 'text' => '']), ValidationError::class, 'name and text', 'text');
    try {
        Comments::validate(['name' => '', 'text' => '']);
    } catch (ValidationError $e) {
        check(array_keys($e->errors) === ['name', 'text'], 'reports every bad field at once');
    }
};

$tests['comments: deleting a post cascades to its comments (foreign keys are on)'] = function () {
    [$pdo, , $uid] = blog();
    $posts = new Posts($pdo);
    $comments = new Comments($pdo);
    $keep = $posts->create($uid, ['title' => 'keep', 'body' => 'b']);
    $gone = $posts->create($uid, ['title' => 'gone', 'body' => 'b']);
    $comments->add($keep, ['name' => 'a', 'text' => 'stays']);
    $comments->add($gone, ['name' => 'a', 'text' => 'goes']);
    $comments->add($gone, ['name' => 'b', 'text' => 'goes too']);
    check($posts->delete($gone), 'delete reports success');
    check((int)$pdo->query('SELECT COUNT(*) FROM comments')->fetchColumn() === 1, 'only the kept comment remains');
    check(count($comments->forPost($keep)) === 1, 'other post untouched');
    $threw = false;
    try {
        $comments->add(12345, ['name' => 'a', 'text' => 'orphan']);
    } catch (PDOException) {
        $threw = true;
    }
    check($threw, 'a comment on a missing post is refused by the foreign key');
};

$tests['users: password hashing, username rules, case-insensitive login'] = function () {
    [$pdo] = blog();
    $users = new Users($pdo);
    $hash = $pdo->query("SELECT password_hash FROM users WHERE username = 'ada'")->fetchColumn();
    check(str_starts_with($hash, '$2y$') && !str_contains($hash, 'correct-horse'), 'bcrypt hash, no plaintext');
    check($users->attempt('ADA', 'correct-horse-1') !== null, 'username is case-insensitive');
    check($users->attempt('ada', 'Correct-horse-1') === null, 'password is case-sensitive');
    check($users->attempt('nobody', 'x') === null, 'unknown user');
    throws(fn() => $users->create('a', 'long-enough-pw'), ValidationError::class, 'short username', 'username');
    throws(fn() => $users->create('bob', 'short'), ValidationError::class, 'short password', 'password');
    $threw = false;
    try {
        $users->create('Ada', 'another-password');
    } catch (PDOException) {
        $threw = true;
    }
    check($threw, 'duplicate username differing only in case is refused');
};

$tests['users: old hashes are upgraded on login'] = function () {
    [$pdo] = blog();
    $weak = password_hash('correct-horse-1', PASSWORD_BCRYPT, ['cost' => 4]);
    $pdo->prepare("UPDATE users SET password_hash = ? WHERE username = 'ada'")->execute([$weak]);
    check((new Users($pdo))->attempt('ada', 'correct-horse-1') !== null, 'login works with old hash');
    $now = $pdo->query("SELECT password_hash FROM users WHERE username = 'ada'")->fetchColumn();
    check($now !== $weak && !password_needs_rehash($now, PASSWORD_DEFAULT), 'rehashed at current cost');
};

$tests['users: lockout after repeated failures, expiring with the window'] = function () {
    $now = 1_000_000;
    [$pdo] = blog(function () use (&$now) { return $now; });
    $users = new Users($pdo, function () use (&$now) { return $now; });
    for ($i = 0; $i < Users::MAX_FAILURES; $i++) {
        check($users->attempt('ada', 'wrong') === null, "failure $i");
    }
    check($users->isLocked('ada'), 'locked');
    check($users->attempt('ada', 'correct-horse-1') === null, 'even the right password is refused while locked');
    check(!$users->isLocked('someone-else'), 'other usernames unaffected');
    $now += Users::WINDOW_SECONDS + 1;
    check(!$users->isLocked('ada'), 'unlocked after the window');
    check($users->attempt('ada', 'correct-horse-1') !== null, 'right password works again');
    check((int)$pdo->query('SELECT COUNT(*) FROM login_failures')->fetchColumn() === 0, 'success clears failures');
};

$tests['users: disabled accounts cannot log in or keep a session'] = function () {
    [$pdo, $app] = blog();
    $c = new Client($app);
    $c->login();
    check($c->get('/admin/posts')->status === 200, 'in while enabled');
    $pdo->exec('UPDATE users SET is_enabled = 0');
    check($c->get('/admin/posts')->status === 303, 'existing session stops working');
    check((new Users($pdo))->attempt('ada', 'correct-horse-1') === null, 'cannot log in');
};

// ---- requests ----------------------------------------------------------------

$tests['home page: empty state, listing, pagination, bad page numbers'] = function () {
    [$pdo, $app, $uid] = blog();
    $c = new Client($app);
    $r = $c->get('/');
    check($r->status === 200 && str_contains($r->body, 'No posts yet.'), 'empty state');
    $posts = new Posts($pdo);
    for ($i = 1; $i <= 6; $i++) {
        $posts->create($uid, ['title' => "Post <$i>", 'body' => "Body $i"]);
    }
    $r = $c->get('/');
    check(str_contains($r->body, 'Post &lt;6&gt;') && !str_contains($r->body, 'Post <6>'), 'titles escaped');
    check(!str_contains($r->body, 'Post &lt;1&gt;'), 'oldest is on page 2');
    check(str_contains($r->body, 'href="/?page=2"'), 'link to page 2');
    check(str_contains($c->get('/?page=2')->body, 'Post &lt;1&gt;'), 'page 2 has it');
    foreach (['3', '0', '-1', 'abc', '1.5'] as $bad) {
        check($c->get("/?page=$bad")->status === 404, "page=$bad is 404");
    }
};

$tests['post page: 404s, security headers, HEAD'] = function () {
    [, $app] = blog();
    $c = new Client($app);
    $r = $c->get('/post/1');
    check($r->status === 404, 'missing post');
    check(str_contains($r->headers['Content-Security-Policy'] ?? '', "default-src 'none'"), 'CSP on every page');
    check(($r->headers['X-Content-Type-Options'] ?? '') === 'nosniff', 'nosniff');
    check($c->get('/post/abc')->status === 404, 'non-numeric id');
    check($c->get('/post/99999999999999999999999')->status === 404, 'huge id');
    check($c->get('/nope')->status === 404, 'unknown path');
    check($c->post('/', [])->status === 405, 'POST to a GET-only page is 405');
    $s = [];
    check($app->handle(new Request('HEAD', '/'), $s)->status === 200, 'HEAD served like GET');
};

$tests['comments over HTTP: PRG redirect, errors keep input, XSS is inert'] = function () {
    [$pdo, $app, $uid] = blog();
    $pid = (new Posts($pdo))->create($uid, ['title' => 'T', 'body' => 'B']);
    $c = new Client($app);

    $r = $c->post("/post/$pid/comments", ['name' => 'Eve', 'website' => 'javascript:alert(1)', 'text' => '<img src=x onerror=alert(1)>']);
    check($r->status === 422, 'invalid website: 422');
    check(str_contains($r->body, 'http:// or https://'), 'field message shown');
    check(str_contains($r->body, '&lt;img src=x onerror=alert(1)&gt;</textarea>'), 'typed text kept, escaped');
    check((int)$pdo->query('SELECT COUNT(*) FROM comments')->fetchColumn() === 0, 'nothing saved');

    $r = $c->post("/post/$pid/comments", ['name' => '"><b>Eve', 'website' => 'https://eve.test/?a=1&b=2', 'text' => "<script>alert(1)</script>\n\nSecond"]);
    check($r->status === 303, 'valid comment redirects');
    check(preg_match('#^/post/' . $pid . '\#comment-(\d+)$#', $r->headers['Location'], $m) === 1, 'to the new comment: ' . $r->headers['Location']);
    $page = $c->get("/post/$pid")->body;
    check(str_contains($page, 'id="comment-' . $m[1] . '"'), 'anchor exists');
    check(!str_contains($page, '<script>alert') && str_contains($page, '&lt;script&gt;alert(1)&lt;/script&gt;'), 'script escaped');
    check(str_contains($page, '&quot;&gt;&lt;b&gt;Eve'), 'name escaped');
    check(str_contains($page, 'href="https://eve.test/?a=1&amp;b=2" rel="nofollow ugc noopener noreferrer"'), 'website link escaped and nofollow');
    check(str_contains($page, '<p>Second</p>'), 'paragraphs kept');
    check(str_contains($page, '1 comment<'), 'singular count');

    check($c->post('/post/999/comments', ['name' => 'a', 'text' => 'b'])->status === 404, 'comment on missing post');
    $r = $c->post("/post/$pid/comments", ['name' => ['x'], 'text' => ['y']]);
    check($r->status === 422, 'array-valued fields are ignored, not a crash');
};

$tests['CSRF: POSTs without the session token are refused'] = function () {
    [$pdo, $app, $uid] = blog();
    $pid = (new Posts($pdo))->create($uid, ['title' => 'T', 'body' => 'B']);
    $c = new Client($app);
    $c->get('/'); // gets a token
    check($c->post("/post/$pid/comments", ['name' => 'a', 'text' => 'b'], false)->status === 403, 'no token');
    check($c->post("/post/$pid/comments", ['name' => 'a', 'text' => 'b', 'csrf' => 'guess'], false)->status === 403, 'wrong token');
    check($c->post('/login', ['username' => 'ada', 'password' => 'correct-horse-1', 'csrf' => ''], false)->status === 403, 'login form too (login CSRF)');
    check(str_contains($c->get("/post/$pid")->body, 'name="csrf" value="' . $c->session['csrf'] . '"'), 'forms carry the token');
};

$tests['login: success rotates token and asks for a new session id; failure is generic'] = function () {
    [, $app] = blog();
    $c = new Client($app);
    $c->get('/');
    $before = $c->session['csrf'];
    $r = $c->login('ada', 'nope');
    check($r->status === 401 && str_contains($r->body, 'Wrong username or password'), 'generic failure');
    check(str_contains($r->body, 'value="ada"') && !str_contains($r->body, 'nope'), 'username kept, password not echoed');
    $u = $c->login('nobody', 'nope');
    check(str_replace('nobody', 'ada', $u->body) === $r->body, 'unknown user looks identical');

    $r = $c->login();
    check($r->status === 303 && $r->headers['Location'] === '/admin/posts', 'redirect to admin');
    check($r->regenerateSession, 'session id regenerated (fixation)');
    check($c->session['csrf'] !== $before, 'CSRF token rotated');
    check($c->get('/login')->status === 303, 'login page redirects when logged in');
};

$tests['login: ?next= returns you where you were, but never off-site'] = function () {
    [$pdo, $app, $uid] = blog();
    $pid = (new Posts($pdo))->create($uid, ['title' => 'T', 'body' => 'B']);
    $c = new Client($app);
    $r = $c->get("/admin/posts/$pid/edit");
    check($r->status === 303 && $r->headers['Location'] === "/login?next=%2Fadmin%2Fposts%2F$pid%2Fedit", 'guard sends to login with next');
    check(str_contains($c->get($r->headers['Location'])->body, 'name="next" value="/admin/posts/' . $pid . '/edit"'), 'form carries next');
    $r = $c->post('/login', ['username' => 'ada', 'password' => 'correct-horse-1', 'next' => "/admin/posts/$pid/edit"]);
    check($r->headers['Location'] === "/admin/posts/$pid/edit", 'back to the edit page');

    $c2 = new Client($app);
    $r = $c2->post('/login', ['username' => 'ada', 'password' => 'correct-horse-1', 'next' => '//evil.example/']);
    check($r->headers['Location'] === '/admin/posts', 'off-site next ignored');
};

$tests['admin: every admin route needs a login'] = function () {
    [$pdo, $app, $uid] = blog();
    $pid = (new Posts($pdo))->create($uid, ['title' => 'T', 'body' => 'B']);
    $cid = (new Comments($pdo))->add($pid, ['name' => 'a', 'text' => 'b']);
    $c = new Client($app);
    foreach (['/admin', '/admin/posts', '/admin/posts/new', "/admin/posts/$pid/edit"] as $url) {
        $r = $c->get($url);
        check($r->status === 303 && str_starts_with($r->headers['Location'], '/login'), "GET $url guarded");
    }
    foreach (['/admin/posts/new', "/admin/posts/$pid/edit", "/admin/posts/$pid/delete", "/admin/comments/$cid/delete"] as $url) {
        $r = $c->post($url, ['title' => 'hacked', 'body' => 'hacked']);
        check($r->status === 303 && str_starts_with($r->headers['Location'], '/login'), "POST $url guarded");
    }
    check((new Posts($pdo))->find($pid)['title'] === 'T', 'post untouched');
    check((new Comments($pdo))->find($cid) !== null, 'comment untouched');
};

$tests['admin: write, edit, delete a post and moderate comments'] = function () {
    [$pdo, $app] = blog();
    $c = new Client($app);
    $c->login();

    $r = $c->post('/admin/posts/new', ['title' => '', 'body' => 'kept body']);
    check($r->status === 422 && str_contains($r->body, 'A title is required.') && str_contains($r->body, 'kept body</textarea>'), 'validation re-renders with input');

    $r = $c->post('/admin/posts/new', ['title' => 'First', 'body' => "Para one.\n\nPara two."]);
    check($r->status === 303 && preg_match('#^/post/(\d+)$#', $r->headers['Location'], $m) === 1, 'publish redirects to the post');
    $pid = (int)$m[1];
    $page = $c->get("/post/$pid")->body;
    check(str_contains($page, '<p>Para one.</p>') && str_contains($page, "/admin/posts/$pid/edit"), 'post shown with edit link');

    check(str_contains($c->get("/admin/posts/$pid/edit")->body, 'value="First"'), 'edit form prefilled');
    $r = $c->post("/admin/posts/$pid/edit", ['title' => 'First (edited)', 'body' => 'New body']);
    check($r->status === 303, 'edit saved');
    check(str_contains($c->get("/post/$pid")->body, 'edited'), 'shows edited note');
    check($c->post('/admin/posts/999/edit', ['title' => 'x', 'body' => 'y'])->status === 404, 'edit missing post');

    $c->post("/post/$pid/comments", ['name' => 'Spammer', 'text' => 'buy now']);
    $cid = (int)$pdo->query('SELECT id FROM comments')->fetchColumn();
    check(str_contains($c->get("/post/$pid")->body, "/admin/comments/$cid/delete"), 'delete button for admin');
    $r = $c->post("/admin/comments/$cid/delete");
    check($r->status === 303 && $r->headers['Location'] === "/post/$pid#comments", 'comment deleted');
    check(!str_contains($c->get("/post/$pid")->body, 'Spammer'), 'gone from page');
    check($c->post("/admin/comments/$cid/delete")->status === 404, 'deleting twice is 404');

    $list = $c->get('/admin/posts')->body;
    check(str_contains($list, 'First (edited)'), 'admin list');
    $r = $c->post("/admin/posts/$pid/delete");
    check($r->status === 303 && $r->headers['Location'] === '/admin/posts', 'delete redirects');
    $list = $c->get('/admin/posts')->body;
    check(str_contains($list, 'Post deleted.'), 'flash message shown once');
    check(!str_contains($c->get('/admin/posts')->body, 'Post deleted.'), '...and only once');
    check($c->get("/post/$pid")->status === 404, 'post gone');
};

$tests['logout: needs CSRF, clears the session'] = function () {
    [, $app] = blog();
    $c = new Client($app);
    $c->login();
    check($c->post('/logout', [], false)->status === 403, 'a cross-site logout link cannot log you out');
    $r = $c->post('/logout');
    check($r->status === 303 && $r->destroySession, 'logout destroys session');
    check(!isset($c->session['user_id']), 'user id gone');
    check($c->get('/admin/posts')->status === 303, 'admin locked again');
};

$tests['errors: an exception becomes a 500 page without leaking details'] = function () {
    [$pdo, $app] = blog();
    $pdo->exec('DROP TABLE comments');
    $c = new Client($app);
    $pid = 1;
    $pdo->exec("INSERT INTO posts (title, body, user_id) VALUES ('t', 'b', 1)");
    $log = ini_set('error_log', '/dev/null');
    $r = $c->get("/post/$pid");
    ini_set('error_log', $log === false ? '' : $log);
    check($r->status === 500, 'status 500');
    check(!str_contains($r->body, 'SQLSTATE') && !str_contains($r->body, 'comments'), 'no SQL in the page');
};

// ---- end to end ----------------------------------------------------------------

$tests['e2e: install script + php -S + real cookies'] = function () {
    if (!function_exists('curl_init')) {
        check(true, 'skipped: no curl extension');
        return;
    }
    $dir = sys_get_temp_dir() . '/blog-e2e-' . bin2hex(random_bytes(4));
    mkdir($dir);
    $db = "$dir/blog.sqlite";
    $root = dirname(__DIR__);
    exec('BLOG_DB=' . escapeshellarg($db) . ' ' . PHP_BINARY . ' ' . escapeshellarg("$root/bin/install.php") . ' editor e2e-password-1 2>&1', $out, $code);
    check($code === 0 && str_contains(implode("\n", $out), 'Log in as:  editor'), 'install: ' . implode(' | ', $out));
    exec('BLOG_DB=' . escapeshellarg($db) . ' ' . PHP_BINARY . ' ' . escapeshellarg("$root/bin/install.php") . ' 2>&1', $out2, $code2);
    check($code2 === 1, 'second install refuses to overwrite');
    check((fileperms($db) & 0777) === 0600, 'database file is private');

    $port = 0;
    $sock = stream_socket_server('tcp://127.0.0.1:0');
    $port = (int)substr(strrchr(stream_socket_get_name($sock, false), ':'), 1);
    fclose($sock);
    $cmd = ['env', "BLOG_DB=$db", PHP_BINARY, '-S', "127.0.0.1:$port", '-t', "$root/public", "$root/public/index.php"];
    $proc = proc_open($cmd, [0 => ['file', '/dev/null', 'r'], 1 => ['file', "$dir/out.log", 'w'], 2 => ['file', "$dir/err.log", 'w']], $pipes);
    try {
        $base = "http://127.0.0.1:$port";
        for ($i = 0; $i < 50 && @file_get_contents("$base/style.css") === false; $i++) {
            usleep(100_000);
        }
        $jar = "$dir/cookies.txt";
        $req = function (string $method, string $path, array $form = []) use ($base, $jar): array {
            $ch = curl_init($base . $path);
            curl_setopt_array($ch, [CURLOPT_RETURNTRANSFER => true, CURLOPT_HEADER => true,
                CURLOPT_COOKIEJAR => $jar, CURLOPT_COOKIEFILE => $jar, CURLOPT_CUSTOMREQUEST => $method]);
            if ($method === 'POST') {
                curl_setopt($ch, CURLOPT_POSTFIELDS, http_build_query($form));
            }
            $raw = curl_exec($ch);
            $status = curl_getinfo($ch, CURLINFO_RESPONSE_CODE);
            $hsize = curl_getinfo($ch, CURLINFO_HEADER_SIZE);
            return [$status, substr($raw, 0, $hsize), substr($raw, $hsize)];
        };
        $token = fn(string $html): string => preg_match('/name="csrf" value="([0-9a-f]{64})"/', $html, $m) ? $m[1] : '';

        [$s, $h, $b] = $req('GET', '/');
        check($s === 200 && str_contains($b, 'Hello, world'), 'welcome post on home page');
        check(preg_match('/Set-Cookie: blog_session=[^;]+; path=\/; HttpOnly; SameSite=Lax/i', $h) === 1, 'cookie flags: ' . trim($h));
        [$s, , $css] = $req('GET', '/style.css');
        check($s === 200 && str_contains($css, '--accent'), 'static file served');

        [, , $b] = $req('GET', '/login');
        preg_match('/blog_session\s+(\S+)/', file_get_contents($jar), $m1);
        [$s, $h] = $req('POST', '/login', ['csrf' => $token($b), 'username' => 'editor', 'password' => 'e2e-password-1']);
        check($s === 303 && str_contains($h, 'Location: /admin/posts'), "login redirect ($s)");
        preg_match('/blog_session\s+(\S+)/', file_get_contents($jar), $m2);
        check(($m1[1] ?? 'a') !== ($m2[1] ?? 'a'), 'session id changed at login');

        [, , $b] = $req('GET', '/admin/posts/new');
        [$s, $h] = $req('POST', '/admin/posts/new', ['csrf' => $token($b), 'title' => 'From e2e', 'body' => 'Hello over HTTP']);
        check($s === 303 && preg_match('#Location: /post/(\d+)#', $h, $pm) === 1, 'post created');
        [, , $b] = $req('GET', "/post/{$pm[1]}");
        [$s, $h] = $req('POST', "/post/{$pm[1]}/comments", ['csrf' => $token($b), 'name' => 'Reader', 'text' => 'Nice']);
        check($s === 303, 'comment posted');
        [, , $b] = $req('GET', '/');
        check(str_contains($b, 'From e2e') && str_contains($b, '1 comment'), 'home shows new post with comment count');

        [, , $b] = $req('GET', '/admin/posts');
        [$s] = $req('POST', '/logout', ['csrf' => $token($b)]);
        check($s === 303, 'logout');
        [$s] = $req('GET', '/admin/posts');
        check($s === 303, 'admin locked after logout');
    } finally {
        proc_terminate($proc);
        proc_close($proc);
        exec('rm -rf ' . escapeshellarg($dir));
    }
};

// ---- run ---------------------------------------------------------------------

$only = $argv[1] ?? null;
$start = microtime(true);
foreach ($tests as $name => $fn) {
    if ($only !== null && !str_contains($name, $only)) {
        continue;
    }
    $current = $name;
    $before = count($failures);
    try {
        $fn();
    } catch (\Throwable $t) {
        $failures[] = "[$name] threw " . get_class($t) . ': ' . $t->getMessage() . ' @ ' . $t->getFile() . ':' . $t->getLine();
    }
    echo (count($failures) === $before ? 'ok   ' : 'FAIL ') . $name . "\n";
}
printf("\n%d tests, %d checks, %d failures (%.2fs)\n", count($tests), $checks, count($failures), microtime(true) - $start);
foreach ($failures as $f) {
    echo "  - $f\n";
}
exit($failures ? 1 : 0);
