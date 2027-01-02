<?php
declare(strict_types=1);

/** config.php, checked once at the start so a typo is an error message and not a strange calendar. */
final class Config
{
    private const DAYS = ['mon' => 1, 'tue' => 2, 'wed' => 3, 'thu' => 4, 'fri' => 5, 'sat' => 6, 'sun' => 7];

    public readonly string $name;
    public readonly string $url;
    public readonly DateTimeZone $zone;
    /** @var array<int, list<array{string, string}>> weekday 1–7 => opening and closing times */
    public readonly array $hours;
    /** @var array<string, array{title: string, minutes: int, after: int, about: string}> */
    public readonly array $services;
    public readonly int $step;
    public readonly int $notice;
    public readonly int $horizon;
    public readonly int $change;
    public readonly int $maxPerEmail;

    public function __construct(array $c)
    {
        $this->name = (string) ($c['name'] ?? 'Appointments');
        $this->url = rtrim((string) ($c['url'] ?? ''), '/');
        $this->zone = Time::zone($c['zone'] ?? null) ?? self::fail("'zone' must be a name like Europe/Berlin");

        $hours = [];
        foreach ($c['hours'] ?? [] as $day => $spans) {
            $n = self::DAYS[$day] ?? self::fail("unknown day '$day' in 'hours'");
            $last = '';
            foreach ($spans as $span) {
                $t = '(?:[01]\d|2[0-3]):[0-5]\d';
                if (!preg_match("/^($t)-($t|24:00)$/D", $span, $m) || $m[1] >= $m[2]) {
                    self::fail("'$span' on $day should look like 09:00-17:00 (past midnight: 22:00-24:00, then 00:00-02:00 the next day)");
                }
                if ($m[1] < $last) {
                    self::fail("'$span' on $day overlaps the one before or is out of order");
                }
                $last = $m[2];
                $hours[$n][] = [$m[1], $m[2]];
            }
        }
        $this->hours = $hours;

        $services = [];
        foreach ($c['services'] ?? [] as $id => $s) {
            if (!preg_match('/^[a-z0-9-]+$/D', (string) $id)) {
                self::fail("service name '$id' may only use a-z, 0-9 and -");
            }
            $services[$id] = [
                'title' => (string) ($s['title'] ?? $id),
                'minutes' => self::int($s, 'minutes', 1, 1440),
                'after' => self::int($s + ['after' => 0], 'after', 0, 1440),
                'about' => (string) ($s['about'] ?? ''),
            ];
        }
        $this->services = $services ?: self::fail("'services' is empty");

        $this->step = self::int($c, 'step', 5, 1440) * 60;
        $this->notice = self::int($c, 'notice_hours', 0, 8760) * 3600;
        $this->horizon = self::int($c, 'horizon_days', 1, 730) * 86400;
        $this->change = self::int($c, 'change_hours', 0, 8760) * 3600;
        $this->maxPerEmail = self::int($c, 'max_per_email', 1, 1000);
    }

    private static function int(array $from, string $key, int $min, int $max): int
    {
        $v = $from[$key] ?? null;
        return is_int($v) && $v >= $min && $v <= $max ? $v : self::fail("'$key' must be a whole number from $min to $max");
    }

    private static function fail(string $why): never
    {
        throw new InvalidArgumentException("config.php: $why");
    }
}
