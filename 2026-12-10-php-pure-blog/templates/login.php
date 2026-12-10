<h1>Log in</h1>
<?php if ($error): ?><p class="error" role="alert"><?= e($error) ?></p><?php endif ?>
<form method="post" action="/login" class="stacked narrow">
  <input type="hidden" name="csrf" value="<?= e($csrf) ?>">
  <input type="hidden" name="next" value="<?= e($next) ?>">
  <label>Username <input name="username" autocomplete="username" required value="<?= e($username) ?>"></label>
  <label>Password <input name="password" type="password" autocomplete="current-password" required></label>
  <button>Log in</button>
</form>
