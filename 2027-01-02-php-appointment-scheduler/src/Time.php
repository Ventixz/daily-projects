<?php
declare(strict_types=1);

/** Turning wall-clock times into instants (Unix seconds) and back. */
final class Time
{
    private const SHIFTS = [1800, 3600]; // Lord Howe Island moves its clocks by half an hour, everyone else by one

    /** The instant a wall clock in $zone shows this date and time. 24:00 is the next midnight. */
    public static function instant(string $date, string $time, DateTimeZone $zone): int
    {
        if ($time === '24:00') {
            [$date, $time] = [self::addDays($date, 1), '00:00'];
        }
        $at = new DateTimeImmutable("$date $time", $zone);
        $ts = $at->getTimestamp();
        if ($at->format('Y-m-d H:i') === "$date $time") {
            // When the clocks go back, a time can happen twice. We mean the first one; PHP's choice isn't documented.
            foreach (self::SHIFTS as $shift) {
                if (self::format($ts - $shift, $zone, 'Y-m-d H:i') === "$date $time") {
                    return $ts - $shift;
                }
            }
            return $ts;
        }
        // The clocks jumped over this time. PHP slides it forward by the size of the jump (02:30 -> 03:30);
        // the honest answer is the moment of the jump itself.
        $jumps = array_slice($zone->getTransitions($ts - 2 * 86400, $ts) ?: [], 1); // [0] is just the range start
        return $jumps ? end($jumps)['ts'] : $ts;
    }

    /** Calendar arithmetic on the date alone, so no clock change can get in the way. */
    public static function addDays(string $date, int $days): string
    {
        return gmdate('Y-m-d', strtotime("$date UTC") + $days * 86400);
    }

    public static function format(int $ts, DateTimeZone $zone, string $format): string
    {
        return (new DateTimeImmutable("@$ts"))->setTimezone($zone)->format($format);
    }

    public static function date(int $ts, DateTimeZone $zone): string
    {
        return self::format($ts, $zone, 'Y-m-d');
    }

    /** "09:30", or "02:30 (UTC+1)" when that day has two of them. */
    public static function clock(int $ts, DateTimeZone $zone): string
    {
        $wall = self::format($ts, $zone, 'Y-m-d H:i');
        foreach (self::SHIFTS as $shift) {
            foreach ([$ts - $shift, $ts + $shift] as $other) {
                if (self::format($other, $zone, 'Y-m-d H:i') === $wall) {
                    return substr($wall, 11) . ' (' . self::offset($ts, $zone) . ')';
                }
            }
        }
        return substr($wall, 11);
    }

    public static function offset(int $ts, DateTimeZone $zone): string
    {
        $p = self::format($ts, $zone, 'P');
        return 'UTC' . preg_replace(['/^([+-])0/', '/:00$/'], ['$1', ''], $p);
    }

    public static function isDate(mixed $s): bool
    {
        return is_string($s) && preg_match('/^(20\d\d)-(\d\d)-(\d\d)$/D', $s, $m) && checkdate((int) $m[2], (int) $m[3], (int) $m[1]);
    }

    /** Only names from the database: DateTimeZone itself would also take "+05:00" or "EST". */
    public static function zone(mixed $name): ?DateTimeZone
    {
        // ALL_WITH_BC, because browsers still report old names such as Asia/Calcutta.
        static $names;
        $names ??= array_flip(DateTimeZone::listIdentifiers(DateTimeZone::ALL_WITH_BC));
        return is_string($name) && isset($names[$name]) && ($name === 'UTC' || str_contains($name, '/'))
            ? new DateTimeZone($name) : null;
    }
}
