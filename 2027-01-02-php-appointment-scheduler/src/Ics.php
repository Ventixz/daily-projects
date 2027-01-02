<?php
declare(strict_types=1);

/** Calendar files (RFC 5545). Times are written in UTC, so no time-zone rules have to travel along. */
final class Ics
{
    /** @param list<array> $events each: uid, start, end, changed, sequence, cancelled, summary, description, url */
    public static function calendar(string $name, array $events): string
    {
        $lines = ['BEGIN:VCALENDAR', 'VERSION:2.0', 'PRODID:-//daily-projects//appointments//EN', 'METHOD:PUBLISH',
            'X-WR-CALNAME:' . self::text($name)];
        foreach ($events as $e) {
            array_push($lines,
                'BEGIN:VEVENT',
                "UID:{$e['uid']}@appointments",
                'DTSTAMP:' . self::utc($e['changed']),
                'DTSTART:' . self::utc($e['start']),
                'DTEND:' . self::utc($e['end']),
                "SEQUENCE:{$e['sequence']}",
                'STATUS:' . ($e['cancelled'] ? 'CANCELLED' : 'CONFIRMED'),
                'SUMMARY:' . self::text($e['summary']),
            );
            if ($e['description'] !== '') {
                $lines[] = 'DESCRIPTION:' . self::text($e['description']);
            }
            if ($e['url'] !== '') {
                $lines[] = 'URL:' . $e['url'];
            }
            $lines[] = 'END:VEVENT';
        }
        $lines[] = 'END:VCALENDAR';
        return implode('', array_map(self::fold(...), $lines));
    }

    private static function utc(int $ts): string
    {
        return gmdate('Ymd\THis\Z', $ts);
    }

    /** Without this, a line break in a visitor's note could add lines of its own to the owner's calendar. */
    private static function text(string $s): string
    {
        $s = str_replace(["\r\n", "\r"], "\n", $s);
        return str_replace(['\\', ';', ',', "\n"], ['\\\\', '\;', '\,', '\n'], $s);
    }

    /** At most 75 bytes a line; the rest continues after a space. Never cuts through a character. */
    private static function fold(string $line): string
    {
        $out = '';
        while (strlen($line) > 75) {
            $part = mb_strcut($line, 0, 75, 'UTF-8');
            $out .= "$part\r\n";
            $line = ' ' . substr($line, strlen($part));
        }
        return "$out$line\r\n";
    }
}
