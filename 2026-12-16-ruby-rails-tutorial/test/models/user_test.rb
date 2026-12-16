require "test_helper"

class UserTest < ActiveSupport::TestCase
  def setup
    @user = User.new(name: "Example User", email: "user@example.com",
                     password: "foobarbaz", password_confirmation: "foobarbaz")
  end

  test "should be valid" do
    assert @user.valid?
  end

  test "name should be present and at most 50 characters" do
    @user.name = "     "
    assert_not @user.valid?
    @user.name = "a" * 51
    assert_not @user.valid?
    @user.name = "a" * 50
    assert @user.valid?
  end

  test "name whitespace is squished" do
    @user.name = "  Ada \n  Lovelace "
    assert_equal "Ada Lovelace", @user.name
  end

  test "email should be present and at most 255 characters" do
    @user.email = "   "
    assert_not @user.valid?
    @user.email = "a" * 244 + "@example.com"
    assert_not @user.valid?
  end

  test "email validation should accept valid addresses" do
    %w[user@example.com USER@foo.COM A_US-ER@foo.bar.org first.last@foo.jp alice+bob@baz.cn].each do |address|
      @user.email = address
      assert @user.valid?, "#{address.inspect} should be valid"
    end
  end

  test "email validation should reject invalid addresses" do
    %w[user@example,com user_at_foo.org user.name@example. foo@bar_baz.com foo@bar+baz.com foo@bar..com].each do |address|
      @user.email = address
      assert_not @user.valid?, "#{address.inspect} should be invalid"
    end
  end

  test "email addresses should be unique regardless of case" do
    duplicate = @user.dup
    @user.save!
    duplicate.email = @user.email.upcase
    assert_not duplicate.valid?
  end

  test "email addresses are saved lower-case and stripped" do
    @user.email = "  Foo@ExAMPle.CoM "
    @user.save!
    assert_equal "foo@example.com", @user.reload.email
  end

  test "the unique index catches a duplicate the validation misses" do
    @user.save!
    duplicate = @user.dup
    duplicate.email = @user.email
    assert_raises(ActiveRecord::RecordNotUnique) { duplicate.save!(validate: false) }
  end

  test "password should be present (nonblank)" do
    @user.password = @user.password_confirmation = " " * 8
    assert_not @user.valid?
  end

  test "password should have a minimum length of 8" do
    @user.password = @user.password_confirmation = "a" * 7
    assert_not @user.valid?
  end

  test "password longer than bcrypt's 72 bytes is refused rather than truncated" do
    @user.password = @user.password_confirmation = "a" * 73
    assert_not @user.valid?
  end

  test "admin and activated default to false" do
    @user.save!
    assert_not @user.admin?
    assert_not @user.activated?
  end

  test "creating a user makes an activation token whose digest is stored" do
    @user.save!
    assert @user.activation_token.present?
    assert_not_equal @user.activation_token, @user.activation_digest
    assert @user.authenticated?(:activation, @user.activation_token)
    assert_not @user.authenticated?(:activation, "wrong")
  end

  test "authenticated? returns false for a user with nil digest" do
    assert_not @user.authenticated?(:remember, "")
    assert_not @user.authenticated?(:remember, "anything")
  end

  test "authenticated? is false for a blank token even if a digest exists" do
    @user.save!
    @user.remember
    assert_not @user.authenticated?(:remember, nil)
    assert_not @user.authenticated?(:remember, "")
  end

  test "forget clears the remember digest" do
    @user.save!
    @user.remember
    assert @user.reload.remember_digest
    @user.forget
    assert_nil @user.reload.remember_digest
  end

  test "activate sets the flags and drops the activation digest" do
    @user.save!
    @user.activate
    @user.reload
    assert @user.activated?
    assert @user.activated_at
    assert_nil @user.activation_digest
  end

  test "password reset expires after two hours" do
    @user.save!
    @user.create_reset_digest
    assert_not @user.password_reset_expired?
    travel 2.hours + 1.second do
      assert @user.password_reset_expired?
    end
    @user.clear_reset_digest
    assert @user.password_reset_expired?
  end

  test "associated microposts should be destroyed" do
    @user.save!
    @user.microposts.create!(content: "Lorem ipsum")
    assert_difference "Micropost.count", -1 do
      @user.destroy
    end
  end

  test "should follow and unfollow a user" do
    michael = users(:michael)
    archer  = users(:archer)
    assert_not michael.following?(archer)
    michael.follow(archer)
    assert michael.following?(archer)
    assert archer.followers.include?(michael)
    michael.unfollow(archer)
    assert_not michael.following?(archer)
    # A user can't follow themselves.
    michael.follow(michael)
    assert_not michael.following?(michael)
  end

  test "following twice is harmless" do
    michael = users(:michael)
    archer  = users(:archer)
    michael.follow(archer)
    assert_no_difference "Relationship.count" do
      michael.follow(archer)
    end
  end

  test "destroying a user removes their relationships both ways" do
    michael = users(:michael)
    assert_difference "Relationship.count", -4 do
      michael.destroy
    end
  end

  test "feed should have the right posts" do
    michael = users(:michael)
    archer  = users(:archer)
    lana    = users(:lana)
    feed = michael.feed.to_a
    # Posts from a followed user.
    lana.microposts.each { |post| assert_includes feed, post }
    # Self-posts.
    michael.microposts.each { |post| assert_includes feed, post }
    # Posts from an unfollowed user.
    archer.microposts.each { |post| assert_not_includes feed, post }
  end

  test "feed has no duplicates and is newest first" do
    feed = users(:michael).feed.to_a
    assert_equal feed.uniq, feed
    assert_equal feed.sort_by { |p| [-p.created_at.to_f, -p.id] }, feed
  end

  test "feed uses a subselect, not a list of ids" do
    sql = users(:michael).feed.to_sql
    assert_match(/IN \(SELECT "relationships"."followed_id"/, sql)
  end
end
