<article class="post">
  <h1><?= e($post['title']) ?></h1>
  <p class="meta">
    <?= e(nice_date($post['created_at'])) ?> by <?= e($post['author']) ?>
    <?php if ($post['updated_at']): ?> · edited <?= e(nice_date($post['updated_at'])) ?><?php endif ?>
    <?php if ($user): ?> · <a href="/admin/posts/<?= (int)$post['id'] ?>/edit">Edit</a><?php endif ?>
  </p>
  <div class="body"><?= paragraphs($post['body']) ?></div>
</article>

<section id="comments">
  <h2><?= count($comments) ?> comment<?= count($comments) === 1 ? '' : 's' ?></h2>
  <?php foreach ($comments as $c): ?>
    <div class="comment" id="comment-<?= (int)$c['id'] ?>">
      <p class="meta">
        <?php if ($c['website']): ?>
          <a href="<?= e($c['website']) ?>" rel="nofollow ugc noopener noreferrer"><?= e($c['name']) ?></a>
        <?php else: ?>
          <strong><?= e($c['name']) ?></strong>
        <?php endif ?>
        · <?= e(nice_date($c['created_at'])) ?>
        <?php if ($user): ?>
          <form method="post" action="/admin/comments/<?= (int)$c['id'] ?>/delete" class="inline">
            <input type="hidden" name="csrf" value="<?= e($csrf) ?>">
            <button class="link danger">Delete</button>
          </form>
        <?php endif ?>
      </p>
      <?= paragraphs($c['text']) ?>
    </div>
  <?php endforeach ?>

  <h3>Add a comment</h3>
  <?php if ($errors): ?>
    <p class="error" role="alert">Please fix the highlighted fields.</p>
  <?php endif ?>
  <form method="post" action="/post/<?= (int)$post['id'] ?>/comments" class="stacked" novalidate>
    <input type="hidden" name="csrf" value="<?= e($csrf) ?>">
    <label>Name
      <input name="name" maxlength="80" required value="<?= e($form['name'] ?? '') ?>">
      <?php if (isset($errors['name'])): ?><span class="field-error"><?= e($errors['name']) ?></span><?php endif ?>
    </label>
    <label>Website <small>(optional)</small>
      <input name="website" type="url" placeholder="https://" value="<?= e($form['website'] ?? '') ?>">
      <?php if (isset($errors['website'])): ?><span class="field-error"><?= e($errors['website']) ?></span><?php endif ?>
    </label>
    <label>Comment
      <textarea name="text" rows="5" required><?= e($form['text'] ?? '') ?></textarea>
      <?php if (isset($errors['text'])): ?><span class="field-error"><?= e($errors['text']) ?></span><?php endif ?>
    </label>
    <button>Post comment</button>
  </form>
</section>
