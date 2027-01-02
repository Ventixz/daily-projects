<p>What can we do for you?</p>
<ul class="services">
<?php foreach ($config->services as $id => $s): ?>
<li><a href="/book/<?= e($id) ?>"><strong><?= e($s['title']) ?></strong> <span class="quiet"><?= $s['minutes'] ?> min</span><br><?= e($s['about']) ?></a></li>
<?php endforeach ?>
</ul>
