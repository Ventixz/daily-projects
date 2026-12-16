require "test_helper"

class UsersSignupTest < ActionDispatch::IntegrationTest
  def setup
    ActionMailer::Base.deliveries.clear
  end

  def sign_up(email: "user@example.com", password: "password", confirmation: password)
    post users_path, params: { user: { name: "Example User", email: email,
                                       password: password, password_confirmation: confirmation } }
  end

  test "invalid signup information" do
    get signup_path
    assert_select "form[action=?]", users_path
    assert_no_difference "User.count" do
      post users_path, params: { user: { name: "", email: "user@invalid",
                                         password: "foo", password_confirmation: "bar" } }
    end
    assert_response :unprocessable_content
    assert_template "users/new"
    assert_select "div#error_explanation"
    assert_select "div.alert-danger", /4 errors/
  end

  test "a taken email (any case) is refused" do
    assert_no_difference "User.count" do
      sign_up(email: "MICHAEL@example.com")
    end
    assert_select "li", "Email has already been taken"
  end

  test "admin can't be set through signup" do
    post users_path, params: { user: { name: "Sneaky", email: "sneaky@example.com",
                                       password: "password", password_confirmation: "password", admin: "1" } }
    assert_not User.find_by(email: "sneaky@example.com").admin?
  end

  test "valid signup sends one activation email and doesn't log in" do
    assert_difference "User.count", 1 do
      sign_up
    end
    assert_equal 1, ActionMailer::Base.deliveries.size
    assert_redirected_to root_url
    follow_redirect!
    assert_select "div.alert-info", /check your email/
    assert_not is_logged_in?
    assert_not User.last.activated?
  end

  test "account activation" do
    sign_up
    user = User.find_by!(email: "user@example.com")
    link = link_from_last_email
    token = link[%r{/account_activations/([^/]+)/edit}, 1]

    # Can't log in before activation.
    log_in_as(user)
    assert_not is_logged_in?
    assert_redirected_to root_url

    # Invalid token, then right token wrong email: both refused.
    get edit_account_activation_path("invalid token", email: user.email)
    assert_not is_logged_in?
    get edit_account_activation_path(token, email: "wrong")
    assert_not is_logged_in?

    # The emailed link works once.
    get link
    assert user.reload.activated?
    assert_redirected_to user
    follow_redirect!
    assert_template "users/show"
    assert is_logged_in?
    assert_nil user.activation_digest

    delete logout_path
    get link
    assert_not is_logged_in?
    assert_equal "Invalid activation link", flash[:danger]
  end

  test "unactivated users are hidden from show and index" do
    log_in_as(users(:michael))
    get user_path(users(:inactive))
    assert_response :not_found
    get users_path(page: 1)
    assert_select "a[href=?]", user_path(users(:inactive)), count: 0
  end
end
