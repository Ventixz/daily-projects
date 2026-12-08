<?php
declare(strict_types=1);

namespace Blog\Tests\Http;

/** A browser stand-in: keeps cookies, does not follow redirects. */
final class Client
{
    private \CurlHandle $curl;

    public function __construct(private string $baseUrl)
    {
        $this->curl = curl_init();
        curl_setopt_array($this->curl, [
            CURLOPT_RETURNTRANSFER => true,
            CURLOPT_HEADER => true,
            CURLOPT_FOLLOWLOCATION => false,
            CURLOPT_COOKIEFILE => '',
            CURLOPT_PROXY => '',
            CURLOPT_NOPROXY => '*',
            CURLOPT_TIMEOUT => 10,
        ]);
    }

    public function get(string $path): Response
    {
        curl_setopt($this->curl, CURLOPT_HTTPGET, true);
        return $this->send($path);
    }

    /** @param array<string, string> $fields */
    public function post(string $path, array $fields): Response
    {
        curl_setopt($this->curl, CURLOPT_POST, true);
        curl_setopt($this->curl, CURLOPT_POSTFIELDS, http_build_query($fields));
        return $this->send($path);
    }

    /** Value of the session cookie, or null before the server has set one. */
    public function sessionId(): ?string
    {
        foreach (curl_getinfo($this->curl, CURLINFO_COOKIELIST) as $line) {
            $parts = explode("\t", $line);
            if (($parts[5] ?? '') === 'blog_session') {
                return $parts[6];
            }
        }
        return null;
    }

    /** Fetches $formPage and returns the CSRF token from its first form. */
    public function csrf(string $formPage): string
    {
        $html = $this->get($formPage)->body;
        if (!preg_match('/name="csrf" value="([0-9a-f]{64})"/', $html, $m)) {
            throw new \RuntimeException("no csrf token on $formPage");
        }
        return $m[1];
    }

    public function login(string $password = Server::ADMIN_PASSWORD): Response
    {
        return $this->post('/login.php', [
            'csrf' => $this->csrf('/login.php'),
            'username' => 'admin',
            'password' => $password,
        ]);
    }

    private function send(string $path): Response
    {
        curl_setopt($this->curl, CURLOPT_URL, $this->baseUrl . $path);
        $raw = curl_exec($this->curl);
        if ($raw === false) {
            throw new \RuntimeException(curl_error($this->curl));
        }
        $headerSize = curl_getinfo($this->curl, CURLINFO_HEADER_SIZE);
        $headers = [];
        foreach (explode("\r\n", substr($raw, 0, $headerSize)) as $line) {
            if (str_contains($line, ':')) {
                [$name, $value] = explode(':', $line, 2);
                $headers[strtolower($name)] = trim($value);
            }
        }
        return new Response(curl_getinfo($this->curl, CURLINFO_RESPONSE_CODE), $headers, substr($raw, $headerSize));
    }
}
