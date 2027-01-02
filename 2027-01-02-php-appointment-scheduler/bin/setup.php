<?php
declare(strict_types=1);

// php bin/setup.php [password] — creates the database, or sets a new password (and a new feed address) in an existing one.
require __DIR__ . '/../src/load.php';

try {
    new Config(require getenv('SCHEDULER_CONFIG') ?: __DIR__ . '/../config.php');
} catch (InvalidArgumentException $e) {
    fwrite(STDERR, $e->getMessage() . "\n");
    exit(1);
}
$password = $argv[1] ?? bin2hex(random_bytes(8));
if (strlen($password) < 10 || strlen($password) > 72) { // bcrypt ignores everything after 72 bytes
    fwrite(STDERR, "The password needs 10 to 72 characters.\n");
    exit(1);
}
$path = getenv('SCHEDULER_DB') ?: __DIR__ . '/../data/scheduler.sqlite';
if (!is_dir(dirname($path))) {
    mkdir(dirname($path), 0700, true);
}
umask(0077); // names and email addresses: nobody else's business
$store = new Store($path);
$store->createTables();
$store->set('password', password_hash($password, PASSWORD_BCRYPT));
$store->set('feed', bin2hex(random_bytes(16)));
echo "Ready. Password for /admin: ", isset($argv[1]) ? '(the one you gave)' : $password, "\n",
    "Start it with: php -S 127.0.0.1:8000 -t public public/index.php\n";
