<?php
declare(strict_types=1);

namespace Blog;

/** Each method returns field => message for every problem found; an empty array means valid. */
final class Validator
{
    public const TITLE_MAX = 200;
    public const BODY_MAX = 50_000;
    public const NAME_MAX = 80;
    public const WEBSITE_MAX = 300;
    public const COMMENT_MAX = 5_000;

    /** @return array<string, string> */
    public static function post(string $title, string $body): array
    {
        $errors = [];
        if (trim($title) === '') {
            $errors['title'] = 'A post needs a title.';
        } elseif (mb_strlen($title) > self::TITLE_MAX) {
            $errors['title'] = 'Keep the title under ' . self::TITLE_MAX . ' characters.';
        }
        if (trim($body) === '') {
            $errors['body'] = 'A post needs some text.';
        } elseif (mb_strlen($body) > self::BODY_MAX) {
            $errors['body'] = 'The post is too long.';
        }
        return $errors;
    }

    /** @return array<string, string> */
    public static function comment(string $name, string $website, string $text): array
    {
        $errors = [];
        if (trim($name) === '') {
            $errors['name'] = 'Please give your name.';
        } elseif (mb_strlen($name) > self::NAME_MAX) {
            $errors['name'] = 'Keep your name under ' . self::NAME_MAX . ' characters.';
        }
        if ($website !== '' && !self::isSafeWebsite($website)) {
            $errors['website'] = 'The website must be a full http:// or https:// address.';
        }
        if (trim($text) === '') {
            $errors['text'] = 'The comment is empty.';
        } elseif (mb_strlen($text) > self::COMMENT_MAX) {
            $errors['text'] = 'Keep comments under ' . self::COMMENT_MAX . ' characters.';
        }
        return $errors;
    }

    /**
     * The website ends up in an href. Escaping alone doesn't stop "javascript:alert(1)",
     * because it contains nothing to escape. So only http(s) URLs with a host are accepted.
     */
    public static function isSafeWebsite(string $url): bool
    {
        if (strlen($url) > self::WEBSITE_MAX || filter_var($url, FILTER_VALIDATE_URL) === false) {
            return false;
        }
        $scheme = strtolower((string) parse_url($url, PHP_URL_SCHEME));
        $host = parse_url($url, PHP_URL_HOST);
        return in_array($scheme, ['http', 'https'], true) && is_string($host) && $host !== '';
    }
}
