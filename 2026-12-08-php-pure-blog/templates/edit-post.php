<?php use Blog\Html; ?>
<h1><?= $postId ? 'Edit post' : 'New post' ?></h1>
<?php if ($errors): ?>
    <div class="errors" role="alert">
        <ul><?php foreach ($errors as $error): ?><li><?= Html::e($error) ?></li><?php endforeach; ?></ul>
    </div>
<?php endif; ?>
<form method="post" action="/edit-post.php<?= $postId ? '?post_id=' . (int) $postId : '' ?>" class="stacked">
    <input type="hidden" name="csrf" value="<?= Html::e($csrf) ?>">
    <label>Title <input name="title" required maxlength="<?= \Blog\Validator::TITLE_MAX ?>" value="<?= Html::e($form['title']) ?>"></label>
    <label>Body <textarea name="body" rows="16" required><?= Html::e($form['body']) ?></textarea></label>
    <p class="hint">Plain text. Leave a blank line between paragraphs.</p>
    <button type="submit"><?= $postId ? 'Save changes' : 'Publish' ?></button>
    <?php if ($postId): ?><a href="/view-post.php?post_id=<?= (int) $postId ?>">Cancel</a><?php endif; ?>
</form>
