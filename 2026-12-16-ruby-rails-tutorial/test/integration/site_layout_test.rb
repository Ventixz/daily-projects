require "test_helper"

class SiteLayoutTest < ActionDispatch::IntegrationTest
  test "layout links when logged out" do
    get root_path
    assert_template "static_pages/home"
    assert_select "a[href=?]", root_path, count: 2
    %w[/help /about /contact /login /signup].each { |path| assert_select "a[href=?]", path }
    assert_select "a[href=?]", users_path, count: 0
  end

  test "layout links when logged in" do
    log_in_as(users(:michael))
    get root_path
    assert_select "a[href=?]", users_path
    assert_select "a[href=?]", user_path(users(:michael))
    assert_select "a[href=?]", edit_user_path(users(:michael))
    assert_select "form[action=?] input[name=_method][value=delete]", logout_path
    assert_select "a[href=?]", login_path, count: 0
  end
end
