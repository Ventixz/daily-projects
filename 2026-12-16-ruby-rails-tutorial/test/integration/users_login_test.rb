require "test_helper"

class UsersLoginTest < ActionDispatch::IntegrationTest
  def setup
    @user = users(:michael)
  end

  test "login with valid email/invalid password" do
    get login_path
    assert_template "sessions/new"
    log_in_as(@user, password: "invalid")
    assert_not is_logged_in?
    assert_response :unprocessable_content
    assert_template "sessions/new"
    assert_not flash.empty?
    get root_path
    assert flash.empty?, "flash.now must not survive to the next request"
  end

  test "unknown email gets the same message as a wrong password" do
    post login_path, params: { session: { email: "nobody@example.com", password: "password" } }
    assert_response :unprocessable_content
    assert_equal "Invalid email/password combination", flash[:danger]
  end

  test "missing or odd-shaped params don't crash" do
    post login_path, params: {}
    assert_response :unprocessable_content
    post login_path, params: { session: { email: ["a"], password: { x: 1 } } }
    assert_response :unprocessable_content
  end

  test "login with valid information followed by logout" do
    log_in_as(@user)
    assert is_logged_in?
    assert_redirected_to @user
    follow_redirect!
    assert_template "users/show"
    assert_select "a[href=?]", login_path, count: 0
    assert_select "a[href=?]", user_path(@user)

    delete logout_path
    assert_not is_logged_in?
    assert_redirected_to root_url
    # Simulate logging out in a second window.
    delete logout_path
    assert_redirected_to root_url
    follow_redirect!
    assert_select "a[href=?]", login_path
  end

  test "login replaces the session id but keeps the forwarding URL" do
    # A protected page stores the forwarding URL, which gives the
    # logged-out visitor a real session (and session id) to fixate.
    get edit_user_path(@user)
    before = session.id.to_s
    assert before.present?
    log_in_as(@user)
    assert_not_equal before, session.id.to_s
    assert_redirected_to edit_user_url(@user)
  end

  test "login with remembering" do
    log_in_as(@user, remember_me: "1")
    assert cookies[:remember_token].present?
    assert @user.reload.authenticated?(:remember, cookies[:remember_token])
  end

  test "login without remembering clears an old cookie" do
    log_in_as(@user, remember_me: "1")
    log_in_as(@user, remember_me: "0")
    assert cookies[:remember_token].blank?
  end

  test "the remember cookie logs a fresh browser back in" do
    log_in_as(@user, remember_me: "1")
    remembered = cookies.to_hash.slice("user_id", "remember_token")

    open_session do |browser|
      remembered.each { |k, v| browser.cookies[k] = v }
      browser.get root_path
      browser.assert_select "form[action=?]", logout_path
      assert_equal @user.id, browser.session[:user_id]
    end
  end

  test "a forged remember token doesn't log anyone in" do
    log_in_as(@user, remember_me: "1")
    user_id_cookie = cookies[:user_id]
    open_session do |browser|
      browser.cookies[:user_id] = user_id_cookie
      browser.cookies[:remember_token] = "forged"
      browser.get root_path
      assert_nil browser.session[:user_id]
      browser.assert_select "a[href=?]", login_path
    end
  end

  test "logout ends a copied session in another browser too" do
    log_in_as(@user, remember_me: "0")
    stolen = cookies.to_hash

    open_session do |thief|
      stolen.each { |k, v| thief.cookies[k] = v }
      thief.get edit_user_path(@user)
      thief.assert_response :success, "the copied cookie works while the user is logged in"
    end

    delete logout_path

    open_session do |thief|
      stolen.each { |k, v| thief.cookies[k] = v }
      thief.get edit_user_path(@user)
      thief.assert_redirected_to login_url
    end
  end

  test "login attempts are rate limited" do
    10.times { log_in_as(@user, password: "wrong") }
    log_in_as(@user)
    assert_redirected_to login_url
    assert_not is_logged_in?
    assert_match(/Too many login attempts/, flash[:danger])
  end
end
