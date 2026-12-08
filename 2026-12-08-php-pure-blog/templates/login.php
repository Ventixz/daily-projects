<?php use Blog\Html; ?>
<h1>Log in</h1>
<?php if ($error): ?><p class="errors" role="alert"><?= Html::e($error) ?></p><?php endif; ?>
<form method="post" action="/login.php" class="stacked narrow">
    <input type="hidden" name="csrf" value="<?= Html::e($csrf) ?>">
    <label>Username <input name="username" autocomplete="username" required value="<?= Html::e($username) ?>"></label>
    <label>Password <input name="password" type="password" autocomplete="current-password" required></label>
    <button type="submit">Log in</button>
</form>
