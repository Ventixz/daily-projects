<?php if (!$posts): ?>
  <p class="empty">No posts yet.<?php if ($user): ?> <a href="/admin/posts/new">Write the first one.</a><?php endif ?></p>
<?php endif ?>
<?php foreach ($posts as $p): ?>
  <article class="summary">
    <h2><a href="/post/<?= (int)$p['id'] ?>"><?= e($p['title']) ?></a></h2>
    <p class="meta">
      <?= e(nice_date($p['created_at'])) ?> by <?= e($p['author']) ?> ·
      <a href="/post/<?= (int)$p['id'] ?>#comments"><?= (int)$p['comment_count'] ?> comment<?= $p['comment_count'] == 1 ? '' : 's' ?></a>
    </p>
    <p><?= e(excerpt($p['body'])) ?></p>
    <p><a href="/post/<?= (int)$p['id'] ?>">Read more</a></p>
  </article>
<?php endforeach ?>
<?php if ($pages > 1): ?>
  <nav class="pager">
    <?php if ($pageNo > 1): ?><a rel="prev" href="/?page=<?= $pageNo - 1 ?>">← Newer</a><?php endif ?>
    <span>Page <?= $pageNo ?> of <?= $pages ?></span>
    <?php if ($pageNo < $pages): ?><a rel="next" href="/?page=<?= $pageNo + 1 ?>">Older →</a><?php endif ?>
  </nav>
<?php endif ?>
