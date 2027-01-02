<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light dark">
<title><?= e($title) ?><?= $title === $config->name ? '' : ' · ' . e($config->name) ?></title>
<link rel="stylesheet" href="/style.css">
</head>
<body>
<header><a href="/"><?= e($config->name) ?></a></header>
<main>
<h1><?= e($title) ?></h1>
<?= $content ?>
</main>
</body>
</html>
