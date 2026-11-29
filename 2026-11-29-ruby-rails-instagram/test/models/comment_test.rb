require "test_helper"

class CommentTest < ActiveSupport::TestCase
  setup do
    @ada, @grace = users(:ada), users(:grace)
    @post = create_post(@ada)
  end

  test "strips and requires a body of at most 500 characters" do
    assert_not @post.comments.build(user: @grace, body: "   ").valid?
    assert_not @post.comments.build(user: @grace, body: "x" * 501).valid?
    assert_equal "hi", @post.comments.create!(user: @grace, body: "  hi  ").body
  end

  test "keeps the post's comment counter in step" do
    @post.comments.create!(user: @grace, body: "one")
    assert_equal 1, @post.reload.comments_count
  end

  test "author and post owner may remove a comment, nobody else" do
    comment = @post.comments.create!(user: @grace, body: "hello")
    stranger = User.create!(email_address: "s@example.com", username: "stranger", password: "password1")
    assert comment.removable_by?(@grace)
    assert comment.removable_by?(@ada)
    assert_not comment.removable_by?(stranger)
    assert_not comment.removable_by?(nil)
  end
end
