require "test_helper"

class RelationshipTest < ActiveSupport::TestCase
  def setup
    @relationship = Relationship.new(follower_id: users(:michael).id, followed_id: users(:archer).id)
  end

  test "should be valid" do
    assert @relationship.valid?
  end

  test "should require a follower_id and a followed_id" do
    @relationship.follower_id = nil
    assert_not @relationship.valid?
    @relationship.follower_id = users(:michael).id
    @relationship.followed_id = nil
    assert_not @relationship.valid?
  end

  test "should not allow following oneself" do
    @relationship.followed_id = @relationship.follower_id
    assert_not @relationship.valid?
  end

  test "the database refuses self-follows and duplicates even without validations" do
    self_follow = Relationship.new(follower_id: users(:archer).id, followed_id: users(:archer).id)
    assert_raises(ActiveRecord::StatementInvalid) { self_follow.save!(validate: false) }
    @relationship.save!
    assert_raises(ActiveRecord::RecordNotUnique) { @relationship.dup.save!(validate: false) }
  end
end
