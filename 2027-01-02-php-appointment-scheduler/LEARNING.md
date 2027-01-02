# Learning: an appointment scheduler

**Source:** "Build an Appointment Scheduler", listed under JavaScript/React in
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The tutorial uses React, Twilio and Cosmic JS. It wasn't consulted; only the idea was used. This version is plain
PHP 8.3 and SQLite, with no framework and no packages.

> Written by the daily-project routine (Claude), not by the repo owner.

<img src="docs/week.png" width="720" alt="A week of free times for a repair, shown in New York time">

## What it does

- **Visitors** choose a service, see the free times in their own time zone, and book without an account. They get a
  private link to move or cancel the appointment, or add it to their calendar.
- **The owner** logs in at `/admin` to see the agenda, cancel appointments and enter time off. Their calendar
  program can subscribe to all appointments.
- Opening hours, services and limits are in `config.php`.

## Running it

Needs PHP 8.3 with `pdo_sqlite` and `mbstring`.

```sh
php bin/setup.php                                  # creates the database and prints a password for /admin
php -S 127.0.0.1:8000 -t public public/index.php   # http://127.0.0.1:8000
php tests/run.php                                  # 34 tests, about 2 s (also needs curl, pcntl and posix, so not on Windows)
```

Running `setup.php` again sets a new password and a new calendar address, and keeps the appointments.

## Layout

```
src/Time.php     wall-clock time <-> instant, clock changes
src/Slots.php    opening hours minus what's taken = free times
src/Store.php    all SQL, and the rule against double bookings
src/App.php      every page, as a function from request to response
src/Ics.php      calendar files
src/Config.php   checks config.php
public/          entry point, style, and a few lines of JavaScript
```

## What I learned

### 1. Store instants, but write opening hours as clock times

An appointment is a moment, so it's stored as Unix seconds. Opening hours are not moments: "9:00" is a different
one in summer than in winter. So they stay text, and are turned into instants for each single day. The visitor's time
zone only matters for display.

### 2. Some clock times don't exist, and some happen twice

When the clocks go forward in Berlin, there is no 02:30. PHP doesn't complain. It gives you 03:30. When they go back,
02:30 comes twice, and PHP 8.3 picked the *second* one here. I had assumed the first, and a test showed I was wrong. Now the
code looks for both cases itself.

The free times are counted in real seconds from opening. A shop open from 1:00 to 4:00 then offers two hours
on one of these days and four on the other, without any special case. If a time appears twice, the page adds
"(UTC+2)" or "(UTC+1)".

Adding a day is done on the date, not by adding 24 hours, because some days have 23 or 25.

### 3. Checking and then booking is a race

"Is it free?" followed by "book it" has a gap in between, where someone else can book. A `UNIQUE` column doesn't
help either: 10:00–11:00 and 10:30–11:30 start at different times but still collide.

Here a trigger in the database checks for overlap as part of the write, and SQLite allows only one writer at a time.
The check in PHP is still there, but only to show a friendly page. In a test, 20 browsers ask for the same time
at once. One gets it, and 19 are told it's taken.

Moving is a single `UPDATE`, so the old time is never given up before the new one is certain.

### 4. Intervals: two comparisons are enough

Two intervals overlap if each starts before the other ends: `a < d && c < b`. Using `<` and not `<=` means that one appointment
may start exactly when another ends.

The minutes for tidying up afterwards belong to the "busy" interval, but not to the one shown to the visitor.

### 5. The server must not trust the page

The list of free times is only a list of links, and anyone can change a link. So the server works out the free times again when
the form arrives. 9:10, last Tuesday and next year are all refused the same way.

### 6. A double click shouldn't book twice

The form already contains the secret for the private link. If the same form arrives twice, the second one leads to the
appointment made by the first. Otherwise the visitor would be told that the time was taken, by themselves.

### 7. A link can be the key

There is no account, so whoever has the link can change the appointment. That has consequences:

- The link is 128 random bits, and the database stores only its hash.
- The pages tell the browser not to cache them and not to pass their address on to other sites.
- *Opening* a link never cancels anything, because mail programs and chat apps open links to preview them.

### 8. Browsers use old names

Chrome calls India's zone `Asia/Calcutta`, but PHP's normal list only has `Asia/Kolkata`. Checking against that
list would have refused those visitors. `DateTimeZone::ALL_WITH_BC` includes the old names.

### 9. Calendar files are strict

Lines may have at most 75 *bytes*, and a cut mustn't go through the middle of an "ä". Line breaks in a visitor's note must be
escaped, or the note could add its own events to the owner's calendar. `UID` stays the same and `SEQUENCE` goes up, so a
calendar program can tell that an appointment has moved.

## How it was checked

- **Free times** were compared with a much simpler program that checks every quarter of an hour, on 300 random calendars around
  clock changes in four time zones. Calendars that open or close during a repeated hour were skipped there; how such a time is read
  has its own test.
- **Races:** 12 processes wanting overlapping times, five rounds, and 20 requests to a real server.
- **Calendar files** were read back with the Python library `icalendar`.
- **In Chromium:** booking, moving, downloading, time off, a phone-sized screen, and choosing a time zone without JavaScript.
- **Deliberate breakages:** 70, one at a time. 64 were caught the first time. One of the misses was code that did nothing,
  now removed. The other five are caught by new or better tests.

## Limits

- **No emails or text messages.** If a visitor loses the link, only the owner can cancel. Email addresses aren't verified.
- One person, one appointment at a time: no staff, rooms or groups.
- Anyone can fill up the calendar by using many addresses. A public site needs a limit per visitor in front of it.
- Old appointments, with names and addresses, are kept until you delete them from the database.
- PHP's built-in server is for trying it out. Use a real web server with HTTPS for anything else, and give it only `public/`.
- Only tried on Linux.

## Try next

- Send the private link by email, and a reminder the day before.
- Delete old appointments after a set number of months.
- Let several people work side by side, each with their own hours.

## Licence

MIT; see `LICENSE` at the top of the repository.
