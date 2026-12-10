<h1>All posts</h1>
<?php if ($flash): ?><p class="notice" role="status"><?= e($flash) ?></p><?php endif ?>
<p><a class="button" href="/admin/posts/new">New post</a></p>
<?php if (!$rows): ?>
  <p class="empty">No posts yet.</p>
<?php else: ?>
<table class="posts">
  <thead><tr><th>Title</th><th>Created</th><th>Comments</th><th></th></tr></thead>
  <tbody>
  <?php foreach ($rows as $r): ?>
    <tr>
      <td><a href="/post/<?= (int)$r['id'] ?>"><?= e($r['title']) ?></a></td>
      <td><?= e(nice_date($r['created_at'])) ?></td>
      <td><?= (int)$r['comment_count'] ?></td>
      <td class="actions">
        <a href="/admin/posts/<?= (int)$r['id'] ?>/edit">Edit</a>
        <form method="post" action="/admin/posts/<?= (int)$r['id'] ?>/delete" class="inline">
          <input type="hidden" name="csrf" value="<?= e($csrf) ?>">
          <button class="link danger">Delete</button>
        </form>
      </td>
    </tr>
  <?php endforeach ?>
  </tbody>
</table>
<?php endif ?>
