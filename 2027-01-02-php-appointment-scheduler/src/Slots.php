<?php
declare(strict_types=1);

/** Opening hours minus everything already taken. No database and no clock in here. */
final class Slots
{
    public function __construct(private readonly Config $config) {}

    /**
     * Free start times in [$from, $to).
     *
     * @param list<array{int, int}> $busy   appointments, each including the minutes kept free behind it
     * @param list<array{int, int}> $blocks time off
     * @return list<int>
     */
    public function free(array $service, int $from, int $to, array $busy, array $blocks): array
    {
        $length = $service['minutes'] * 60;
        $busyLength = $length + $service['after'] * 60;
        $windows = $this->windows($from, $to);
        $slots = [];
        foreach ($windows as $i => [$open, $close]) {
            $until = $close;  // how long it stays open: windows that touch, as at midnight, count as one
            for ($j = $i + 1; isset($windows[$j]) && $windows[$j][0] <= $until; $j++) {
                $until = max($until, $windows[$j][1]);
            }
            // Counting real seconds from opening: a skipped hour offers nothing, a repeated one is offered twice.
            for ($s = $open; $s < $close && $s + $length <= $until; $s += $this->config->step) {
                if ($s >= $from && $s < $to
                    && !self::overlaps($s, $s + $busyLength, $busy)
                    && !self::overlaps($s, $s + $length, $blocks)) {
                    $slots[] = $s;
                }
            }
        }
        return $slots;
    }

    /** Opening hours as instants, for every day that can matter. Two days more, as a service may run past midnight. */
    private function windows(int $from, int $to): array
    {
        $zone = $this->config->zone;
        $last = Time::addDays(Time::date($to, $zone), 2);
        $windows = [];
        for ($d = Time::date($from, $zone); $d <= $last; $d = Time::addDays($d, 1)) {
            foreach ($this->config->hours[(int) gmdate('N', strtotime("$d UTC"))] ?? [] as [$open, $close]) {
                // Both are the same instant if the clocks jump over the whole window. Nothing fits in then.
                $windows[] = [Time::instant($d, $open, $zone), Time::instant($d, $close, $zone)];
            }
        }
        return $windows;
    }

    /** Half-open intervals: one may start in the very second another ends. */
    private static function overlaps(int $a, int $b, array $intervals): bool
    {
        foreach ($intervals as [$c, $d]) {
            if ($a < $d && $c < $b) {
                return true;
            }
        }
        return false;
    }
}
