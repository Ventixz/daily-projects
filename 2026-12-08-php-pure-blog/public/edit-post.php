<?php
declare(strict_types=1);
require __DIR__ . '/../src/bootstrap.php';

use Blog\{App, PostRepository, Session, Validator};

App::boot();
$user = App::requireLogin();
$posts = new PostRepository(App::db());

$postId = isset($_GET['post_id']) ? App::intParam($_GET, 'post_id') : null;
$form = ['title' => '', 'body' => ''];
if (isset($_GET['post_id'])) {
    $post = $postId === null ? null : $posts->find($postId);
    if ($post === null) {
        App::notFound();
    }
    $form = ['title' => $post['title'], 'body' => $post['body']];
}
$errors = [];

if ($_SERVER['REQUEST_METHOD'] === 'POST') {
    App::requirePost();
    $form = [
        'title' => trim(App::stringParam($_POST, 'title')),
        'body' => trim(App::stringParam($_POST, 'body')),
    ];
    $errors = Validator::post($form['title'], $form['body']);
    if (!$errors) {
        if ($postId === null) {
            $postId = $posts->create($form['title'], $form['body'], $user['id']);
            Session::flash('Post published.');
        } else {
            $posts->update($postId, $form['title'], $form['body']);
            Session::flash('Post updated.');
        }
        App::redirect('/view-post.php?post_id=' . $postId);
    }
}

App::render('edit-post', [
    'title' => $postId ? 'Edit post' : 'New post',
    'postId' => $postId,
    'form' => $form,
    'errors' => $errors,
], $errors ? 422 : 200);
