<?php
declare(strict_types=1);

/** HTML-escape for text and for quoted attribute values. Every echo in templates goes through this. */
function e(?string $s): string
{
    return htmlspecialchars($s ?? '', ENT_QUOTES | ENT_SUBSTITUTE | ENT_HTML5, 'UTF-8');
}

/** Turn plain text into paragraphs: blank lines split paragraphs, single newlines become <br>. Escapes first. */
function paragraphs(string $text): string
{
    $text = str_replace(["\r\n", "\r"], "\n", trim($text));
    if ($text === '') {
        return '';
    }
    $out = [];
    foreach (preg_split('/\n\s*\n/', $text) as $para) {
        $out[] = '<p>' . nl2br(e(trim($para)), false) . '</p>';
    }
    return implode("\n", $out);
}

/** Human date from a stored UTC timestamp ("2026-12-10 13:05:00"). */
function nice_date(string $utc): string
{
    $d = new DateTimeImmutable($utc, new DateTimeZone('UTC'));
    return $d->format('j M Y, H:i') . ' UTC';
}

/** First ~$len characters of a body, cut at a word boundary. */
function excerpt(string $body, int $len = 220): string
{
    $flat = trim(preg_replace('/\s+/u', ' ', $body));
    if (mb_strlen($flat) <= $len) {
        return $flat;
    }
    $cut = mb_substr($flat, 0, $len);
    $space = mb_strrpos($cut, ' ');
    return rtrim(mb_substr($cut, 0, $space ?: $len), " ,.;:") . '…';
}
