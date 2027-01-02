<?php
declare(strict_types=1);

/** Every page, as handle(Request, &$session, $now): Response. */
final class App
{
    private const DAY = 86400;

    private readonly Slots $slots;
    private int $now = 0;

    public function __construct(private readonly Config $config, private readonly Store $store)
    {
        $this->slots = new Slots($config);
    }

    public function handle(Request $r, array &$session, int $now): Response
    {
        $this->now = $now;
        $response = $this->route($r, $session);
        $response->headers += [
            'Content-Security-Policy' => "default-src 'none'; style-src 'self'; script-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
            'X-Content-Type-Options' => 'nosniff',
            'Referrer-Policy' => 'no-referrer', // the visitor's link is a secret
            'Cache-Control' => 'no-store',
        ];
        return $response;
    }

    private function route(Request $r, array &$session): Response
    {
        $get = $r->method === 'GET' || $r->method === 'HEAD';
        if (!$get && $r->method !== 'POST') {
            return $this->message('That’s not possible here', '', 405);
        }
        $path = $r->path;
        if ($path === '/' && $get) {
            return $this->page('home', $this->config->name, []);
        }
        if (preg_match('~^/book/([a-z0-9-]+)$~D', $path, $m) && $get && isset($this->config->services[$m[1]])) {
            return $this->pick($r, $m[1], null, '');
        }
        if (preg_match('~^/book/([a-z0-9-]+)/(\d{1,11})$~D', $path, $m) && isset($this->config->services[$m[1]])) {
            return $this->book($r, $m[1], (int) $m[2], $get);
        }
        if (preg_match('~^/a/([0-9a-f]{32})(/event\.ics|/move|/cancel|)$~D', $path, $m) && ($a = $this->store->byToken($m[1]))) {
            return $this->manage($r, $a, "/a/$m[1]", $m[2], $get);
        }
        if (preg_match('~^/feed/([0-9a-f]{32})\.ics$~D', $path, $m) && $get
            && hash_equals((string) $this->store->setting('feed'), $m[1])) {
            return $this->feed();
        }
        if ($path === '/admin' || str_starts_with($path, '/admin/')) {
            return $this->admin($r, $session, substr($path, 6), $get);
        }
        return $this->message('Page not found', 'The link may be incomplete.', 404);
    }

    // ---- choosing a time ----

    private function free(array $service, int $from, int $to, int $exceptId = 0): array
    {
        $from = max($from, $this->now + $this->config->notice);
        $to = min($to, $this->now + $this->config->horizon);
        if ($from >= $to) {
            return [];
        }
        $reach = $to + 2 * self::DAY; // the last slot can run this far past $to (length and 'after' are at most a day each)
        return $this->slots->free($service, $from, $to,
            $this->store->busy($from, $reach, $exceptId), $this->store->blocked($from, $reach));
    }

    private function isFree(array $service, int $start, int $exceptId = 0): bool
    {
        return in_array($start, $this->free($service, $start, $start + 1, $exceptId), true);
    }

    /** The week of free times, for a new appointment or, with $moving, for an existing one. */
    private function pick(Request $r, string $id, ?array $moving, string $base, string $error = '', int $status = 200): Response
    {
        $service = $this->config->services[$id];
        $except = $moving['id'] ?? 0;
        $zone = Time::zone($r->query('tz')) ?? Time::zone($moving['zone'] ?? null) ?? $this->config->zone;
        $today = Time::date($this->now, $zone);
        $last = Time::date($this->now + $this->config->horizon, $zone);
        $week = $r->query('week');
        $week = Time::isDate($week) ? min(max($week, $today), $last) : $today;

        $days = [];
        for ($i = 0; $i < 7; $i++) {
            $days[Time::addDays($week, $i)] = [];
        }
        $end = Time::instant(Time::addDays($week, 7), '00:00', $zone);
        foreach ($this->free($service, Time::instant($week, '00:00', $zone), $end, $except) as $ts) {
            $days[Time::date($ts, $zone)][] = $ts;
        }
        $next = null;
        if (!array_filter($days)) {
            $later = $this->free($service, $end, PHP_INT_MAX, $except);
            $next = $later ? Time::date($later[0], $zone) : null;
        }
        return $this->page('pick', $moving ? 'Pick a new time' : $service['title'], [
            'service' => $service, 'zone' => $zone, 'days' => $days, 'next' => $next, 'moving' => $moving, 'error' => $error,
            'base' => $moving ? $base : "/book/$id", 'guess' => !$moving && $r->query('tz') === '',
            'week' => $week,
            'before' => $week > $today ? max($today, Time::addDays($week, -7)) : null,
            'after' => Time::addDays($week, 7) <= $last ? Time::addDays($week, 7) : null,
        ], $status);
    }

    // ---- booking ----

    private function book(Request $r, string $id, int $start, bool $get): Response
    {
        $service = $this->config->services[$id];
        $zone = Time::zone($get ? $r->query('tz') : $r->post('tz')) ?? $this->config->zone;
        $who = ['name' => '', 'email' => '', 'note' => ''];
        $errors = [];
        $token = bin2hex(random_bytes(16));

        if (!$get) {
            $who = [
                'name' => trim(preg_replace('/[\p{C}\s]+/u', ' ', $r->post('name'))),
                'email' => strtolower(trim($r->post('email'))),
                'note' => trim(preg_replace('/[^\P{C}\n]/u', '', str_replace("\r\n", "\n", $r->post('note')))),
            ];
            // The form carries its own secret. Sent twice by a double click, it leads to the one appointment.
            if (preg_match('/^[0-9a-f]{32}$/D', $r->post('token'))) {
                $a = $this->store->byToken($r->post('token'));
                if ($a && !$a['cancelled'] && $a['start'] === $start && $a['service'] === $id && $a['email'] === $who['email']) {
                    return Response::redirect("/a/{$r->post('token')}");
                }
                $token = $a ? $token : $r->post('token');
            }
        }
        if (!$this->isFree($service, $start)) {
            return $this->taken($id, $start, $zone);
        }
        if (!$get) {
            if ($who['name'] === '' || mb_strlen($who['name']) > 100) {
                $errors['name'] = 'Please enter your name (at most 100 characters).';
            }
            if (!filter_var($who['email'], FILTER_VALIDATE_EMAIL)) {
                $errors['email'] = 'That doesn’t look like an email address.';
            }
            if (mb_strlen($who['note']) > 1000) {
                $errors['note'] = 'Please keep this under 1,000 characters.';
            }
            if (!$errors) {
                try {
                    $this->store->book($token, $id, $service, $start, $who + ['zone' => $zone->getName()], $this->now, $this->config->maxPerEmail);
                    return Response::redirect("/a/$token");
                } catch (SlotTaken) {
                    return $this->taken($id, $start, $zone);
                } catch (TooMany) {
                    $errors['email'] = 'This address already has the most upcoming appointments allowed. Please cancel one first.';
                }
            }
        }
        return $this->page('form', 'Your details', [
            'id' => $id, 'service' => $service, 'start' => $start, 'zone' => $zone, 'who' => $who, 'errors' => $errors, 'token' => $token,
        ], $errors ? 422 : 200);
    }

    /** Somebody was faster, or the page was open for too long: show what's left that week. */
    private function taken(string $id, int $start, DateTimeZone $zone): Response
    {
        $r = new Request('GET', "/book/$id", ['tz' => $zone->getName(), 'week' => Time::date($start, $zone)]);
        return $this->pick($r, $id, null, '', 'Sorry, that time is no longer free. Please pick another one.', 409);
    }

    // ---- the visitor's own appointment ----

    private function manage(Request $r, array $a, string $base, string $action, bool $get): Response
    {
        $changeable = !$a['cancelled'] && $this->now <= $a['start'] - $this->config->change;
        $service = $this->config->services[$a['service']] ?? null;
        if ($action === '/event.ics' && $get) {
            return Response::calendar(Ics::calendar($this->config->name, [[
                'summary' => "{$a['title']} – {$this->config->name}", 'description' => '',
                'url' => $this->config->url === '' ? '' : $this->config->url . $base,
            ] + $a]));
        }
        if ($action === '/cancel' && !$get) {
            if ($changeable) {
                $this->store->cancel($a['id'], $this->now);
            }
            return Response::redirect($base);
        }
        if ($action === '/move' && $changeable && $service) {
            if ($get) {
                return $this->pick($r, $a['service'], $a, "$base/move");
            }
            $start = ctype_digit($r->post('start')) ? (int) $r->post('start') : 0;
            $zone = Time::zone($r->post('tz')) ?? $this->config->zone;
            if ($start === $a['start']) {
                return Response::redirect($base);
            }
            try {
                if ($this->isFree($service, $start, $a['id'])) {
                    $this->store->move($a['id'], $service, $start, $zone->getName(), $this->now);
                    return Response::redirect($base);
                }
            } catch (SlotTaken) {
            }
            $again = new Request('GET', "$base/move", ['tz' => $zone->getName(), 'week' => Time::date($start, $zone)]);
            return $this->pick($again, $a['service'], $a, "$base/move",
                'Sorry, that time is no longer free. Your old time still stands.', 409);
        }
        if ($action !== '') {
            return Response::redirect($base); // too late to move, or already cancelled: the page says so
        }
        return $this->page('manage', $a['cancelled'] ? 'Cancelled' : 'Your appointment', [
            'a' => $a, 'base' => $base, 'zone' => Time::zone($a['zone']) ?? $this->config->zone,
            'changeable' => $changeable, 'movable' => $changeable && $service, 'past' => $a['end'] <= $this->now,
        ]);
    }

    // ---- the owner ----

    private function feed(): Response
    {
        $events = [];
        foreach ($this->store->agenda($this->now - 30 * self::DAY, true) as $a) {
            $events[] = ['summary' => "{$a['title']}: {$a['name']}",
                'description' => trim("{$a['email']}\n{$a['note']}"), 'url' => ''] + $a;
        }
        return Response::calendar(Ics::calendar($this->config->name, $events));
    }

    private function admin(Request $r, array &$session, string $action, bool $get): Response
    {
        $session['csrf'] ??= bin2hex(random_bytes(16));
        if (!$get && !hash_equals($session['csrf'], $r->post('csrf'))) {
            return $this->message('Please try again', 'The form had expired. Go back, reload the page and send it once more.', 403);
        }
        // Logged in means: with the password that is valid now. Changing it ends old sessions.
        $hash = (string) $this->store->setting('password');
        if ($hash === '' || ($session['admin'] ?? null) !== hash('sha256', $hash)) {
            $error = '';
            if ($action === '/login' && !$get) {
                if (!$this->store->loginAllowed($this->now)) {
                    $error = 'Too many attempts. Please wait a minute.';
                } elseif ($hash !== '' && password_verify($r->post('password'), $hash)) {
                    $session = ['admin' => hash('sha256', $hash), 'csrf' => bin2hex(random_bytes(16))];
                    return Response::redirect('/admin', true);
                } else {
                    $error = 'Wrong password.';
                }
            }
            return $this->page('login', 'Log in', ['error' => $error, 'csrf' => $session['csrf']], $error ? 403 : 200);
        }

        $error = '';
        if (!$get) {
            $id = (int) $r->post('id');
            switch ($action) {
                case '/logout':
                    $session = [];
                    return Response::redirect('/', true);
                case '/cancel':
                    $this->store->cancel($id, $this->now);
                    return Response::redirect('/admin');
                case '/unblock':
                    $this->store->removeBlock($id);
                    return Response::redirect('/admin');
                case '/block':
                    $error = $this->block($r);
                    if ($error === '') {
                        return Response::redirect('/admin');
                    }
            }
        }
        if ($get && $action !== '') {
            return Response::redirect('/admin');
        }
        $agenda = [];
        $blocks = $this->store->blocks($this->now);
        foreach ($this->store->agenda($this->now) as $a) {
            $a['clash'] = (bool) array_filter($blocks, fn($b) => $b['start'] < $a['end'] && $b['end'] > $a['start']);
            $agenda[Time::date($a['start'], $this->config->zone)][] = $a;
        }
        return $this->page('admin', 'Agenda', [
            'agenda' => $agenda, 'blocks' => $blocks, 'zone' => $this->config->zone, 'csrf' => $session['csrf'],
            'feed' => '/feed/' . $this->store->setting('feed') . '.ics', 'error' => $error, 'today' => Time::date($this->now, $this->config->zone),
        ], $error ? 422 : 200);
    }

    private function block(Request $r): string
    {
        $from = $r->post('from');
        $until = $r->post('until') ?: $from;
        $a = $r->post('from_time') ?: '00:00';
        $b = $r->post('until_time') ?: '24:00';
        $time = '/^(([01]\d|2[0-3]):[0-5]\d|24:00)$/D';
        if (!Time::isDate($from) || !Time::isDate($until) || !preg_match($time, $a) || !preg_match($time, $b)) {
            return 'Please enter a first day.';
        }
        $start = Time::instant($from, $a, $this->config->zone);
        $end = Time::instant($until, $b, $this->config->zone);
        if ($start >= $end) {
            return 'The end has to be after the start.';
        }
        $this->store->addBlock($start, $end, mb_substr(trim($r->post('reason')), 0, 200));
        return '';
    }

    // ---- output ----

    private function message(string $title, string $text, int $status): Response
    {
        return $this->page('message', $title, ['text' => $text], $status);
    }

    private function page(string $template, string $title, array $vars, int $status = 200): Response
    {
        return new Response(render($template, $title, $vars + ['config' => $this->config]), $status);
    }
}
