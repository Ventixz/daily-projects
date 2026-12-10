<?php
declare(strict_types=1);

namespace Blog;

/** Thrown with a field => message map; the controller re-renders the form with these. */
final class ValidationError extends \RuntimeException
{
    /** @param array<string,string> $errors */
    public function __construct(public readonly array $errors)
    {
        parent::__construct(implode('; ', $errors));
    }
}
