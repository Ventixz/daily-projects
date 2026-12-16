require "test_helper"

class UserMailerTest < ActionMailer::TestCase
  test "account_activation" do
    user = users(:michael)
    user.activation_token = User.new_token
    mail = UserMailer.account_activation(user)
    assert_equal "Account activation", mail.subject
    assert_equal [user.email], mail.to
    assert_equal ["noreply@example.com"], mail.from
    [mail.text_part, mail.html_part].each do |part|
      body = part.decoded
      assert_match user.name, body
      assert_match user.activation_token, body
      assert_match CGI.escape(user.email), body
    end
  end

  test "password_reset" do
    user = users(:michael)
    user.reset_token = User.new_token
    mail = UserMailer.password_reset(user)
    assert_equal "Password reset", mail.subject
    assert_equal [user.email], mail.to
    body = mail.text_part.decoded
    assert_match user.reset_token, body
    assert_match CGI.escape(user.email), body
    assert_match "two hours", body
  end
end
