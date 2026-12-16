require "test_helper"

class UsersProfileTest < ActionDispatch::IntegrationTest
  include ApplicationHelper

  def setup
    @user = users(:michael)
  end

  test "profile display" do
    get user_path(@user)
    assert_template "users/show"
    assert_select "title", full_title(@user.name)
    assert_select "h1", text: @user.name
    assert_select "h1 > img.gravatar"
    assert_match @user.microposts.count.to_s, response.body
    assert_select "nav.pagination", count: 1
    @user.microposts.limit(30).each do |micropost|
      assert_match CGI.escapeHTML(micropost.content), response.body
    end
  end

  test "unknown user is a 404" do
    get user_path(id: 0)
    assert_response :not_found
  end
end
