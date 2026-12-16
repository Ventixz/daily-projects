require "test_helper"

class SessionsHelperTest < ActiveSupport::TestCase
  # Just enough of a controller to drive redirect_back_or directly.
  class FakeController
    include SessionsHelper
    attr_reader :session, :redirected_to

    def initialize(forwarding_url) = @session = { forwarding_url: forwarding_url }
    def redirect_to(url) = @redirected_to = url
  end

  def redirect_for(stored)
    FakeController.new(stored).tap { |c| c.redirect_back_or("/fallback") }.redirected_to
  end

  test "returns to the stored page's path" do
    assert_equal "/users/1/edit?tab=a", redirect_for("http://www.example.com/users/1/edit?tab=a")
  end

  test "drops the host, so a tampered value can't leave the site" do
    assert_equal "/steal", redirect_for("https://evil.example/steal")
  end

  test "protocol-relative and junk values fall back to the default" do
    assert_equal "/fallback", redirect_for("//evil.example/x")
    assert_equal "/fallback", redirect_for("http://a b")
    assert_equal "/fallback", redirect_for(nil)
  end

  test "the stored URL is used only once" do
    c = FakeController.new("http://www.example.com/help")
    c.redirect_back_or("/fallback")
    c.redirect_back_or("/fallback")
    assert_equal "/fallback", c.redirected_to
  end
end
