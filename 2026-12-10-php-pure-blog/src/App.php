<?php
declare(strict_types=1);

namespace Blog;

use PDO;

/**
 * The whole blog as one function: (Request, &session) -> Response.
 * public/index.php connects it to PHP's superglobals; tests call it directly.
 */
final class App
{
    public const PER_PAGE = 5;

    private Posts $posts;
    private Comments $comments;
    private Users $users;
    private View $view;
    private array $session = [];
    private ?array $user = null;

    public function __construct(private PDO $pdo, public string $blogTitle = 'A Pure PHP Blog', ?Users $users = null)
    {
        $this->posts = new Posts($pdo);
        $this->comments = new Comments($pdo);
        $this->users = $users ?? new Users($pdo);
        $this->view = new View(dirname(__DIR__) . '/templates');
    }

    public function handle(Request $req, array &$session): Response
    {
        $this->session = &$session;
        $this->session['csrf'] ??= bin2hex(random_bytes(32));
        $this->user = isset($session['user_id']) ? $this->users->find((int)$session['user_id']) : null;
        if ($this->user && !$this->user['is_enabled']) {
            $this->user = null;
        }

        try {
            if ($req->method === 'POST' && !$this->csrfOk($req)) {
                $res = $this->page('error', ['title' => 'Form expired',
                    'message' => 'That form was too old or came from another site. Go back, reload and try again.'], 403);
            } else {
                $res = $this->route($req);
            }
        } catch (\Throwable $t) {
            error_log((string)$t);
            $res = $this->page('error', ['title' => 'Something went wrong', 'message' => 'Please try again later.'], 500);
        }
        $res->headers += self::securityHeaders();
        return $res;
    }

    public static function securityHeaders(): array
    {
        return [
            'Content-Security-Policy' => "default-src 'none'; style-src 'self'; img-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'",
            'X-Content-Type-Options' => 'nosniff',
            'Referrer-Policy' => 'same-origin',
        ];
    }

    private function route(Request $r): Response
    {
        $m = $r->method;
        $p = rtrim($r->path, '/') ?: '/';
        $args = [];
        $match = static function (string $pattern) use ($p, &$args): bool {
            if (preg_match('#^' . $pattern . '$#', $p, $mm)) {
                $args = array_map('intval', array_slice($mm, 1));
                return true;
            }
            return false;
        };

        $routes = [
            ['GET', '/', fn($a) => $this->home($r)],
            ['GET', '/post/(\d+)', fn($a) => $this->showPost($a[0])],
            ['POST', '/post/(\d+)/comments', fn($a) => $this->addComment($r, $a[0])],
            ['GET', '/login', fn($a) => $this->loginForm($r)],
            ['POST', '/login', fn($a) => $this->login($r)],
            ['POST', '/logout', fn($a) => $this->logout()],
            ['GET', '/admin', fn($a) => $this->guard($r, fn() => Response::redirect('/admin/posts'))],
            ['GET', '/admin/posts', fn($a) => $this->guard($r, fn() => $this->adminPosts())],
            ['GET', '/admin/posts/new', fn($a) => $this->guard($r, fn() => $this->editForm(null))],
            ['POST', '/admin/posts/new', fn($a) => $this->guard($r, fn() => $this->savePost($r, null))],
            ['GET', '/admin/posts/(\d+)/edit', fn($a) => $this->guard($r, fn() => $this->editForm($a[0]))],
            ['POST', '/admin/posts/(\d+)/edit', fn($a) => $this->guard($r, fn() => $this->savePost($r, $a[0]))],
            ['POST', '/admin/posts/(\d+)/delete', fn($a) => $this->guard($r, fn() => $this->deletePost($a[0]))],
            ['POST', '/admin/comments/(\d+)/delete', fn($a) => $this->guard($r, fn() => $this->deleteComment($a[0]))],
        ];
        $pathMatched = false;
        foreach ($routes as [$method, $pattern, $handler]) {
            if ($match($pattern)) {
                $pathMatched = true;
                if ($method === $m || ($method === 'GET' && $m === 'HEAD')) {
                    return $handler($args);
                }
            }
        }
        if ($pathMatched) {
            $res = $this->page('error', ['title' => 'Method not allowed', 'message' => 'That page does not accept this kind of request.'], 405);
            return $res;
        }
        return $this->notFound();
    }

    // ---- public pages -------------------------------------------------------

    private function home(Request $r): Response
    {
        $total = $this->posts->count();
        $pages = max(1, (int)ceil($total / self::PER_PAGE));
        $page = filter_var($r->query['page'] ?? 1, FILTER_VALIDATE_INT, ['options' => ['min_range' => 1]]);
        if ($page === false || $page > $pages) {
            return $this->notFound();
        }
        return $this->page('home', [
            'title' => $page > 1 ? "Page $page" : null,
            'posts' => $this->posts->page($page, self::PER_PAGE),
            'pageNo' => $page,
            'pages' => $pages,
        ]);
    }

    private function showPost(int $id, array $form = [], array $errors = [], int $status = 200): Response
    {
        $post = $this->posts->find($id);
        if (!$post) {
            return $this->notFound();
        }
        return $this->page('post', [
            'title' => $post['title'],
            'post' => $post,
            'comments' => $this->comments->forPost($id),
            'form' => $form,
            'errors' => $errors,
        ], $status);
    }

    private function addComment(Request $r, int $postId): Response
    {
        if (!$this->posts->find($postId)) {
            return $this->notFound();
        }
        $form = ['name' => $r->input('name'), 'website' => $r->input('website'), 'text' => $r->input('text')];
        try {
            $cid = $this->comments->add($postId, $form);
        } catch (ValidationError $e) {
            // Re-show the post with the visitor's text kept, so nothing they typed is lost.
            return $this->showPost($postId, $form, $e->errors, 422);
        }
        return Response::redirect("/post/$postId#comment-$cid");
    }

    // ---- auth ---------------------------------------------------------------

    private function loginForm(Request $r, string $error = '', int $status = 200): Response
    {
        if ($this->user) {
            return Response::redirect('/admin/posts');
        }
        return $this->page('login', [
            'title' => 'Log in',
            'error' => $error,
            'next' => self::safeNext((string)($r->query['next'] ?? $r->input('next'))),
            'username' => $r->input('username'),
        ], $status);
    }

    private function login(Request $r): Response
    {
        $id = $this->users->attempt($r->input('username'), $r->input('password'));
        if ($id === null) {
            return $this->loginForm($r, 'Wrong username or password, or too many attempts. Try again later.', 401);
        }
        $this->session['user_id'] = $id;
        // New privilege level: new CSRF token and (in index.php) a new session id.
        $this->session['csrf'] = bin2hex(random_bytes(32));
        $res = Response::redirect(self::safeNext($r->input('next')) ?: '/admin/posts');
        $res->regenerateSession = true;
        return $res;
    }

    private function logout(): Response
    {
        $this->session = [];
        $res = Response::redirect('/');
        $res->destroySession = true;
        return $res;
    }

    /**
     * Only accept a local path for the after-login redirect. "//evil.example" and "/\evil.example"
     * are treated by browsers as other hosts, which would make the login page an open redirect.
     */
    public static function safeNext(string $next): string
    {
        if ($next === '' || $next[0] !== '/' || str_starts_with($next, '//') || str_contains($next, '\\')
            || preg_match('/[\x00-\x1f]/', $next)) {
            return '';
        }
        return $next;
    }

    private function guard(Request $r, callable $then): Response
    {
        if (!$this->user) {
            $next = $r->method === 'GET' ? $r->path : '/admin/posts';
            return Response::redirect('/login?next=' . rawurlencode($next));
        }
        return $then();
    }

    // ---- admin --------------------------------------------------------------

    private function adminPosts(): Response
    {
        $rows = $this->pdo->query(<<<SQL
            SELECT p.id, p.title, p.created_at, p.updated_at, COUNT(c.id) AS comment_count
            FROM posts p LEFT JOIN comments c ON c.post_id = p.id
            GROUP BY p.id ORDER BY p.created_at DESC, p.id DESC
            SQL)->fetchAll();
        return $this->page('admin_posts', ['title' => 'All posts', 'rows' => $rows,
            'flash' => $this->takeFlash()]);
    }

    private function editForm(?int $id, ?array $form = null, array $errors = [], int $status = 200): Response
    {
        $post = null;
        if ($id !== null) {
            $post = $this->posts->find($id);
            if (!$post) {
                return $this->notFound();
            }
        }
        return $this->page('edit', [
            'title' => $post ? 'Edit post' : 'New post',
            'post' => $post,
            'form' => $form ?? ['title' => $post['title'] ?? '', 'body' => $post['body'] ?? ''],
            'errors' => $errors,
        ], $status);
    }

    private function savePost(Request $r, ?int $id): Response
    {
        $form = ['title' => $r->input('title'), 'body' => $r->input('body')];
        if ($id !== null && !$this->posts->find($id)) {
            return $this->notFound();
        }
        try {
            if ($id === null) {
                $id = $this->posts->create((int)$this->user['id'], $form);
            } else {
                $this->posts->update($id, $form);
            }
        } catch (ValidationError $e) {
            return $this->editForm($id, $form, $e->errors, 422);
        }
        return Response::redirect("/post/$id");
    }

    private function deletePost(int $id): Response
    {
        if (!$this->posts->delete($id)) {
            return $this->notFound();
        }
        $this->session['flash'] = 'Post deleted.';
        return Response::redirect('/admin/posts');
    }

    private function deleteComment(int $id): Response
    {
        $c = $this->comments->find($id);
        if (!$c) {
            return $this->notFound();
        }
        $this->comments->delete($id);
        return Response::redirect('/post/' . $c['post_id'] . '#comments');
    }

    // ---- helpers ------------------------------------------------------------

    private function csrfOk(Request $r): bool
    {
        $sent = $r->input('csrf');
        return $sent !== '' && hash_equals($this->session['csrf'], $sent);
    }

    private function takeFlash(): ?string
    {
        $f = $this->session['flash'] ?? null;
        unset($this->session['flash']);
        return $f;
    }

    private function notFound(): Response
    {
        return $this->page('error', ['title' => 'Not found', 'message' => 'There is nothing at this address.'], 404);
    }

    private function page(string $template, array $vars, int $status = 200): Response
    {
        $vars += ['blogTitle' => $this->blogTitle, 'user' => $this->user, 'csrf' => $this->session['csrf'] ?? ''];
        return new Response($status, $this->view->render($template, $vars),
            ['Content-Type' => 'text/html; charset=utf-8']);
    }
}
