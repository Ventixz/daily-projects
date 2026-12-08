<?php
declare(strict_types=1);
require __DIR__ . '/../src/bootstrap.php';

use Blog\{App, CommentRepository, PostRepository, Session, Validator};

App::boot();
$postId = App::intParam($_GET, 'post_id');
$post = $postId === null ? null : (new PostRepository(App::db()))->find($postId);
if ($post === null) {
    App::notFound();
}
$comments = new CommentRepository(App::db());
$form = ['name' => '', 'website' => '', 'text' => ''];
$errors = [];

if ($_SERVER['REQUEST_METHOD'] === 'POST') {
    App::requirePost();
    foreach ($form as $key => $_) {
        $form[$key] = trim(App::stringParam($_POST, $key));
    }
    $errors = Validator::comment($form['name'], $form['website'], $form['text']);
    if (!$errors) {
        $id = $comments->add($postId, $form['name'], $form['website'], $form['text']);
        Session::flash('Thanks, your comment is up.');
        // Post/Redirect/Get: a refresh after commenting doesn't resubmit the form.
        App::redirect('/view-post.php?post_id=' . $postId . '#comment-' . $id);
    }
}

App::render('view-post', [
    'title' => $post['title'],
    'post' => $post,
    'comments' => $comments->forPost($postId),
    'form' => $form,
    'errors' => $errors,
], $errors ? 422 : 200);
