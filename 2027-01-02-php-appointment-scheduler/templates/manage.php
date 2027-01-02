<?php if ($a['cancelled']): ?>
<p>This appointment was cancelled:</p>
<?php elseif ($past): ?>
<p>This appointment is over:</p>
<?php else: ?>
<p class="good">You’re booked, <?= e($a['name']) ?>.</p>
<?php endif ?>
<p><strong><?= e($a['title']) ?></strong><br>
<?= e(span($a['start'], $a['end'], $zone)) ?><br>
<span class="quiet"><?= e(zone_name($zone, $a['start'])) ?></span></p>
<?php if ($zone->getOffset(new DateTime("@{$a['start']}")) !== $config->zone->getOffset(new DateTime("@{$a['start']}"))): ?>
<p class="quiet">At our place that’s <?= e(span($a['start'], $a['end'], $config->zone)) ?>.</p>
<?php endif ?>
<?php if ($a['cancelled'] || $past): ?>
<p><a href="/">Book a new one</a></p>
<?php else: ?>
<p class="box"><strong>Keep the address of this page.</strong> No email is sent, and this link is the only way to move or cancel the appointment.</p>
<p><a class="button" href="<?= e($base) ?>/event.ics">Add to my calendar</a>
<?php if ($movable): ?><a class="button" href="<?= e($base) ?>/move">Pick a new time</a><?php endif ?></p>
<?php if ($changeable): ?>
<form method="post" action="<?= e($base) ?>/cancel"><button class="danger">Cancel the appointment</button></form>
<?php else: ?>
<p class="quiet">It’s too close to change online now. Please get in touch with us.</p>
<?php endif ?>
<?php endif ?>
