<?php
declare(strict_types=1);
require __DIR__ . '/../src/bootstrap.php';

use Blog\{App, PostRepository};

App::boot();
App::render('home', ['posts' => (new PostRepository(App::db()))->all()]);
