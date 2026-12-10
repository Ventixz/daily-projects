<h1><?= $post ? 'Edit post' : 'New post' ?></h1>
<?php if ($errors): ?><p class="error" role="alert">Please fix the highlighted fields.</p><?php endif ?>
<form method="post" action="<?= $post ? '/admin/posts/' . (int)$post['id'] . '/edit' : '/admin/posts/new' ?>" class="stacked" novalidate>
  <input type="hidden" name="csrf" value="<?= e($csrf) ?>">
  <label>Title
    <input name="title" maxlength="200" required value="<?= e($form['title']) ?>">
    <?php if (isset($errors['title'])): ?><span class="field-error"><?= e($errors['title']) ?></span><?php endif ?>
  </label>
  <label>Body <small>(plain text; a blank line starts a new paragraph)</small>
    <textarea name="body" rows="16" required><?= e($form['body']) ?></textarea>
    <?php if (isset($errors['body'])): ?><span class="field-error"><?= e($errors['body']) ?></span><?php endif ?>
  </label>
  <button><?= $post ? 'Save changes' : 'Publish' ?></button>
  <?php if ($post): ?> <a href="/post/<?= (int)$post['id'] ?>">Cancel</a><?php endif ?>
</form>
