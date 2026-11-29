require "test_helper"

class UserTest < ActiveSupport::TestCase
  def build(**attrs)
    User.new({ email_address: "new@example.com", username: "newbie", password: "longenough" }.merge(attrs))
  end

  test "normalizes email and username" do
    user = build(email_address: " DOWNCASED@EXAMPLE.COM ", username: " @Ada_L ")
    assert_equal "downcased@example.com", user.email_address
    assert_equal "ada_l", user.username
  end

  test "usernames are unique regardless of case" do
    user = build(username: "ADA")
    assert_not user.valid?
    assert_includes user.errors[:username], "has already been taken"
  end

  test "rejects badly formed and reserved usernames" do
    ["", "has space", ".leading", "trailing.", "semi;colon", "a" * 31, "admin", "new"].each do |name|
      assert_not build(username: name).valid?, "expected #{name.inspect} to be invalid"
    end
    %w[ada.lovelace x grace_h 1999].each do |name|
      assert build(username: name).valid?, "expected #{name.inspect} to be valid"
    end
  end

  test "requires a password of at least 8 characters" do
    assert_not build(password: "short").valid?
  end

  test "uses the username in URLs" do
    assert_equal "ada", users(:ada).to_param
  end

  test "destroying a user removes their posts, comments and likes" do
    ada, grace = users(:ada), users(:grace)
    post = create_post(grace)
    create_post(ada).comments.create!(user: grace, body: "nice")
    post.likes.create!(user: ada)
    post.comments.create!(user: ada, body: "wow")

    ada.destroy!
    assert_equal 0, Post.where(user: ada).count
    assert_equal 0, post.reload.likes_count
    assert_equal 0, post.comments_count
    assert_equal 0, Comment.count
  end
end
