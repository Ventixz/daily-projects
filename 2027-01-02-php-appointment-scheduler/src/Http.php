<?php
declare(strict_types=1);

final class Request
{
    public function __construct(
        public readonly string $method,
        public readonly string $path,
        private readonly array $query = [],
        private readonly array $post = [],
    ) {}

    /** ?tz[]=x arrives as an array, and broken UTF-8 as itself. Both count as missing. */
    private static function string(mixed $v): string
    {
        return is_string($v) && mb_check_encoding($v, 'UTF-8') ? $v : '';
    }

    public function query(string $key): string
    {
        return self::string($this->query[$key] ?? '');
    }

    public function post(string $key): string
    {
        return self::string($this->post[$key] ?? '');
    }
}

final class Response
{
    public function __construct(
        public string $body,
        public int $status = 200,
        public array $headers = ['Content-Type' => 'text/html; charset=utf-8'],
        public bool $newSession = false,
    ) {}

    /** 303: the browser follows with GET, so reloading the next page doesn't send the form again. */
    public static function redirect(string $to, bool $newSession = false): self
    {
        return new self('', 303, ['Location' => $to], $newSession);
    }

    public static function calendar(string $ics): self
    {
        return new self($ics, 200, [
            'Content-Type' => 'text/calendar; charset=utf-8',
            'Content-Disposition' => 'attachment; filename="appointment.ics"',
        ]);
    }
}
