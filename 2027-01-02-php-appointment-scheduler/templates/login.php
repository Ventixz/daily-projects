<?php if ($error): ?><p class="error" role="alert"><?= e($error) ?></p><?php endif ?>
<form method="post" action="/admin/login" class="details">
<input type="hidden" name="csrf" value="<?= e($csrf) ?>">
<label for="password">Password</label>
<input id="password" name="password" type="password" autocomplete="current-password" required autofocus>
<button class="main">Log in</button>
</form>
