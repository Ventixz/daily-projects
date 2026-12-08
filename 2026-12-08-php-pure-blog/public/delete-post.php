<?php
declare(strict_types=1);
require __DIR__ . '/../src/bootstrap.php';

use Blog\{App, PostRepository, Session};

App::boot();
App::requireLogin();
App::requirePost();
$postId = App::intParam($_POST, 'post_id');
if ($postId === null || !(new PostRepository(App::db()))->delete($postId)) {
    App::notFound();
}
Session::flash('Post deleted, along with its comments.');
App::redirect('/list-posts.php');
