require "test_helper"

class LikeTest < ActiveSupport::TestCase
  setup do
    @post = create_post(users(:ada))
    @grace = users(:grace)
  end

  test "keeps the post's like counter in step" do
    like = @post.likes.create!(user: @grace)
    assert_equal 1, @post.reload.likes_count
    like.destroy!
    assert_equal 0, @post.reload.likes_count
  end

  test "a user can like a post only once" do
    @post.likes.create!(user: @grace)
    assert_not @post.likes.build(user: @grace).valid?
  end

  test "the unique index catches a duplicate that skips validation" do
    @post.likes.create!(user: @grace)
    assert_raises(ActiveRecord::RecordNotUnique) do
      Like.new(post: @post, user: @grace).save!(validate: false)
    end
  end
end
