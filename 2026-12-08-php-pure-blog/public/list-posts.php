<?php
declare(strict_types=1);
require __DIR__ . '/../src/bootstrap.php';

use Blog\{App, PostRepository};

App::boot();
App::requireLogin();
App::render('list-posts', ['title' => 'All posts', 'posts' => (new PostRepository(App::db()))->all()]);
