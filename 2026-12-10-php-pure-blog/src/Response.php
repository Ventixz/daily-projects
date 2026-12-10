<?php
declare(strict_types=1);

namespace Blog;

final class Response
{
    /** Set when the session id must be regenerated (on login, against session fixation). */
    public bool $regenerateSession = false;
    /** Set when the session must be destroyed (logout). */
    public bool $destroySession = false;

    public function __construct(
        public int $status = 200,
        public string $body = '',
        public array $headers = [],
    ) {
    }

    public static function redirect(string $to, int $status = 303): self
    {
        // 303 See Other: after a POST, the browser follows with a GET. That's Post/Redirect/Get,
        // and it's why refreshing after posting a comment doesn't post it twice.
        return new self($status, '', ['Location' => $to]);
    }

    public function send(): void
    {
        http_response_code($this->status);
        foreach ($this->headers as $k => $v) {
            header("$k: $v");
        }
        echo $this->body;
    }
}
