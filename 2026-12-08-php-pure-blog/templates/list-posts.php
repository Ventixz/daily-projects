<?php use Blog\Html; ?>
<h1>All posts</h1>
<?php if (!$posts): ?>
    <p class="empty">No posts yet. <a href="/edit-post.php">Write the first one.</a></p>
<?php else: ?>
<table>
    <thead><tr><th>Title</th><th>Created</th><th>Comments</th><th></th></tr></thead>
    <tbody>
    <?php foreach ($posts as $post): ?>
        <tr>
            <td><a href="/view-post.php?post_id=<?= (int) $post['id'] ?>"><?= Html::e($post['title']) ?></a></td>
            <td><?= Html::e(Html::date($post['created_at'])) ?></td>
            <td><?= (int) $post['comment_count'] ?></td>
            <td class="actions">
                <a href="/edit-post.php?post_id=<?= (int) $post['id'] ?>">Edit</a>
                <form method="post" action="/delete-post.php" class="inline">
                    <input type="hidden" name="csrf" value="<?= Html::e($csrf) ?>">
                    <input type="hidden" name="post_id" value="<?= (int) $post['id'] ?>">
                    <button type="submit" class="danger small">Delete</button>
                </form>
            </td>
        </tr>
    <?php endforeach; ?>
    </tbody>
</table>
<?php endif; ?>
