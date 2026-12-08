<?php
declare(strict_types=1);

namespace Blog\Tests\Unit;

use Blog\Validator;
use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\TestCase;

final class ValidatorTest extends TestCase
{
    public function testValidPostHasNoErrors(): void
    {
        $this->assertSame([], Validator::post('Title', 'Body'));
    }

    public function testBlankPostFieldsAreReported(): void
    {
        $this->assertSame(['title', 'body'], array_keys(Validator::post('  ', "\n")));
    }

    public function testTitleLengthCountsCharactersNotBytes(): void
    {
        $this->assertSame([], Validator::post(str_repeat('é', Validator::TITLE_MAX), 'b'));
        $this->assertArrayHasKey('title', Validator::post(str_repeat('é', Validator::TITLE_MAX + 1), 'b'));
    }

    public function testCommentRequiresNameAndText(): void
    {
        $this->assertSame(['name', 'text'], array_keys(Validator::comment('', '', ' ')));
        $this->assertSame([], Validator::comment('Ann', '', 'Hi'));
    }

    public static function websites(): array
    {
        return [
            'https' => ['https://example.com/path?q=1', true],
            'http' => ['http://example.com', true],
            'javascript' => ['javascript:alert(1)', false],
            'javascript with slashes' => ['javascript://example.com/%0Aalert(1)', false],
            'data' => ['data:text/html,<script>alert(1)</script>', false],
            'no scheme' => ['example.com', false],
            'ftp' => ['ftp://example.com', false],
            'too long' => ['https://example.com/' . str_repeat('a', 300), false],
        ];
    }

    #[DataProvider('websites')]
    public function testWebsiteMustBeHttp(string $url, bool $ok): void
    {
        $this->assertSame($ok, Validator::isSafeWebsite($url));
        $this->assertSame($ok, !isset(Validator::comment('A', $url, 'B')['website']));
    }
}
