require "test_helper"

class FollowingTest < ActionDispatch::IntegrationTest
  def setup
    @user  = users(:michael)
    @other = users(:archer)
    log_in_as(@user)
  end

  test "following page" do
    get following_user_path(@user)
    assert_response :success
    assert_not @user.following.empty?
    assert_match @user.following.count.to_s, response.body
    @user.following.each { |user| assert_select "a[href=?]", user_path(user) }
  end

  test "followers page" do
    get followers_user_path(@user)
    assert_not @user.followers.empty?
    @user.followers.each { |user| assert_select "a[href=?]", user_path(user) }
  end

  test "follow and unfollow buttons" do
    get user_path(@other)
    assert_select "#follow_form button[type=submit]", text: "Follow"
    assert_difference "@user.following.count", 1 do
      post relationships_path, params: { followed_id: @other.id }
    end
    assert_redirected_to @other
    follow_redirect!
    assert_select "#follow_form button[type=submit]", text: "Unfollow"
    assert_select "strong#followers", @other.followers.count.to_s

    assert_difference "@user.following.count", -1 do
      delete relationship_path(@other)
    end
    # Unfollowing twice (double click) is harmless.
    assert_no_difference "@user.following.count" do
      delete relationship_path(@other)
    end
  end

  test "following twice (double click) makes one relationship" do
    assert_difference "Relationship.count", 1 do
      2.times { post relationships_path, params: { followed_id: @other.id } }
    end
  end

  test "no follow button on your own profile" do
    get user_path(@user)
    assert_select "#follow_form", count: 0
  end

  test "can't follow an inactive user" do
    assert_no_difference "Relationship.count" do
      post relationships_path, params: { followed_id: users(:inactive).id }
    end
    assert_response :not_found
  end

  test "following pages and relationship changes require login" do
    delete logout_path
    get following_user_path(@user)
    assert_redirected_to login_url
    get followers_user_path(@user)
    assert_redirected_to login_url
    assert_no_difference "Relationship.count" do
      post relationships_path, params: { followed_id: @other.id }
    end
    assert_redirected_to login_url
    assert_no_difference "Relationship.count" do
      delete relationship_path(users(:lana))
    end
    assert_redirected_to login_url
  end

  test "feed on home page" do
    get root_path
    @user.feed.limit(30).each do |micropost|
      assert_match CGI.escapeHTML(micropost.content), response.body
    end
  end
end
