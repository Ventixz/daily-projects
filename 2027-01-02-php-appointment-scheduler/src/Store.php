<?php
declare(strict_types=1);

final class SlotTaken extends RuntimeException {}
final class TooMany extends RuntimeException {}

/** All SQL. Times are Unix seconds. */
final class Store
{
    private const SCHEMA = <<<'SQL'
        CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
        CREATE TABLE IF NOT EXISTS logins (at INTEGER NOT NULL) STRICT;
        CREATE TABLE IF NOT EXISTS blocks (
            id INTEGER PRIMARY KEY, start INTEGER NOT NULL, end INTEGER NOT NULL, reason TEXT NOT NULL,
            CHECK (start < end)
        ) STRICT;
        CREATE TABLE IF NOT EXISTS appointments (
            id INTEGER PRIMARY KEY,
            uid TEXT NOT NULL UNIQUE,            -- the event's name in calendar programs
            token_hash TEXT NOT NULL UNIQUE,     -- of the secret in the visitor's link
            service TEXT NOT NULL, title TEXT NOT NULL,
            start INTEGER NOT NULL, end INTEGER NOT NULL, busy_end INTEGER NOT NULL,
            name TEXT NOT NULL, email TEXT NOT NULL, note TEXT NOT NULL, zone TEXT NOT NULL,
            cancelled INTEGER NOT NULL DEFAULT 0,
            sequence INTEGER NOT NULL DEFAULT 0, -- goes up with every change, so calendars know which is newer
            changed INTEGER NOT NULL,
            CHECK (start < end AND end <= busy_end)
        ) STRICT;
        CREATE INDEX IF NOT EXISTS appointments_start ON appointments (start);

        -- The last word on double bookings. SQLite lets one writer in at a time, and the check is part of the write.
        CREATE TRIGGER IF NOT EXISTS no_overlap_insert BEFORE INSERT ON appointments WHEN NOT NEW.cancelled BEGIN
            SELECT RAISE(ABORT, 'slot taken') WHERE
                EXISTS (SELECT 1 FROM appointments WHERE NOT cancelled AND start < NEW.busy_end AND busy_end > NEW.start)
                OR EXISTS (SELECT 1 FROM blocks WHERE start < NEW.end AND end > NEW.start);
        END;
        CREATE TRIGGER IF NOT EXISTS no_overlap_update BEFORE UPDATE OF start, end, busy_end, cancelled ON appointments
        WHEN NOT NEW.cancelled BEGIN
            SELECT RAISE(ABORT, 'slot taken') WHERE
                EXISTS (SELECT 1 FROM appointments WHERE id <> NEW.id AND NOT cancelled AND start < NEW.busy_end AND busy_end > NEW.start)
                OR EXISTS (SELECT 1 FROM blocks WHERE start < NEW.end AND end > NEW.start);
        END;
        SQL;

    private PDO $db;

    public function __construct(string $path)
    {
        $this->db = new PDO("sqlite:$path", options: [
            PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION,
            PDO::ATTR_DEFAULT_FETCH_MODE => PDO::FETCH_ASSOC,
        ]);
        $this->db->exec('PRAGMA busy_timeout = 5000');
    }

    public function createTables(): void
    {
        $this->db->exec('PRAGMA journal_mode = WAL');
        $this->db->exec(self::SCHEMA);
    }

    private function run(string $sql, array $args = []): PDOStatement
    {
        $q = $this->db->prepare($sql);
        foreach ($args as $k => $v) { // execute($args) would send every number as text
            $q->bindValue(is_int($k) ? $k + 1 : $k, $v, is_int($v) ? PDO::PARAM_INT : PDO::PARAM_STR);
        }
        try {
            $q->execute();
        } catch (PDOException $e) {
            throw str_contains($e->getMessage(), 'slot taken') ? new SlotTaken() : $e;
        }
        return $q;
    }

    public function setting(string $key): ?string
    {
        $v = $this->run('SELECT value FROM settings WHERE key = ?', [$key])->fetchColumn();
        return $v === false ? null : $v;
    }

    public function set(string $key, string $value): void
    {
        $this->run('INSERT INTO settings VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value = excluded.value', [$key, $value]);
    }

    /** @return list<array{int, int}> */
    public function busy(int $from, int $to, int $exceptId = 0): array
    {
        return $this->run(
            'SELECT start, busy_end FROM appointments WHERE NOT cancelled AND id <> ? AND start < ? AND busy_end > ?',
            [$exceptId, $to, $from],
        )->fetchAll(PDO::FETCH_NUM);
    }

    /** @return list<array{int, int}> */
    public function blocked(int $from, int $to): array
    {
        return $this->run('SELECT start, end FROM blocks WHERE start < ? AND end > ?', [$to, $from])->fetchAll(PDO::FETCH_NUM);
    }

    /** @throws SlotTaken|TooMany */
    public function book(string $token, string $id, array $service, int $start, array $who, int $now, int $maxPerEmail): void
    {
        $this->db->exec('BEGIN IMMEDIATE'); // take the write lock before counting, or two requests count the same
        try {
            $open = $this->run(
                'SELECT COUNT(*) FROM appointments WHERE NOT cancelled AND end > ? AND email = ?',
                [$now, $who['email']],
            )->fetchColumn();
            if ($open >= $maxPerEmail) {
                throw new TooMany();
            }
            $end = $start + $service['minutes'] * 60;
            $this->run(
                'INSERT INTO appointments (uid, token_hash, service, title, start, end, busy_end, name, email, note, zone, changed)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)',
                [bin2hex(random_bytes(12)), hash('sha256', $token), $id, $service['title'], $start, $end,
                    $end + $service['after'] * 60, $who['name'], $who['email'], $who['note'], $who['zone'], $now],
            );
            $this->db->exec('COMMIT');
        } catch (Throwable $e) {
            $this->db->exec('ROLLBACK');
            throw $e;
        }
    }

    /** One UPDATE, so the old time is given up only if the new one was free. @throws SlotTaken */
    public function move(int $id, array $service, int $start, string $zone, int $now): void
    {
        $end = $start + $service['minutes'] * 60;
        $this->run(
            'UPDATE appointments SET title = ?, start = ?, end = ?, busy_end = ?, zone = ?, sequence = sequence + 1, changed = ?
             WHERE id = ? AND NOT cancelled',
            [$service['title'], $start, $end, $end + $service['after'] * 60, $zone, $now, $id],
        );
    }

    public function cancel(int $id, int $now): void
    {
        $this->run(
            'UPDATE appointments SET cancelled = 1, sequence = sequence + 1, changed = ? WHERE id = ? AND NOT cancelled',
            [$now, $id],
        );
    }

    public function byToken(string $token): ?array
    {
        return $this->run('SELECT * FROM appointments WHERE token_hash = ?', [hash('sha256', $token)])->fetch() ?: null;
    }

    /** Everything that ends after $since, cancelled ones too if asked for. */
    public function agenda(int $since, bool $withCancelled = false): array
    {
        return $this->run(
            'SELECT * FROM appointments WHERE end > ? AND (? OR NOT cancelled) ORDER BY start, id',
            [$since, (int) $withCancelled],
        )->fetchAll();
    }

    public function blocks(int $since): array
    {
        return $this->run('SELECT * FROM blocks WHERE end > ? ORDER BY start', [$since])->fetchAll();
    }

    public function addBlock(int $start, int $end, string $reason): void
    {
        $this->run('INSERT INTO blocks (start, end, reason) VALUES (?, ?, ?)', [$start, $end, $reason]);
    }

    public function removeBlock(int $id): void
    {
        $this->run('DELETE FROM blocks WHERE id = ?', [$id]);
    }

    /** Counts this attempt and says whether it may go ahead: at most ten a minute, for everyone together. */
    public function loginAllowed(int $now): bool
    {
        $this->run('DELETE FROM logins WHERE at <= ?', [$now - 60]);
        return $this->run('INSERT INTO logins SELECT ? WHERE (SELECT COUNT(*) FROM logins) < 10', [$now])->rowCount() === 1;
    }
}
