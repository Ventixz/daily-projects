<?php use Blog\Html; ?>
<article class="post">
    <h1><?= Html::e($post['title']) ?></h1>
    <p class="meta">
        <?= Html::e(Html::date($post['created_at'])) ?> by <?= Html::e($post['author']) ?>
        <?php if ($post['updated_at']): ?> · edited <?= Html::e(Html::date($post['updated_at'])) ?><?php endif; ?>
        <?php if ($currentUser): ?> · <a href="/edit-post.php?post_id=<?= (int) $post['id'] ?>">Edit</a><?php endif; ?>
    </p>
    <?= Html::paragraphs($post['body']) ?>
</article>

<section class="comments" id="comments">
    <h2><?= count($comments) ?> comment<?= count($comments) === 1 ? '' : 's' ?></h2>
    <?php foreach ($comments as $comment): ?>
        <div class="comment" id="comment-<?= (int) $comment['id'] ?>">
            <p class="meta">
                <?php if ($comment['website']): ?>
                    <a href="<?= Html::e($comment['website']) ?>" rel="nofollow ugc noopener"><?= Html::e($comment['name']) ?></a>
                <?php else: ?>
                    <strong><?= Html::e($comment['name']) ?></strong>
                <?php endif; ?>
                on <?= Html::e(Html::date($comment['created_at'])) ?>
            </p>
            <?= Html::paragraphs($comment['text']) ?>
            <?php if ($currentUser): ?>
                <form method="post" action="/delete-comment.php" class="inline">
                    <input type="hidden" name="csrf" value="<?= Html::e($csrf) ?>">
                    <input type="hidden" name="post_id" value="<?= (int) $post['id'] ?>">
                    <input type="hidden" name="comment_id" value="<?= (int) $comment['id'] ?>">
                    <button type="submit" class="danger small">Delete comment</button>
                </form>
            <?php endif; ?>
        </div>
    <?php endforeach; ?>

    <h3>Add your comment</h3>
    <?php if ($errors): ?>
        <div class="errors" role="alert">
            <p>Your comment wasn't saved:</p>
            <ul><?php foreach ($errors as $error): ?><li><?= Html::e($error) ?></li><?php endforeach; ?></ul>
        </div>
    <?php endif; ?>
    <form method="post" action="/view-post.php?post_id=<?= (int) $post['id'] ?>#comments" class="stacked">
        <input type="hidden" name="csrf" value="<?= Html::e($csrf) ?>">
        <label>Name <input name="name" required maxlength="<?= \Blog\Validator::NAME_MAX ?>" value="<?= Html::e($form['name']) ?>"></label>
        <label>Website (optional) <input name="website" type="url" placeholder="https://" value="<?= Html::e($form['website']) ?>"></label>
        <label>Comment <textarea name="text" rows="6" required maxlength="<?= \Blog\Validator::COMMENT_MAX ?>"><?= Html::e($form['text']) ?></textarea></label>
        <button type="submit">Post comment</button>
    </form>
</section>
