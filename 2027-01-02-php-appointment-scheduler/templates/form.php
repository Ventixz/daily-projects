<?php $field = fn(string $k) => isset($errors[$k]) ? ' aria-invalid="true" aria-describedby="' . $k . '-error"' : '';
$problem = fn(string $k) => isset($errors[$k]) ? '<p class="error" id="' . $k . '-error">' . e($errors[$k]) . '</p>' : ''; ?>
<p><strong><?= e($service['title']) ?></strong><br>
<?= e(span($start, $start + $service['minutes'] * 60, $zone)) ?><br>
<span class="quiet"><?= e(zone_name($zone, $start)) ?></span></p>
<p><a href="/book/<?= e($id) ?>?<?= e(http_build_query(['week' => Time::date($start, $zone), 'tz' => $zone->getName()])) ?>">Pick another time</a></p>
<form method="post" action="/book/<?= e($id) ?>/<?= $start ?>" class="details">
<input type="hidden" name="token" value="<?= e($token) ?>">
<input type="hidden" name="tz" value="<?= e($zone->getName()) ?>">
<label for="name">Name</label>
<input id="name" name="name" autocomplete="name" required maxlength="100" value="<?= e($who['name']) ?>"<?= $field('name') ?>>
<?= $problem('name') ?>
<label for="email">Email</label>
<input id="email" name="email" type="email" autocomplete="email" required value="<?= e($who['email']) ?>"<?= $field('email') ?>>
<?= $problem('email') ?>
<label for="note">Anything we should know? <span class="quiet">(optional)</span></label>
<textarea id="note" name="note" rows="4" maxlength="1000"<?= $field('note') ?>><?= "\n" . e($who['note']) ?></textarea>
<?= $problem('note') ?>
<button class="main">Book it</button>
</form>
