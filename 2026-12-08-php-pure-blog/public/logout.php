<?php
declare(strict_types=1);
require __DIR__ . '/../src/bootstrap.php';

use Blog\{App, Session};

App::boot();
// POST + CSRF token, so another site can't log you out with an <img src="/logout.php">.
App::requirePost();
Session::logout();
Session::flash('You are logged out.');
App::redirect('/');
