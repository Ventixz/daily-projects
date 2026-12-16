require "test_helper"

class PasswordResetsTest < ActionDispatch::IntegrationTest
  def setup
    ActionMailer::Base.deliveries.clear
    @user = users(:michael)
  end

  def request_reset(email = @user.email)
    post password_resets_path, params: { password_reset: { email: email } }
  end

  def reset_link
    request_reset
    link_from_last_email
  end

  test "the reply is the same for known and unknown emails" do
    request_reset("nobody@example.com")
    unknown = flash[:info]
    assert_redirected_to root_url
    assert_empty ActionMailer::Base.deliveries

    request_reset
    assert_equal unknown, flash[:info]
    assert_equal 1, ActionMailer::Base.deliveries.size
  end

  test "email lookup ignores case and surrounding spaces" do
    request_reset("  MICHAEL@example.com ")
    assert_equal 1, ActionMailer::Base.deliveries.size
  end

  test "inactive users get no reset email" do
    request_reset(users(:inactive).email)
    assert_empty ActionMailer::Base.deliveries
  end

  test "requesting a reset stores only a digest" do
    request_reset
    @user.reload
    token = link_from_last_email[%r{/password_resets/([^/]+)/edit}, 1]
    assert @user.reset_digest.present?
    assert_not_equal token, @user.reset_digest
  end

  test "the link opens the form with the email hidden" do
    get reset_link
    assert_template "password_resets/edit"
    assert_select "input[name=email][type=hidden][value=?]", @user.email
  end

  test "wrong token, wrong email or inactive user is refused" do
    link = reset_link
    token = link[%r{/password_resets/([^/]+)/edit}, 1]
    get edit_password_reset_path("wrong", email: @user.email)
    assert_redirected_to root_url
    get edit_password_reset_path(token, email: "")
    assert_redirected_to root_url
    @user.update_column(:activated, false)
    get link
    assert_redirected_to root_url
  end

  test "mismatched or blank passwords are refused" do
    token = reset_link[%r{/password_resets/([^/]+)/edit}, 1]
    patch password_reset_path(token), params: { email: @user.email,
      user: { password: "foobazzz", password_confirmation: "barquuxx" } }
    assert_select "div#error_explanation"
    patch password_reset_path(token), params: { email: @user.email,
      user: { password: "", password_confirmation: "" } }
    assert_select "div#error_explanation", /can't be empty/
    assert @user.reload.authenticate("password")
  end

  test "a valid reset logs in, is single-use and ends old remember cookies" do
    # Someone else holds a remember-me cookie for this account.
    open_session do |other|
      other.post login_path, params: { session: { email: @user.email, password: "password", remember_me: "1" } }
      @other = other
    end
    old_cookies = @other.cookies.to_hash

    token = reset_link[%r{/password_resets/([^/]+)/edit}, 1]
    patch password_reset_path(token), params: { email: @user.email,
      user: { password: "new-password", password_confirmation: "new-password" } }
    assert is_logged_in?
    assert_redirected_to @user
    @user.reload
    assert @user.authenticate("new-password")
    assert_nil @user.reset_digest

    # The other browser's old cookies no longer work. (Checked before this
    # session logs out, since logging out would end them anyway.)
    open_session do |stale|
      old_cookies.each { |k, v| stale.cookies[k] = v }
      stale.get edit_user_path(@user)
      stale.assert_redirected_to login_url
    end

    # Single use.
    delete logout_path
    patch password_reset_path(token), params: { email: @user.email,
      user: { password: "third-password", password_confirmation: "third-password" } }
    assert_redirected_to root_url
    assert @user.reload.authenticate("new-password")
  end

  test "expired token" do
    token = reset_link[%r{/password_resets/([^/]+)/edit}, 1]
    travel 2.hours + 1.minute do
      patch password_reset_path(token), params: { email: @user.email,
        user: { password: "foobarbaz", password_confirmation: "foobarbaz" } }
      assert_redirected_to new_password_reset_url
      follow_redirect!
      assert_match(/expired/i, response.body)
    end
  end
end
