<?php
declare(strict_types=1);

namespace Blog\Tests\Unit;

use Blog\{Database, UserRepository};
use PDO;
use PHPUnit\Framework\TestCase;

final class UserRepositoryTest extends TestCase
{
    private PDO $pdo;
    private UserRepository $users;

    protected function setUp(): void
    {
        $this->pdo = Database::connect(':memory:');
        Database::install($this->pdo);
        $this->users = new UserRepository($this->pdo);
        $this->users->create('admin', 'correct horse');
    }

    public function testPasswordIsHashedNotStored(): void
    {
        $hash = $this->pdo->query("SELECT password_hash FROM user")->fetchColumn();
        $this->assertStringNotContainsString('correct horse', $hash);
        $this->assertTrue(password_verify('correct horse', $hash));
    }

    public function testAuthenticateWithRightPassword(): void
    {
        $user = $this->users->authenticate('admin', 'correct horse');
        $this->assertSame('admin', $user['username']);
        $this->assertIsInt($user['id']);
    }

    public function testUsernameIsCaseInsensitive(): void
    {
        $this->assertNotNull($this->users->authenticate('ADMIN', 'correct horse'));
    }

    public function testWrongPasswordAndUnknownUserBothFail(): void
    {
        $this->assertNull($this->users->authenticate('admin', 'Correct horse'));
        $this->assertNull($this->users->authenticate('nobody', 'correct horse'));
    }

    public function testDisabledUserCannotLogIn(): void
    {
        $this->pdo->exec('UPDATE user SET is_enabled = 0');
        $this->assertNull($this->users->authenticate('admin', 'correct horse'));
    }

    public function testShortPasswordIsRefused(): void
    {
        $this->expectException(\InvalidArgumentException::class);
        $this->users->create('bob', 'short');
    }

    public function testDuplicateUsernameIsRefused(): void
    {
        $this->expectException(\PDOException::class);
        $this->users->create('Admin', 'another password');
    }

    public function testOutdatedHashIsUpgradedOnLogin(): void
    {
        $weak = password_hash('correct horse', PASSWORD_BCRYPT, ['cost' => 4]);
        $this->pdo->prepare('UPDATE user SET password_hash = ?')->execute([$weak]);
        $this->assertNotNull($this->users->authenticate('admin', 'correct horse'));
        $stored = $this->pdo->query('SELECT password_hash FROM user')->fetchColumn();
        $this->assertNotSame($weak, $stored);
        $this->assertFalse(password_needs_rehash($stored, PASSWORD_DEFAULT));
    }
}
