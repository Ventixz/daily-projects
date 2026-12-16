require "test_helper"

class StaticPagesControllerTest < ActionDispatch::IntegrationTest
  BASE = "Ruby on Rails Tutorial Sample App"

  test "should get home" do
    get root_path
    assert_response :success
    assert_select "title", BASE
  end

  { help: "Help", about: "About", contact: "Contact" }.each do |page, title|
    test "should get #{page}" do
      get public_send("#{page}_path")
      assert_response :success
      assert_select "title", "#{title} | #{BASE}"
    end
  end
end
