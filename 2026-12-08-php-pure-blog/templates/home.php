<?php use Blog\Html; ?>
<?php if (!$posts): ?>
    <p class="empty">No posts yet.</p>
<?php endif; ?>
<?php foreach ($posts as $post): ?>
    <article class="summary">
        <h2><a href="/view-post.php?post_id=<?= (int) $post['id'] ?>"><?= Html::e($post['title']) ?></a></h2>
        <p class="meta">
            <?= Html::e(Html::date($post['created_at'])) ?> by <?= Html::e($post['author']) ?> ·
            <?= (int) $post['comment_count'] ?> comment<?= (int) $post['comment_count'] === 1 ? '' : 's' ?>
        </p>
        <p><?= Html::e(Html::excerpt($post['body'])) ?></p>
        <p><a href="/view-post.php?post_id=<?= (int) $post['id'] ?>">Read more</a></p>
    </article>
<?php endforeach; ?>
