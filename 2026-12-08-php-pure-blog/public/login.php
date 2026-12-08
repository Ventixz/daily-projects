<?php
declare(strict_types=1);
require __DIR__ . '/../src/bootstrap.php';

use Blog\{App, Session, UserRepository};

App::boot();
if (Session::user() !== null) {
    App::redirect('/');
}
$username = '';
$error = null;

if ($_SERVER['REQUEST_METHOD'] === 'POST') {
    App::requirePost();
    $username = trim(App::stringParam($_POST, 'username'));
    $user = (new UserRepository(App::db()))->authenticate($username, App::stringParam($_POST, 'password'));
    if ($user !== null) {
        Session::login($user);
        Session::flash('Welcome back, ' . $user['username'] . '.');
        App::redirect('/');
    }
    // One message for both "no such user" and "wrong password".
    $error = 'That username and password don’t match.';
}

App::render('login', ['title' => 'Log in', 'username' => $username, 'error' => $error], $error ? 401 : 200);
