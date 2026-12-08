<?php use Blog\Html; ?>
<!doctype html>
<html lang="en">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title><?= Html::e(isset($title) ? $title . ' · A Pure PHP Blog' : 'A Pure PHP Blog') ?></title>
    <link rel="stylesheet" href="/style.css">
</head>
<body>
<header class="site">
    <a class="brand" href="/">A Pure PHP Blog</a>
    <nav>
        <?php if ($currentUser): ?>
            <a href="/list-posts.php">All posts</a>
            <a href="/edit-post.php">New post</a>
            <form method="post" action="/logout.php" class="inline">
                <input type="hidden" name="csrf" value="<?= Html::e($csrf) ?>">
                <button type="submit" class="link">Log out <?= Html::e($currentUser['username']) ?></button>
            </form>
        <?php else: ?>
            <a href="/login.php">Log in</a>
        <?php endif; ?>
    </nav>
</header>
<main>
    <?php foreach ($flashes as $flash): ?>
        <p class="flash" role="status"><?= Html::e($flash) ?></p>
    <?php endforeach; ?>
    <?= $content ?>
</main>
</body>
</html>
