<?php
// Loads the Blog\ classes from src/. The app needs no Composer; Composer is only for PHPUnit.
declare(strict_types=1);

spl_autoload_register(static function (string $class): void {
    $prefix = 'Blog\\';
    if (!str_starts_with($class, $prefix)) {
        return;
    }
    $file = __DIR__ . '/' . str_replace('\\', '/', substr($class, strlen($prefix))) . '.php';
    if (is_file($file)) {
        require $file;
    }
});
