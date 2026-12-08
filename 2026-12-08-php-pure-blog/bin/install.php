<?php
// Creates the database, the admin user and two sample posts.
//   php bin/install.php                 # data/blog.sqlite, random admin password printed once
//   BLOG_DB=/path/blog.sqlite BLOG_ADMIN_PASSWORD='...' php bin/install.php
declare(strict_types=1);
require __DIR__ . '/../src/bootstrap.php';

use Blog\{CommentRepository, Database, PostRepository, UserRepository};

if (PHP_SAPI !== 'cli') {
    exit("Run this from the command line.\n");
}

$path = Database::defaultPath();
if (!is_dir(dirname($path))) {
    mkdir(dirname($path), 0775, true);
}
$pdo = Database::connect($path);
$users = new UserRepository($pdo);

if (Database::isInstalled($pdo) && $users->count() > 0) {
    fwrite(STDERR, "Already installed at $path. Delete that file to start again.\n");
    exit(1);
}

$password = getenv('BLOG_ADMIN_PASSWORD') ?: rtrim(strtr(base64_encode(random_bytes(12)), '+/', '-_'), '=');
$username = getenv('BLOG_ADMIN_USER') ?: 'admin';

$pdo->beginTransaction();
Database::install($pdo);
$userId = $users->create($username, $password);
$posts = new PostRepository($pdo);
$comments = new CommentRepository($pdo);

$first = $posts->create('Here is my first post', <<<'TXT'
    This blog is written in plain PHP: no framework and no template engine. A handful of classes sit on PDO and SQLite.

    Every page is a single PHP file in public/. They share a little glue for sessions, CSRF tokens and templates.
    TXT, $userId);
$comments->add($first, 'Jamie', 'https://example.com/', 'Nice and simple. Does it escape what I type here? <b>Let’s see</b>.');
$comments->add($first, 'Sam', null, "Comments are plain text.\n\nBlank lines make paragraphs.");

$posts->create('Now for a second article', <<<'TXT'
    Log in to write, edit and delete posts, and to delete comments.

    Visitors can comment without an account.
    TXT, $userId);
$pdo->commit();

echo "Installed at $path\n";
echo "Log in as: $username\n";
if (!getenv('BLOG_ADMIN_PASSWORD')) {
    echo "Password:  $password   (shown only this once)\n";
}
