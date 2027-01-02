<?php
declare(strict_types=1);

// php tests/run.php [part of a test's name]
require __DIR__ . '/../src/load.php';
error_reporting(E_ALL);
set_error_handler(function ($no, $msg, $file, $line) {
    if (error_reporting() & $no) { // not if silenced with @
        throw new ErrorException($msg, 0, $no, $file, $line);
    }
});

$tests = [];
function test(string $name, callable $body): void
{
    $GLOBALS['tests'][$name] = $body;
}
function same(mixed $want, mixed $got, string $what = ''): void
{
    $want === $got || throw new Exception("$what\n    wanted " . json_encode($want, 320) . "\n    got    " . json_encode($got, 320));
}
function has(string $needle, string $in, bool $wanted = true): void
{
    str_contains($in, $needle) === $wanted || throw new Exception(($wanted ? 'missing: ' : 'should not be there: ') . $needle . "\n    in " . substr(strip_tags($in), 0, 900));
}
function at(string $when, string $zone = 'Europe/Berlin'): int
{
    return (new DateTimeImmutable($when, new DateTimeZone($zone)))->getTimestamp();
}
function config(array $change = []): Config
{
    return new Config($change + [
        'name' => 'Test & Co', 'zone' => 'Europe/Berlin', 'url' => '',
        'hours' => ['mon' => ['09:00-12:00', '13:00-15:00'], 'tue' => ['09:00-12:00']],
        'services' => [
            'short' => ['title' => 'Short', 'minutes' => 30],
            'long' => ['title' => 'Long', 'minutes' => 60, 'after' => 30],
        ],
        'step' => 30, 'notice_hours' => 2, 'horizon_days' => 30, 'change_hours' => 1, 'max_per_email' => 2,
    ]);
}
/** Start times as "Mo 09:00"-like text in the shop's zone. */
function starts(Config $c, string $service, string $from, string $to, array $busy = [], array $blocks = []): array
{
    $z = $c->zone->getName();
    return array_map(fn($ts) => Time::clock($ts, $c->zone),
        (new Slots($c))->free($c->services[$service], at($from, $z), at($to, $z), $busy, $blocks));
}

const NOW = '2027-01-04 08:00'; // a Monday

final class Site
{
    public Store $store;
    public App $app;
    public array $session = [];
    public int $now;
    public string $file;

    public function __construct(array $change = [])
    {
        $this->file = tempnam(sys_get_temp_dir(), 'sched');
        $this->store = new Store($this->file);
        $this->store->createTables();
        $this->store->set('password', password_hash('correct horse', PASSWORD_BCRYPT, ['cost' => 4]));
        $this->store->set('feed', str_repeat('f', 32));
        $this->app = new App(config($change), $this->store);
        $this->now = at(NOW);
    }
    public function __destruct()
    {
        array_map(unlink(...), glob("$this->file*"));
    }
    public function get(string $path, array $query = []): Response
    {
        return $this->app->handle(new Request('GET', $path, $query), $this->session, $this->now);
    }
    public function post(string $path, array $form = []): Response
    {
        return $this->app->handle(new Request('POST', $path, [], $form), $this->session, $this->now);
    }
    public function asOwner(string $path, array $form = []): Response
    {
        return $this->post($path, $form + ['csrf' => $this->session['csrf']]);
    }
    public function login(string $password = 'correct horse'): Response
    {
        $this->get('/admin');
        return $this->asOwner('/admin/login', ['password' => $password]);
    }
    public function book(string $when, string $service = 'short', array $form = []): Response
    {
        return $this->post("/book/$service/" . at($when), $form + [
            'name' => 'Eve', 'email' => 'eve@example.org', 'note' => '', 'tz' => 'Europe/Berlin', 'token' => bin2hex(random_bytes(16)),
        ]);
    }
    /** Books and returns the visitor's private address. */
    public function booked(string $when, string $service = 'short', array $form = []): string
    {
        $r = $this->book($when, $service, $form);
        same(303, $r->status, strip_tags($r->body));
        return $r->headers['Location'];
    }
}

// ---- time ----

test('time: a skipped time becomes the moment of the jump, a repeated one the first', function () {
    $i = fn($d, $t, $z) => gmdate('m-d H:i', Time::instant($d, $t, new DateTimeZone($z)));
    same('03-28 01:00', $i('2027-03-28', '02:00', 'Europe/Berlin'));
    same('03-28 01:00', $i('2027-03-28', '02:30', 'Europe/Berlin'));
    same('03-28 01:00', $i('2027-03-28', '03:00', 'Europe/Berlin'));
    same('10-31 00:30', $i('2027-10-31', '02:30', 'Europe/Berlin'));
    same('03-28 22:00', $i('2027-03-28', '24:00', 'Europe/Berlin'));
    same('09-04 04:00', $i('2022-09-04', '00:00', 'America/Santiago'), 'a day without a midnight');
    same('12-30 10:00', $i('2011-12-30', '12:00', 'Pacific/Apia'), 'a whole day skipped');
    same('10-02 15:30', $i('2027-10-03', '02:10', 'Australia/Lord_Howe'), 'half an hour skipped');
});
test('time: a repeated clock time says which one it is', function () {
    $berlin = new DateTimeZone('Europe/Berlin');
    $first = Time::instant('2027-10-31', '02:30', $berlin);
    same('02:30 (UTC+2)', Time::clock($first, $berlin));
    same('02:30 (UTC+1)', Time::clock($first + 3600, $berlin));
    same('03:30', Time::clock($first + 7200, $berlin));
    $howe = new DateTimeZone('Australia/Lord_Howe');
    same('01:45 (UTC+11)', Time::clock(Time::instant('2027-04-04', '01:45', $howe), $howe));
    same('UTC+5:45', Time::offset(0 + at('2027-01-01'), new DateTimeZone('Asia/Kathmandu')));
    same('UTC-10', Time::offset(at('2027-01-01'), new DateTimeZone('Pacific/Honolulu')));
});
test('time: zone names', function () {
    same('Asia/Calcutta', Time::zone('Asia/Calcutta')?->getName(), 'old name');
    same('UTC', Time::zone('UTC')?->getName());
    foreach (['+05:00', 'EST', 'Nowhere/Land', '', null, ['Europe/Berlin'], '../etc/passwd'] as $bad) {
        same(null, Time::zone($bad));
    }
});
test('time: dates', function () {
    same([true, false, false, false, false], array_map(Time::isDate(...), ['2028-02-29', '2027-02-29', "2027-01-01\n", '1999-01-01', null]));
    same('2027-03-01', Time::addDays('2027-02-28', 1));
});

// ---- free times ----

test('slots: opening hours, fit before closing', function () {
    same(['09:00', '09:30', '10:00', '10:30', '11:00', '11:30', '13:00', '13:30', '14:00', '14:30'], starts(config(), 'short', '2027-01-04', '2027-01-05'));
    same(['09:00', '09:30', '10:00', '10:30', '11:00', '13:00', '13:30', '14:00'], starts(config(), 'long', '2027-01-04', '2027-01-05'));
    same([], starts(config(), 'short', '2027-01-06', '2027-01-11'), 'closed days');
});
test('slots: the minutes behind count between appointments, not against closing or time off', function () {
    $b = [[at('2027-01-05 10:30'), at('2027-01-05 11:00')]];
    same(['09:00', '11:00'], starts(config(), 'long', '2027-01-05', '2027-01-06', $b));
    same(['09:00', '09:30', '11:00'], starts(config(), 'long', '2027-01-05', '2027-01-06', [], $b));
});
test('slots: days when the clocks change', function () {
    $c = config(['hours' => ['sun' => ['01:00-04:00']]]);
    same(['01:00', '01:30', '03:00', '03:30'], starts($c, 'short', '2027-03-28', '2027-03-29'));
    same(['01:00', '01:30', '02:00 (UTC+2)', '02:30 (UTC+2)', '02:00 (UTC+1)', '02:30 (UTC+1)', '03:00', '03:30'], starts($c, 'short', '2027-10-31', '2027-11-01'));
    same([], starts(config(['hours' => ['sun' => ['02:00-03:00']]]), 'short', '2027-03-28', '2027-03-29'), 'the whole window is skipped');
});
test('slots: an appointment may run past midnight if it stays open', function () {
    $c = config(['hours' => ['mon' => ['22:00-24:00'], 'tue' => ['00:00-01:00']]]);
    same(['22:00', '22:30', '23:00', '23:30', '00:00'], starts($c, 'long', '2027-01-04', '2027-01-06'));
    same(['22:00', '22:30', '23:00', '23:30'], starts($c, 'long', '2027-01-04', '2027-01-05'), 'even if only the first day is asked for');
});
test('slots: the same answer whether asked for a month or for one second', function () {
    $c = config(['step' => 50, 'hours' => array_fill_keys(['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun'], ['00:00-24:00'])]);
    $slots = new Slots($c);
    $all = $slots->free($c->services['long'], at('2027-03-20'), at('2027-04-04'), [], []);
    same(true, count($all) > 400);
    foreach ($all as $ts) {
        same([$ts], $slots->free($c->services['long'], $ts, $ts + 1, [], []));
    }
});
test('slots: 300 random calendars against a minute-by-minute one', function () {
    mt_srand(7);
    $zones = ['Europe/Berlin', 'America/New_York', 'Australia/Lord_Howe', 'Africa/Cairo'];
    $days = ['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun'];
    for ($n = 0; $n < 300; $n++) {
        $hours = [];
        foreach ($days as $d) {
            $cuts = array_map(fn($k) => $k * 30, (array) array_rand(range(0, 47), 4));
            $hours[$d] = [vsprintf('%02d:%02d-%02d:%02d', [intdiv($cuts[0], 60), $cuts[0] % 60, intdiv($cuts[1], 60), $cuts[1] % 60]),
                vsprintf('%02d:%02d-%02d:%02d', [intdiv($cuts[2], 60), $cuts[2] % 60, intdiv($cuts[3], 60), $cuts[3] % 60])];
        }
        $len = mt_rand(1, 6) * 15;
        $after = mt_rand(0, 2) * 15;
        $c = config(['zone' => $zones[$n % 4], 'hours' => $hours, 'services' => ['x' => ['minutes' => $len, 'after' => $after]], 'step' => 15]);
        $from = at(['2027-03-27', '2027-10-30', '2027-03-13', '2027-11-06', '2027-04-03', '2027-10-02', '2027-04-29', '2027-10-28'][mt_rand(0, 7)], $zones[$n % 4]);
        $to = $from + 2 * 86400;
        $busy = $blocks = [];
        for ($k = 0; $k < 4; $k++) {
            $a = $from + mt_rand(0, 190) * 900;
            $busy[] = [$a, $a + mt_rand(1, 8) * 900];
            $a = $from + mt_rand(0, 190) * 900;
            $blocks[] = [$a, $a + mt_rand(1, 8) * 900];
        }
        // Every quarter of an hour gets: open? taken? off? Then a start is free if all the quarters it needs are.
        $open = $taken = $off = [];
        for ($t = $from; $t < $to + 86400; $t += 900) {
            $wall = Time::format($t, $c->zone, 'H:i');
            foreach ($hours[strtolower(Time::format($t, $c->zone, 'D'))] as $span) {
                [$a, $b] = explode('-', $span);
                $open[$t] = ($open[$t] ?? false) || ($wall >= $a && $wall < $b);
            }
            $taken[$t] = (bool) array_filter($busy, fn($i) => $t >= $i[0] && $t < $i[1]);
            $off[$t] = (bool) array_filter($blocks, fn($i) => $t >= $i[0] && $t < $i[1]);
        }
        $want = [];
        for ($t = $from; $t < $to; $t += 900) {
            $ok = true;
            for ($u = $t; $u < $t + ($len + $after) * 60; $u += 900) {
                $ok = $ok && !$taken[$u] && ($u >= $t + $len * 60 || ($open[$u] && !$off[$u]));
            }
            if ($ok) {
                $want[] = $t;
            }
        }
        $got = (new Slots($c))->free($c->services['x'], $from, $to, $busy, $blocks);
        // An opening or closing time inside a repeated hour means its first pass; the quarter-hour model can't say that. Skip those.
        $unclear = false;
        foreach ([$from, $from + 86400, $from + 2 * 86400] as $d) {
            foreach ($hours[strtolower(Time::format($d + 7200, $c->zone, 'D'))] as $span) {
                foreach (explode('-', $span) as $time) {
                    $i = Time::instant(Time::date($d + 7200, $c->zone), $time, $c->zone);
                    $unclear = $unclear || str_contains(Time::clock($i, $c->zone), 'UTC')
                        || str_contains(Time::clock($i - 1, $c->zone), 'UTC');
                }
            }
        }
        if (!$unclear) {
            same($want, $got, "calendar $n in {$zones[$n % 4]}");
            $GLOBALS['compared'] = ($GLOBALS['compared'] ?? 0) + 1;
        }
    }
    same(true, $GLOBALS['compared'] > 200, 'enough calendars compared');
});
test('config: mistakes are refused', function () {
    foreach ([['zone' => 'Berlin'], ['hours' => ['monday' => []]], ['hours' => ['mon' => ['9-17']]], ['hours' => ['mon' => ['22:00-02:00']]],
        ['hours' => ['mon' => ['09:00-12:00', '11:00-13:00']]], ['services' => []], ['services' => ['A b' => ['minutes' => 5]]],
        ['services' => ['x' => ['minutes' => 0]]], ['services' => ['x' => ['minutes' => '30']]], ['step' => 0]] as $bad) {
        try {
            config($bad);
        } catch (InvalidArgumentException) {
            continue;
        }
        throw new Exception('accepted ' . json_encode($bad));
    }
    new Config(require __DIR__ . '/../config.php');
});

// ---- picking and booking ----

test('pick: a week in the visitor’s own days and times', function () {
    $s = new Site();
    $page = $s->get('/book/short', ['tz' => 'Pacific/Auckland', 'week' => '2027-01-11'])->body;
    has('>21:00<', $page);                                  // 9:00 in Berlin
    has('/book/short/' . at('2027-01-11 13:00') . '?', $page);
    preg_match_all('~<h2>(\w+) <span>([^<]+)</span></h2>(.*?)</section>~s', $page, $m, PREG_SET_ORDER);
    same(['Mon', '11 Jan'], array_slice($m[0], 1, 2));
    same([6, 10, 0], [substr_count($m[0][3], 'class="slot"'), substr_count($m[1][3], 'class="slot"'), substr_count($m[3][3], 'class="slot"')]);
});
test('pick: notice, horizon and the way to the next free day', function () {
    $s = new Site();
    $page = $s->get('/book/short')->body;
    has('>09:30<', $page);                                  // from Tuesday, and not today's: that's within the notice
    has((string) at('2027-01-04 09:30'), $page, false);
    has((string) at('2027-01-04 10:00'), $page);
    has('data-guess', $page);
    $s->now = at('2027-01-05 13:00');
    $page = $s->get('/book/short', ['tz' => 'Europe/Berlin'])->body;
    has('data-guess', $page, false);
    has((string) at('2027-01-11 09:00'), $page);
    $s->store->addBlock(at('2027-01-05'), at('2027-01-19'), '');
    has('Next free day: Tuesday, 19 January', $s->get('/book/short')->body);
    $s->store->addBlock(at('2027-01-05'), at('2028-01-01'), '');
    has('nothing later', $s->get('/book/short')->body);
    same(409, $s->book('2027-02-08 09:00')->status, 'beyond the horizon');
    // Nonsense in the address shows the current week.
    foreach (['week' => ['x'], 'tz' => ['x']] as $k => $v) {
        same(200, $s->get('/book/short', [$k => $v])->status);
    }
    has('2027-02-04', $s->get('/book/short', ['week' => '2099-01-01'])->body);
});
test('book: from the form to the private page', function () {
    $s = new Site();
    $form = $s->get('/book/long/' . at('2027-01-05 09:00'), ['tz' => 'America/New_York']);
    same(200, $form->status);
    has('Tuesday, 5 January 2027, 03:00–04:00', $form->body);
    preg_match('/name="token" value="(\w+)"/', $form->body, $m);
    $link = $s->booked('2027-01-05 09:00', 'long', ['token' => $m[1], 'tz' => 'America/New_York', 'name' => " Éva\n <b> ", 'email' => ' Eve@Example.org ', 'note' => "a\r\nb\0"]);
    same("/a/$m[1]", $link);
    $page = $s->get($link)->body;
    has('03:00–04:00', $page);
    has('At our place that’s Tuesday, 5 January 2027, 09:00–10:00', $page);
    has('Éva &lt;b&gt;', $page);
    $a = $s->store->agenda(0)[0];
    same(['Éva <b>', 'eve@example.org', "a\nb", at('2027-01-05 10:30')], [$a['name'], $a['email'], $a['note'], $a['busy_end']]);
    same(false, str_contains(file_get_contents($s->file) . file_get_contents("$s->file-wal"), $m[1]), 'the link is not stored');
});
test('book: what isn’t offered can’t be booked', function () {
    $s = new Site();
    foreach (['2027-01-05 09:10', '2027-01-06 09:00', '2027-01-04 09:30', '2026-12-29 09:00', '2027-01-05 11:45', '2027-06-01 09:00'] as $when) {
        same(409, $s->book($when)->status, $when);
    }
    same(409, $s->post('/book/short/99999999999')->status);
    same(404, $s->book('2027-01-05 09:00', 'nope')->status);
    same([], $s->store->agenda(0));
});
test('book: taken times, back to back, cancelled ones', function () {
    $s = new Site();
    $link = $s->booked('2027-01-05 09:30', 'long');         // until 10:30, kept free until 11:00
    foreach (['09:30', '10:00', '10:30'] as $t) {
        same(409, $s->book("2027-01-05 $t", form: ['email' => 'b@example.org'])->status, $t);
    }
    $s->booked('2027-01-05 09:00', form: ['email' => 'b@example.org']);
    $s->booked('2027-01-05 11:00', form: ['email' => 'b@example.org']);
    $s->post("$link/cancel");
    has('Cancelled', $s->get($link)->body);
    same(409, $s->get('/book/long/' . at('2027-01-05 10:30'))->status, 'the next one starts too soon: say so before the form');
    $s->booked('2027-01-05 10:00', form: ['email' => 'c@example.org']);
});
test('book: sent twice is booked once', function () {
    $s = new Site();
    $form = ['token' => str_repeat('a', 32)];
    $link = $s->booked('2027-01-05 09:00', 'short', $form);
    same($link, $s->booked('2027-01-05 09:00', 'short', $form));
    same(1, count($s->store->agenda(0)));
    // The same form with another time or person is a new appointment with a link of its own.
    same(true, $link !== $s->booked('2027-01-05 10:00', 'short', $form));
    same(409, $s->book('2027-01-05 09:00', 'short', $form + ['email' => 'x@example.org'])->status);
    $s->post("$link/cancel");
    same(true, $link !== $s->booked('2027-01-05 09:00', 'short', $form), 'after cancelling');
});
test('book: bad input comes back with what was typed', function () {
    $s = new Site();
    $r = $s->book('2027-01-05 09:00', 'short', ['name' => '  ', 'email' => 'a"><script>', 'note' => str_repeat('é', 1001)]);
    same(422, $r->status);
    has('enter your name', $r->body);
    has('look like an email', $r->body);
    has('under 1,000', $r->body);
    has('&quot;&gt;&lt;script&gt;', $r->body);
    same(422, $s->book('2027-01-05 09:00', 'short', ['name' => "\xff"])->status);
    same(422, $s->book('2027-01-05 09:00', 'short', ['name' => str_repeat('é', 101)])->status);
    $s->booked('2027-01-05 09:00', 'short', ['name' => str_repeat('é', 100), 'note' => str_repeat('é', 1000)]);
});
test('book: upcoming appointments per address are limited', function () {
    $s = new Site();
    $s->booked('2027-01-05 09:00');
    $link = $s->booked('2027-01-05 09:30');
    same(422, $s->book('2027-01-05 10:00', 'short', ['email' => 'EVE@example.org'])->status);
    $s->post("$link/cancel");
    $s->booked('2027-01-05 10:00');
    $s->now = at('2027-01-05 20:00');                       // those are over now
    $s->booked('2027-01-11 10:00');
});
test('store: the database itself refuses an overlap', function () {
    $s = new Site();
    $who = ['name' => 'n', 'email' => 'e', 'note' => '', 'zone' => 'UTC'];
    $try = function (string $when, int $minutes, int $after) use ($s, $who): bool {
        try {
            $s->store->book(bin2hex(random_bytes(16)), 'x', ['title' => 't', 'minutes' => $minutes, 'after' => $after], at($when), $who, 0, 99);
            return true;
        } catch (SlotTaken) {
            return false;
        }
    };
    same(true, $try('2027-01-04 10:00', 60, 15));
    same([false, false, false, true, true], [$try('2027-01-04 11:00', 30, 0), $try('2027-01-04 09:30', 30, 15), $try('2027-01-04 10:20', 5, 0),
        $try('2027-01-04 11:15', 30, 0), $try('2027-01-04 09:00', 60, 0)]);
    $s->store->addBlock(at('2027-01-04 14:00'), at('2027-01-04 15:00'), '');
    same([false, true, true], [$try('2027-01-04 13:30', 31, 0), $try('2027-01-04 13:30', 30, 30), $try('2027-01-04 15:00', 30, 0)]);
    $id = $s->store->agenda(0)[0]['id'];
    foreach (['2027-01-04 10:30', '2027-01-04 14:00'] as $when) {
        try {
            $s->store->move($id, ['title' => 't', 'minutes' => 10, 'after' => 0], at($when), 'UTC', 0);
            throw new Exception("moved to $when");
        } catch (SlotTaken) {
        }
    }
});
test('store: 12 processes want the same hour', function () {
    for ($round = 0; $round < 5; $round++) {
        $s = new Site(['max_per_email' => 99]);
        $go = microtime(true) + 0.15;
        $pids = [];
        for ($i = 0; $i < 12; $i++) {
            if (!($pid = pcntl_fork())) {
                $store = new Store($s->file);
                @time_sleep_until($go);
                try {
                    // Different starts that all overlap, so a plain UNIQUE on the start wouldn't help.
                    $store->book(bin2hex(random_bytes(16)), 'x', ['title' => 't', 'minutes' => 60, 'after' => 0], at('2027-01-04 10:00') + $i * 60,
                        ['name' => 'n', 'email' => 'e', 'note' => '', 'zone' => 'UTC'], 0, 99);
                    $code = 0;
                } catch (SlotTaken) {
                    $code = 1;
                } catch (Throwable $e) {
                    fwrite(STDERR, $e->getMessage() . "\n");
                    $code = 2;
                }
                posix_kill(getmypid(), [SIGUSR1, SIGUSR2, SIGTERM][$code]); // leave without running the parent's destructors
            }
            $pids[] = $pid;
        }
        $ends = [SIGUSR1 => 0, SIGUSR2 => 0, SIGTERM => 0];
        foreach ($pids as $pid) {
            pcntl_waitpid($pid, $status);
            $ends[pcntl_wtermsig($status)]++;
        }
        same([1, 11, 0], array_values($ends));
    }
});

// ---- moving and cancelling ----

test('move: to a new time, also one that overlaps the old', function () {
    $s = new Site();
    $link = $s->booked('2027-01-05 09:00', 'long');
    $page = $s->get("$link/move", ['week' => '2027-01-04'])->body;
    has('value="' . at('2027-01-05 09:30') . '"', $page);
    has('so far: Tuesday, 5 January 2027, 09:00–10:00', $page);
    same($link, $s->post("$link/move", ['start' => (string) at('2027-01-05 09:30'), 'tz' => 'Europe/London'])->headers['Location']);
    $a = $s->store->agenda(0)[0];
    same([at('2027-01-05 09:30'), at('2027-01-05 10:30'), at('2027-01-05 11:00'), 1, 'Europe/London'], [$a['start'], $a['end'], $a['busy_end'], $a['sequence'], $a['zone']]);
    $s->booked('2027-01-05 09:00');
    $s->post("$link/move", ['start' => (string) $a['start']]);
    same(1, $s->store->agenda(0)[1]['sequence'], 'the same time again is no change');
    foreach ([(string) at('2027-01-05 09:00'), (string) at('2027-01-06 09:00'), '', 'x', '-5'] as $bad) {
        same(409, $s->post("$link/move", ['start' => $bad])->status, $bad);
    }
    same(at('2027-01-05 09:30'), $s->store->agenda(0)[1]['start'], 'the old time still stands');
});
test('move and cancel: not at the last minute, and not twice', function () {
    $s = new Site();
    $link = $s->booked('2027-01-05 09:00');
    $s->now = at('2027-01-05 08:00');
    has('/cancel', $s->get($link)->body);
    $s->now++;
    has('/cancel', $s->get($link)->body, false);
    has('too close', $s->get($link)->body);
    $s->post("$link/cancel");
    same(303, $s->post("$link/move", ['start' => (string) at('2027-01-11 09:00')])->status);
    same([0, at('2027-01-05 09:00')], [$s->store->agenda(0)[0]['cancelled'], $s->store->agenda(0)[0]['start']]);
    $s->now = at('2027-01-05 09:30');
    has('is over', $s->get($link)->body);
    $s->now = at(NOW);
    same(303, $s->get("$link/cancel")->status);
    same(1, count($s->store->agenda(0)), 'following a link cancels nothing');
    $s->post("$link/cancel");
    $s->post("$link/cancel");
    same([], $s->store->agenda(0));
    same(1, $s->store->agenda(0, true)[0]['sequence']);
    same(303, $s->post("$link/move", ['start' => (string) at('2027-01-11 09:00')])->status);
    same([], $s->store->agenda(0));
    same(404, $s->get('/a/' . str_repeat('0', 32))->status);
});
test('move: a service that’s no longer offered can only be cancelled', function () {
    $s = new Site();
    $link = $s->booked('2027-01-05 09:00');
    $s->app = new App(config(['services' => ['other' => ['minutes' => 5]]]), $s->store);
    $page = $s->get($link)->body;
    has('/move', $page, false);
    has('/cancel', $page);
    same(303, $s->get("$link/move")->status);
});

// ---- calendar files ----

test('ics: a line of 75 bytes stays, one of 76 is folded', function () {
    foreach ([75 => 0, 76 => 1] as $length => $folds) {
        same($folds, substr_count(Ics::calendar(str_repeat('x', $length - strlen('X-WR-CALNAME:')), []), "\r\n "));
    }
});
test('view: an appointment past midnight names both days', function () {
    $z = new DateTimeZone('Europe/Berlin');
    same('Monday, 4 January 2027, 23:30–Tue 5 Jan, 00:30', span(at('2027-01-04 23:30'), at('2027-01-05 00:30'), $z));
});

test('ics: escaping, folding, line ends', function () {
    $note = "one, two; three\\\r\nEND:VEVENT " . str_repeat('ä€😀', 40);
    $ics = Ics::calendar('N', [['uid' => 'u', 'start' => 0, 'end' => 60, 'changed' => 0, 'sequence' => 3, 'cancelled' => 1,
        'summary' => 'S', 'description' => $note, 'url' => '']]);
    $lines = explode("\r\n", $ics);
    same('', array_pop($lines));
    foreach ($lines as $l) {
        same([true, true, false], [strlen($l) <= 75, mb_check_encoding($l, 'UTF-8'), str_contains($l, "\n")], $l);
    }
    same(1, count(array_keys($lines, 'END:VEVENT')));
    $whole = str_replace("\r\n ", '', $ics);
    has('DESCRIPTION:one\, two\; three\\\\\\nEND:VEVENT ' . str_repeat('ä€😀', 40) . "\r\n", $whole);
    has("DTSTART:19700101T000000Z\r\nDTEND:19700101T000100Z\r\nSEQUENCE:3\r\nSTATUS:CANCELLED\r\n", $whole);
});
test('ics: the visitor’s event and the owner’s feed', function () {
    $s = new Site(['url' => 'https://x.example/']);
    $link = $s->booked('2027-01-05 09:00', 'short', ['note' => 'Hi']);
    $ics = $s->get("$link/event.ics");
    same('text/calendar; charset=utf-8', $ics->headers['Content-Type']);
    has('DTSTART:20270105T080000Z', $ics->body);
    has("URL:https://x.example$link", str_replace("\r\n ", '', $ics->body));
    $s->post("$link/cancel");
    $feed = $s->get('/feed/' . str_repeat('f', 32) . '.ics');
    foreach (['SUMMARY:Short: Eve', 'eve@example.org\nHi', 'STATUS:CANCELLED', 'SEQUENCE:1'] as $part) {
        has($part, $feed->body);
    }
    preg_match('/UID:\S+/', $ics->body, $m);
    has($m[0], $feed->body);
    has(substr($link, 3), $feed->body, false);
    same(404, $s->get('/feed/' . str_repeat('e', 32) . '.ics')->status);
});

// ---- the owner ----

test('admin: login, wrong password, form secret, new password', function () {
    $s = new Site();
    $s->booked('2027-01-05 09:00');
    has('Eve', $s->get('/admin')->body, false);
    same(403, $s->login('wrong')->status);
    same(403, $s->post('/admin/login', ['password' => 'correct horse'])->status, 'no form secret');
    $before = $s->session['csrf'];
    $r = $s->login();
    same([303, true], [$r->status, $r->newSession]);
    same(false, $before === $s->session['csrf']);
    has('Eve', $s->get('/admin')->body);
    same(403, $s->post('/admin/cancel', ['id' => '1', 'csrf' => 'x'])->status);
    same(1, count($s->store->agenda(0)));
    $s->asOwner('/admin/cancel', ['id' => '1']);
    $s->asOwner('/admin/cancel', ['id' => '1']);
    same([1], array_column($s->store->agenda(0, true), 'sequence'), 'cancelling twice changes nothing');
    same([], $s->store->agenda(0));
    $s->store->set('password', password_hash('another one', PASSWORD_BCRYPT, ['cost' => 4]));
    has('Log in', $s->get('/admin')->body);
});
test('admin: nothing works without the login', function () {
    $s = new Site();
    $s->booked('2027-01-05 09:00');
    $s->get('/admin');
    foreach (['/admin/cancel' => ['id' => '1'], '/admin/block' => ['from' => '2027-01-05']] as $path => $form) {
        $s->asOwner($path, $form);
    }
    same([1, 0], [count($s->store->agenda(0)), count($s->store->blocks(0))]);
});
test('admin: ten guesses a minute', function () {
    $s = new Site();
    for ($i = 0; $i < 10; $i++) {
        has('Wrong password', $s->login('wrong')->body);
    }
    has('Too many', $s->login()->body);
    $s->now += 60;
    same(303, $s->login()->status);
    $s->asOwner('/admin/logout');
    has('Log in', $s->get('/admin')->body);
});
test('admin: time off', function () {
    $s = new Site();
    $s->booked('2027-01-05 09:00', 'short', ['name' => '<i>']);
    $s->login();
    has('&lt;i&gt;', $s->get('/admin')->body);
    has('<i>', $s->get('/admin')->body, false);
    has('Falls into', $s->get('/admin')->body, false);
    same(303, $s->asOwner('/admin/block', ['from' => '2027-01-05', 'reason' => 'Dentist'])->status);
    same([at('2027-01-05'), at('2027-01-06')], array_slice(array_values($s->store->blocks(0)[0]), 1, 2));
    has('Falls into', $s->get('/admin')->body);
    has('Dentist', $s->get('/admin')->body);
    same(409, $s->book('2027-01-05 10:00')->status);
    $s->asOwner('/admin/unblock', ['id' => '1']);
    $s->asOwner('/admin/block', ['from' => '2027-01-11', 'from_time' => '10:00', 'until' => '2027-01-12', 'until_time' => '09:30']);
    same([at('2027-01-11 10:00'), at('2027-01-12 09:30')], array_slice(array_values($s->store->blocks(0)[0]), 1, 2));
    foreach ([['from' => ''], ['from' => '2027-02-30'], ['from' => '2027-01-12', 'until' => '2027-01-11'], ['from' => '2027-01-12', 'from_time' => '25:00']] as $bad) {
        same(422, $s->asOwner('/admin/block', $bad)->status);
    }
    same(1, count($s->store->blocks(0)));
});
test('pages: headers, unknown addresses, other methods', function () {
    $s = new Site();
    $r = $s->get('/');
    has("default-src 'none'", $r->headers['Content-Security-Policy']);
    same(['no-referrer', 'no-store'], [$r->headers['Referrer-Policy'], $r->headers['Cache-Control']]);
    has('Test &amp; Co', $r->body);
    foreach (['/x', '/book', '/book/nope', '/a/123', "/book/short\n", '/adminx'] as $p) {
        same(404, $s->get($p)->status, $p);
    }
    same(405, $s->app->handle(new Request('DELETE', '/'), $s->session, 0)->status);
});

// ---- the real thing ----

test('server: setup, login cookie, and 20 browsers racing for one time', function () {
    $dir = sys_get_temp_dir() . '/sched-' . bin2hex(random_bytes(4));
    mkdir($dir);
    $root = dirname(__DIR__);
    $sock = stream_socket_server('tcp://127.0.0.1:0');
    $port = (int) substr(strrchr(stream_socket_get_name($sock, false), ':'), 1);
    fclose($sock);
    $env = ['SCHEDULER_DB' => "$dir/db", 'PHP_CLI_SERVER_WORKERS' => '6', 'PATH' => getenv('PATH')];
    $run = function (array $cmd) use ($env, $root): array {
        $p = proc_open($cmd, [1 => ['pipe', 'w'], 2 => ['redirect', 1]], $pipes, $root, $env);
        return [stream_get_contents($pipes[1]), proc_close($p)];
    };
    same(1, $run([PHP_BINARY, 'bin/setup.php', 'short'])[1]);
    same(0, $run([PHP_BINARY, 'bin/setup.php', 'a long password'])[1]);
    same(0600, fileperms("$dir/db") & 0777);
    if (!($pid = pcntl_fork())) {
        posix_setsid(); // a process group of its own, so that the server and its workers can be stopped together
        fclose(STDOUT);
        fclose(STDERR);
        $keep = [fopen('/dev/null', 'w'), fopen("$dir/log", 'w')]; // these take over the two free numbers
        chdir($root);
        pcntl_exec(PHP_BINARY, ['-S', "127.0.0.1:$port", '-t', 'public', 'public/index.php'], $env);
        posix_kill(getmypid(), SIGKILL);
    }
    $curl = function (string $path, ?array $post = null, string $jar = '') use ($port): CurlHandle {
        $c = curl_init("http://127.0.0.1:$port$path");
        curl_setopt_array($c, [CURLOPT_RETURNTRANSFER => true, CURLOPT_HEADER => true, CURLOPT_PROXY => '', CURLOPT_TIMEOUT => 20]);
        if ($post !== null) {
            curl_setopt($c, CURLOPT_POSTFIELDS, http_build_query($post));
        }
        if ($jar !== '') {
            curl_setopt_array($c, [CURLOPT_COOKIEFILE => $jar, CURLOPT_COOKIEJAR => $jar]);
        }
        return $c;
    };
    try {
        for ($i = 0; $i < 100 && !@fsockopen('127.0.0.1', $port); $i++) {
            usleep(50_000);
        }
        $page = curl_exec($curl('/book/repair'));
        has('Set-Cookie', $page, false);
        has('X-Powered-By', $page, false);
        if (!preg_match('~/book/repair/(\d+)~', $page, $m)) {
            throw new Exception('no free time: ' . strip_tags($page));
        }
        has('--soft', curl_exec($curl('/style.css')));
        has("Development Server", file_get_contents("$dir/log"));
        $multi = curl_multi_init();
        $all = [];
        for ($i = 0; $i < 20; $i++) {
            curl_multi_add_handle($multi, $all[] = $curl("/book/repair/$m[1]", ['name' => "N$i", 'email' => "n$i@example.org", 'token' => bin2hex(random_bytes(16))]));
        }
        do {
            curl_multi_exec($multi, $running);
            curl_multi_select($multi);
        } while ($running);
        $codes = array_count_values(array_map(fn($c) => curl_getinfo($c, CURLINFO_RESPONSE_CODE), $all));
        same([1, 19], [$codes[303] ?? 0, $codes[409] ?? 0], json_encode($codes));

        $jar = "$dir/jar";
        $login = curl_exec($curl('/admin', null, $jar));
        has('HttpOnly; SameSite=Lax', $login);
        preg_match('/name="csrf" value="(\w+)"/', $login, $m);
        $in = curl_exec($curl('/admin/login', ['csrf' => $m[1], 'password' => 'a long password'], $jar));
        has('303', $in);
        has('Set-Cookie: scheduler=', $in);
        $agenda = curl_exec($curl('/admin', null, $jar));
        same(1, preg_match_all('/n\d+@example\.org</', $agenda));
        preg_match('~/feed/\w+\.ics~', $agenda, $m);
        has('BEGIN:VEVENT', curl_exec($curl($m[0])));
        has('PHP', preg_replace('~^.*(Development Server|Accepted|Closing|\[\d+\]: |workers).*$~m', '', file_get_contents("$dir/log")), false);
    } finally {
        while (!posix_kill(-$pid, SIGTERM) && posix_kill($pid, 0)) { // it may not have its own group yet
            usleep(10_000);
        }
        pcntl_waitpid($pid, $status);
        array_map(unlink(...), glob("$dir/*"));
        rmdir($dir);
    }
});

$failed = $ran = 0;
foreach ($tests as $name => $body) {
    if (isset($argv[1]) && !str_contains($name, $argv[1])) {
        continue;
    }
    $ran++;
    try {
        $body();
        echo "ok    $name\n";
    } catch (Throwable $e) {
        $failed++;
        $line = $e->getLine();
        foreach ($e->getTrace() as $t) {
            if (($t['file'] ?? '') === __FILE__) {
                $line = $t['line'];
                break;
            }
        }
        echo "FAIL  $name (line $line)\n  ", get_class($e), ': ', $e->getMessage(), "\n";
    }
}
echo "\n$ran tests, $failed failed\n";
exit($failed || !$ran ? 1 : 0);
