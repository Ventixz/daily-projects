require "test_helper"

class UsersIndexTest < ActionDispatch::IntegrationTest
  def setup
    @admin     = users(:michael)
    @non_admin = users(:archer)
  end

  test "index requires login" do
    get users_path
    assert_redirected_to login_url
  end

  test "index as admin including pagination and delete buttons" do
    log_in_as(@admin)
    get users_path
    assert_template "users/index"
    assert_select "nav.pagination", count: 1
    first_page = User.activated.order(:id).limit(30)
    first_page.each do |user|
      assert_select "a[href=?]", user_path(user), text: user.name
      unless user == @admin
        assert_select "form[action=?] input[name=_method][value=delete]", user_path(user)
      end
    end
    assert_difference "User.count", -1 do
      delete user_path(@non_admin)
    end
    assert_redirected_to users_url
  end

  test "pages clamp: junk, negative and past-the-end page numbers" do
    log_in_as(@admin)
    total = (User.activated.count / 30.0).ceil
    { "abc" => 1, "-3" => 1, "0" => 1, "999" => total }.each do |param, expected|
      get users_path(page: param)
      assert_response :success
      assert_select "nav.pagination .current", "Page #{expected} of #{total}"
    end
  end

  test "second page shows the rest" do
    log_in_as(@admin)
    get users_path(page: 2)
    User.activated.order(:id).offset(30).each do |user|
      assert_select "a[href=?]", user_path(user), text: user.name
    end
  end

  test "index as non-admin shows no delete buttons" do
    log_in_as(@non_admin)
    get users_path
    assert_select "ul.users input[name=_method][value=delete]", count: 0
  end

  test "destroy requires login and admin" do
    assert_no_difference "User.count" do
      delete user_path(@admin)
    end
    assert_redirected_to login_url

    log_in_as(@non_admin)
    assert_no_difference "User.count" do
      delete user_path(@admin)
    end
    assert_redirected_to root_url
  end

  test "an admin can't delete themselves" do
    log_in_as(@admin)
    assert_no_difference "User.count" do
      delete user_path(@admin)
    end
  end
end
