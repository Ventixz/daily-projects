<?php
declare(strict_types=1);

namespace Blog\Tests\Http;

/** Runs the real app under `php -S` against a throwaway database. */
final class Server
{
    public const ADMIN_PASSWORD = 'test-admin-password';

    /** @var resource */
    private $process;
    public readonly string $baseUrl;
    public readonly string $dbPath;
    private string $dir;

    public function __construct(bool $install = true)
    {
        $root = dirname(__DIR__, 2);
        $this->dir = sys_get_temp_dir() . '/blog-test-' . bin2hex(random_bytes(6));
        mkdir($this->dir);
        $this->dbPath = $this->dir . '/blog.sqlite';
        $env = ['BLOG_DB' => $this->dbPath, 'BLOG_ADMIN_PASSWORD' => self::ADMIN_PASSWORD] + getenv();

        if ($install) {
            $install = proc_open([PHP_BINARY, $root . '/bin/install.php'], [1 => ['pipe', 'w'], 2 => ['pipe', 'w']], $pipes, null, $env);
            $out = stream_get_contents($pipes[1]) . stream_get_contents($pipes[2]);
            if (proc_close($install) !== 0) {
                throw new \RuntimeException("install failed: $out");
            }
        }

        $port = self::freePort();
        $this->baseUrl = "http://127.0.0.1:$port";
        $log = $this->dir . '/server.log';
        $this->process = proc_open(
            [PHP_BINARY, '-S', "127.0.0.1:$port", '-t', $root . '/public'],
            [0 => ['file', '/dev/null', 'r'], 1 => ['file', $log, 'a'], 2 => ['file', $log, 'a']],
            $pipes,
            $root,
            $env
        );
        $deadline = microtime(true) + 5;
        while (!@fsockopen('127.0.0.1', $port, $errno, $errstr, 0.1)) {
            if (microtime(true) > $deadline) {
                throw new \RuntimeException('php -S did not start: ' . @file_get_contents($log));
            }
            usleep(20_000);
        }
    }

    public function stop(): void
    {
        proc_terminate($this->process);
        proc_close($this->process);
        foreach (glob($this->dir . '/*') ?: [] as $file) {
            unlink($file);
        }
        rmdir($this->dir);
    }

    public function client(): Client
    {
        return new Client($this->baseUrl);
    }

    private static function freePort(): int
    {
        $sock = stream_socket_server('tcp://127.0.0.1:0');
        $name = stream_socket_get_name($sock, false);
        fclose($sock);
        return (int) substr($name, strrpos($name, ':') + 1);
    }
}
