<?php
declare(strict_types=1);

namespace Blog\Tests\Http;

final class Response
{
    /** @param array<string, string> $headers lower-cased names */
    public function __construct(
        public readonly int $status,
        public readonly array $headers,
        public readonly string $body,
    ) {
    }

    public function location(): ?string
    {
        return $this->headers['location'] ?? null;
    }
}
