<?php $hidden = fn(int $id = 0) => '<input type="hidden" name="csrf" value="' . e($csrf) . '"><input type="hidden" name="id" value="' . $id . '">'; ?>
<?php if (!$agenda): ?><p>No upcoming appointments.</p><?php endif ?>
<?php foreach ($agenda as $date => $list): ?>
<h2><?= e(gmdate('l, j F', strtotime("$date UTC"))) ?></h2>
<table>
<?php foreach ($list as $a): ?>
<tr>
<td class="time"><?= e(Time::clock($a['start'], $zone)) ?>–<?= e(Time::clock($a['end'], $zone)) ?></td>
<td><strong><?= e($a['title']) ?></strong>, <?= e($a['name']) ?> <a href="mailto:<?= e(rawurlencode($a['email'])) ?>"><?= e($a['email']) ?></a>
<?php if ($a['clash']): ?><br><span class="error">Falls into your time off</span><?php endif ?>
<?php if ($a['note'] !== ''): ?><br><span class="quiet"><?= nl2br(e($a['note'])) ?></span><?php endif ?></td>
<td><form method="post" action="/admin/cancel"><?= $hidden($a['id']) ?><button aria-label="Cancel <?= e($a['name']) ?>">Cancel</button></form></td>
</tr>
<?php endforeach ?>
</table>
<?php endforeach ?>

<h2>Time off</h2>
<?php if ($blocks): ?>
<table>
<?php foreach ($blocks as $b): ?>
<tr><td><?= e(span($b['start'], $b['end'], $zone)) ?><?= $b['reason'] === '' ? '' : ' · ' . e($b['reason']) ?></td>
<td><form method="post" action="/admin/unblock"><?= $hidden($b['id']) ?><button>Remove</button></form></td></tr>
<?php endforeach ?>
</table>
<?php endif ?>
<?php if ($error): ?><p class="error" role="alert"><?= e($error) ?></p><?php endif ?>
<form method="post" action="/admin/block" class="off"><?= $hidden() ?>
<label>First day <input type="date" name="from" required min="<?= e($today) ?>"></label>
<label>from <input type="time" name="from_time"></label>
<label>Last day <input type="date" name="until" min="<?= e($today) ?>"></label>
<label>until <input type="time" name="until_time"></label>
<label>Reason <input name="reason" maxlength="200"></label>
<button>Add</button>
</form>
<p class="quiet">Empty times mean the whole day. Appointments already booked stay, and are marked above.</p>

<h2>In your own calendar</h2>
<p>Subscribe to this address to see the appointments in your calendar program. Anyone who has it can read them.</p>
<p><a href="<?= e($feed) ?>"><?= e($config->url . $feed) ?></a></p>
<form method="post" action="/admin/logout"><?= $hidden() ?><button>Log out</button></form>
