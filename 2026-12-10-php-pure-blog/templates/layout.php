<?php /** @var string $content */ ?>
<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title><?= isset($title) && $title !== null ? e($title) . ' — ' : '' ?><?= e($blogTitle) ?></title>
<link rel="stylesheet" href="/style.css">
</head>
<body>
<header class="site">
  <a class="brand" href="/"><?= e($blogTitle) ?></a>
  <nav>
    <?php if ($user): ?>
      <a href="/admin/posts">All posts</a>
      <a href="/admin/posts/new">New post</a>
      <form method="post" action="/logout" class="inline">
        <input type="hidden" name="csrf" value="<?= e($csrf) ?>">
        <button class="link">Log out <?= e($user['username']) ?></button>
      </form>
    <?php else: ?>
      <a href="/login">Log in</a>
    <?php endif ?>
  </nav>
</header>
<main>
<?= $content ?>
</main>
<footer class="site">Plain PHP, PDO and SQLite. No framework.</footer>
</body>
</html>
