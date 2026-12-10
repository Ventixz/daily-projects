<?php
declare(strict_types=1);

namespace Blog;

final class Request
{
    public function __construct(
        public readonly string $method,
        public readonly string $path,
        public readonly array $query = [],
        public readonly array $post = [],
        public readonly bool $https = false,
    ) {
    }

    public static function fromGlobals(): self
    {
        $path = parse_url($_SERVER['REQUEST_URI'] ?? '/', PHP_URL_PATH) ?: '/';
        return new self(
            strtoupper($_SERVER['REQUEST_METHOD'] ?? 'GET'),
            rawurldecode($path),
            $_GET,
            $_POST,
            !empty($_SERVER['HTTPS']) && $_SERVER['HTTPS'] !== 'off',
        );
    }

    public function input(string $key): string
    {
        $v = $this->post[$key] ?? '';
        return is_string($v) ? $v : '';   // ignore name[]=x array injection
    }
}
