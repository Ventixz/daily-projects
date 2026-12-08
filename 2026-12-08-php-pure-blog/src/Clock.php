<?php
declare(strict_types=1);

namespace Blog;

/** Timestamps are stored as UTC 'Y-m-d H:i:s' strings, which sort correctly as text. */
final class Clock
{
    public static function now(): string
    {
        return gmdate('Y-m-d H:i:s');
    }
}
