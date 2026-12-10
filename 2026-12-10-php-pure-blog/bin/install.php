<?php
declare(strict_types=1);

// Creates the database and the first author account.
//   php bin/install.php [username] [password]
// With no password, a random one is generated and printed once.

require dirname(__DIR__) . '/src/autoload.php';

use Blog\Db;
use Blog\Posts;
use Blog\Users;
use Blog\ValidationError;

$dbPath = getenv('BLOG_DB') ?: dirname(__DIR__) . '/data/blog.sqlite';
if (is_file($dbPath)) {
    fwrite(STDERR, "Already installed: $dbPath exists. Delete it to start over.\n");
    exit(1);
}
@mkdir(dirname($dbPath), 0700, true);

$username = $argv[1] ?? 'admin';
$password = $argv[2] ?? rtrim(strtr(base64_encode(random_bytes(12)), '+/', '-_'), '=');

$pdo = Db::open($dbPath);
try {
    $uid = (new Users($pdo))->create($username, $password);
} catch (ValidationError $e) {
    unlink($dbPath);
    fwrite(STDERR, $e->getMessage() . "\n");
    exit(1);
}
(new Posts($pdo))->create($uid, [
    'title' => 'Hello, world',
    'body' => "This is the first post on a blog written in plain PHP.\n\nLog in to edit or delete it, and to write more.",
]);
chmod($dbPath, 0600);

echo "Installed at $dbPath\n";
echo "Log in as:  $username\n";
if (!isset($argv[2])) {
    echo "Password:   $password   (shown once; it is stored only as a hash)\n";
}
