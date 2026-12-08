<?php
declare(strict_types=1);

namespace Blog\Tests\Unit;

use Blog\Html;
use PHPUnit\Framework\TestCase;

final class HtmlTest extends TestCase
{
    public function testEscapesTagsAndBothQuotes(): void
    {
        $this->assertSame('&lt;b&gt; &quot;a&quot; &apos;b&apos; &amp;', Html::e('<b> "a" \'b\' &'));
        $this->assertSame('', Html::e(null));
    }

    public function testInvalidUtf8IsSubstitutedNotDropped(): void
    {
        $this->assertSame("a\u{FFFD}b", Html::e("a\xC3b"));
    }

    public function testParagraphsSplitOnBlankLinesAndKeepLineBreaks(): void
    {
        $this->assertSame(
            "<p>one<br>\ntwo</p>\n<p>three</p>",
            Html::paragraphs("one\r\ntwo\r\n\r\n\r\nthree\n")
        );
        $this->assertSame('', Html::paragraphs("  \n "));
    }

    public function testParagraphsEscapeBeforeAddingMarkup(): void
    {
        $this->assertSame('<p>&lt;script&gt;x&lt;/script&gt;</p>', Html::paragraphs('<script>x</script>'));
    }

    public function testExcerptCutsOnWordBoundary(): void
    {
        $this->assertSame('short text', Html::excerpt("short\n\ntext"));
        $this->assertSame('the quick brown…', Html::excerpt('the quick brown fox jumps', 18));
        $this->assertSame(10, mb_strlen(Html::excerpt(str_repeat('ü', 50), 9)));
    }

    public function testDateFormat(): void
    {
        $this->assertSame('8 Dec 2026', Html::date('2026-12-08 13:00:00'));
    }
}
