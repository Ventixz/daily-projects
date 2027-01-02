<?php
declare(strict_types=1);

/** Every value goes through this on its way into a page. */
function e(string|int $s): string
{
    return htmlspecialchars((string) $s, ENT_QUOTES | ENT_SUBSTITUTE, 'UTF-8');
}

function render(string $template, string $title, array $vars): string
{
    $part = static function (string $__file, array $__vars): string {
        extract($__vars, EXTR_SKIP);
        ob_start();
        try {
            require $__file;
            return ob_get_contents();
        } finally {
            ob_end_clean();
        }
    };
    $dir = __DIR__ . '/../templates';
    $content = $part("$dir/$template.php", $vars + ['title' => $title]);
    return $part("$dir/layout.php", ['content' => $content, 'title' => $title] + $vars);
}

/** "Friday, 8 January 2027, 14:00–15:00", naming the second day if it ends on another one. */
function span(int $start, int $end, DateTimeZone $zone): string
{
    $sameDay = Time::date($start, $zone) === Time::date($end, $zone);
    return Time::format($start, $zone, 'l, j F Y, ') . Time::clock($start, $zone) . '–'
        . ($sameDay ? '' : Time::format($end, $zone, 'D j M, ')) . Time::clock($end, $zone);
}

function zone_name(DateTimeZone $zone, int $at): string
{
    return str_replace('_', ' ', $zone->getName()) . ', ' . Time::offset($at, $zone);
}
