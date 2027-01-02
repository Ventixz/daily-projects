<?php
declare(strict_types=1);

foreach (['Time', 'Config', 'Slots', 'Store', 'Ics', 'Http', 'view', 'App'] as $file) {
    require __DIR__ . "/$file.php";
}
