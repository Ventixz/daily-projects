require "test_helper"

class UsersEditTest < ActionDispatch::IntegrationTest
  def setup
    @user = users(:michael)
    @other = users(:archer)
  end

  test "unsuccessful edit" do
    log_in_as(@user)
    get edit_user_path(@user)
    assert_template "users/edit"
    patch user_path(@user), params: { user: { name: "", email: "foo@invalid",
                                              password: "foo", password_confirmation: "bar" } }
    assert_response :unprocessable_content
    assert_select "div.alert-danger", /4 errors/
  end

  test "successful edit with friendly forwarding, blank password keeps the old one" do
    get edit_user_path(@user)
    log_in_as(@user)
    assert_redirected_to edit_user_url(@user)
    assert_nil session[:forwarding_url], "forwarding happens once"
    patch user_path(@user), params: { user: { name: "Foo Bar", email: "foo@bar.com",
                                              password: "", password_confirmation: "" } }
    assert_not flash.empty?
    assert_redirected_to @user
    @user.reload
    assert_equal "Foo Bar", @user.name
    assert_equal "foo@bar.com", @user.email
    assert @user.authenticate("password")
  end

  test "forwarding only remembers GET requests" do
    patch user_path(@user), params: { user: { name: "x" } }
    assert_nil session[:forwarding_url]
  end

  test "should redirect edit and update when not logged in" do
    get edit_user_path(@user)
    assert_redirected_to login_url
    patch user_path(@user), params: { user: { name: @user.name, email: @user.email } }
    assert_redirected_to login_url
  end

  test "should redirect edit and update when logged in as wrong user" do
    log_in_as(@other)
    get edit_user_path(@user)
    assert flash.empty?
    assert_redirected_to root_url
    patch user_path(@user), params: { user: { name: "Hacked", email: @user.email } }
    assert_redirected_to root_url
    assert_not_equal "Hacked", @user.reload.name
  end

  test "admin can't be set through a PATCH" do
    log_in_as(@other)
    patch user_path(@other), params: { user: { password: "", password_confirmation: "", admin: "1" } }
    assert_not @other.reload.admin?
  end
end
