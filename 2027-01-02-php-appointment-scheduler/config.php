<?php
// Everything you're likely to change. Times are wall-clock times in 'zone'.
return [
    'name'  => 'Ada’s Bike Workshop',
    'zone'  => 'Europe/Berlin',
    'url'   => '',                       // e.g. https://book.example.org — puts a link into calendar files

    'hours' => [                         // leave a day out to stay closed; 24:00 means midnight
        'mon' => ['09:00-12:30', '13:30-17:00'],
        'tue' => ['09:00-12:30', '13:30-17:00'],
        'wed' => ['09:00-12:30'],
        'thu' => ['09:00-12:30', '13:30-19:00'],
        'fri' => ['09:00-12:30', '13:30-16:00'],
    ],

    'services' => [                      // 'after' = minutes kept free behind the appointment
        'checkup' => ['title' => 'Quick check-up', 'minutes' => 30, 'after' => 0,  'about' => 'Brakes, gears, tyres. Small fixes included.'],
        'repair'  => ['title' => 'Repair',         'minutes' => 60, 'after' => 15, 'about' => 'Something is broken and you know roughly what.'],
        'fitting' => ['title' => 'Bike fitting',   'minutes' => 90, 'after' => 30, 'about' => 'Saddle, handlebar and pedals set up for your body.'],
    ],

    'step'          => 30,               // a start time is offered every … minutes after opening
    'notice_hours'  => 4,                // no bookings closer than this
    'horizon_days'  => 60,               // no bookings further away than this
    'change_hours'  => 2,                // visitors can move or cancel until this long before
    'max_per_email' => 3,                // upcoming appointments per address
];
