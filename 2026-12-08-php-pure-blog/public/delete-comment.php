<?php
declare(strict_types=1);
require __DIR__ . '/../src/bootstrap.php';

use Blog\{App, CommentRepository, Session};

App::boot();
App::requireLogin();
App::requirePost();
$postId = App::intParam($_POST, 'post_id');
$commentId = App::intParam($_POST, 'comment_id');
if ($postId === null || $commentId === null || !(new CommentRepository(App::db()))->delete($commentId, $postId)) {
    App::notFound();
}
Session::flash('Comment deleted.');
App::redirect('/view-post.php?post_id=' . $postId . '#comments');
