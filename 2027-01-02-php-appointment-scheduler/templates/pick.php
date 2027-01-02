<?php
$tz = $zone->getName();
$link = fn(string $w) => e("$base?" . http_build_query(['week' => $w, 'tz' => $tz]));
$names = DateTimeZone::listIdentifiers();
?>
<?php if ($error): ?><p class="error" role="alert"><?= e($error) ?></p><?php endif ?>
<?php if ($moving): ?><p><?= e($moving['title']) ?>, so far: <?= e(span($moving['start'], $moving['end'], $zone)) ?></p>
<?php else: ?><p class="quiet"><?= $service['minutes'] ?> minutes. <?= e($service['about']) ?></p><?php endif ?>

<form class="zone" method="get" action="<?= e($base) ?>">
<input type="hidden" name="week" value="<?= e($week) ?>">
<label for="tz">Times shown for</label>
<select id="tz" name="tz"<?= $guess ? ' data-guess' : '' ?>>
<?php foreach (in_array($tz, $names, true) ? $names : [$tz, ...$names] as $n): ?>
<option value="<?= e($n) ?>"<?= $n === $tz ? ' selected' : '' ?>><?= e(str_replace('_', ' ', $n)) ?></option>
<?php endforeach ?>
</select>
<button>Change</button>
</form>

<nav class="weeks" aria-label="Weeks">
<?php if ($before): ?><a href="<?= $link($before) ?>">← Earlier</a><?php else: ?><span></span><?php endif ?>
<?php if ($after): ?><a href="<?= $link($after) ?>">Later →</a><?php endif ?>
</nav>

<?php if (!array_filter($days)): ?>
<p>Nothing free in these seven days.
<?php if ($next): ?><a href="<?= $link($next) ?>">Next free day: <?= e(gmdate('l, j F', strtotime("$next UTC"))) ?></a><?php else: ?>There is nothing later either, sorry.<?php endif ?></p>
<?php else: ?>
<?php if ($moving): ?><form method="post" action="<?= e($base) ?>"><input type="hidden" name="tz" value="<?= e($tz) ?>"><?php endif ?>
<div class="days">
<?php foreach ($days as $date => $slots): ?>
<section<?= $slots ? '' : ' class="empty"' ?>>
<h2><?= e(gmdate('D', strtotime("$date UTC"))) ?> <span><?= e(gmdate('j M', strtotime("$date UTC"))) ?></span></h2>
<?php if (!$slots): ?><p class="quiet">–</p><?php endif ?>
<?php foreach ($slots as $ts): ?>
<?php if ($moving): ?><button name="start" value="<?= $ts ?>"><?= e(Time::clock($ts, $zone)) ?></button>
<?php else: ?><a class="slot" href="<?= e("$base/$ts?" . http_build_query(['tz' => $tz])) ?>"><?= e(Time::clock($ts, $zone)) ?></a>
<?php endif ?>
<?php endforeach ?>
</section>
<?php endforeach ?>
</div>
<?php if ($moving): ?></form><?php endif ?>
<?php endif ?>
<script src="/zone.js"></script>
