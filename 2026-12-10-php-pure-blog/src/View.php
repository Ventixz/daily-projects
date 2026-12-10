<?php
declare(strict_types=1);

namespace Blog;

final class View
{
    public function __construct(private string $dir)
    {
    }

    /** Renders templates/$name.php inside templates/layout.php. */
    public function render(string $name, array $vars = []): string
    {
        $content = $this->partial($name, $vars);
        return $this->partial('layout', $vars + ['content' => $content]);
    }

    public function partial(string $name, array $vars): string
    {
        $file = $this->dir . '/' . $name . '.php';
        return (static function (string $__file, array $__vars): string {
            extract($__vars, EXTR_SKIP);
            ob_start();
            try {
                require $__file;
                return (string)ob_get_clean();
            } catch (\Throwable $t) {
                ob_end_clean();
                throw $t;
            }
        })($file, $vars);
    }
}
