<?php
declare(strict_types=1);

namespace Blog;

final class Html
{
    /** Escape for HTML text and double- or single-quoted attributes. */
    public static function e(?string $value): string
    {
        return htmlspecialchars($value ?? '', ENT_QUOTES | ENT_SUBSTITUTE | ENT_HTML5, 'UTF-8');
    }

    /**
     * Plain text to paragraphs: blank lines split paragraphs and single newlines become <br>.
     * Escapes first and adds the markup after, so user text can never add tags.
     */
    public static function paragraphs(string $text): string
    {
        $text = str_replace(["\r\n", "\r"], "\n", trim($text));
        if ($text === '') {
            return '';
        }
        $out = [];
        foreach (preg_split('/\n{2,}/', $text) as $para) {
            $out[] = '<p>' . nl2br(self::e(trim($para)), false) . '</p>';
        }
        return implode("\n", $out);
    }

    /** First $limit characters on a word boundary, with an ellipsis when cut. */
    public static function excerpt(string $text, int $limit = 200): string
    {
        $text = trim((string) preg_replace('/\s+/u', ' ', $text));
        if (mb_strlen($text) <= $limit) {
            return $text;
        }
        $cut = mb_substr($text, 0, $limit);
        $space = mb_strrpos($cut, ' ');
        if ($space !== false && $space > $limit / 2) {
            $cut = mb_substr($cut, 0, $space);
        }
        return rtrim($cut, " ,.;:") . '…';
    }

    public static function date(string $utc): string
    {
        return (new \DateTimeImmutable($utc, new \DateTimeZone('UTC')))->format('j M Y');
    }
}
