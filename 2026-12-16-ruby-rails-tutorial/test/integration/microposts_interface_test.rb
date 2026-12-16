require "test_helper"

class MicropostsInterfaceTest < ActionDispatch::IntegrationTest
  def setup
    @user = users(:michael)
  end

  test "create and destroy require login" do
    assert_no_difference "Micropost.count" do
      post microposts_path, params: { micropost: { content: "Lorem ipsum" } }
    end
    assert_redirected_to login_url
    assert_no_difference "Micropost.count" do
      delete micropost_path(microposts(:orange))
    end
    assert_redirected_to login_url
  end

  test "home page shows the form, feed and pagination" do
    log_in_as(@user)
    get root_path
    assert_select "textarea[name=?]", "micropost[content]"
    assert_select "input[type=file][name=?]", "micropost[image]"
    assert_select "nav.pagination"
    assert_select "ol.microposts li", count: 30
  end

  test "invalid post re-renders home with errors and the feed" do
    log_in_as(@user)
    assert_no_difference "Micropost.count" do
      post microposts_path, params: { micropost: { content: "" } }
    end
    assert_response :unprocessable_content
    assert_select "div#error_explanation"
    assert_select "ol.microposts li", count: 30
  end

  test "valid post with an image" do
    log_in_as(@user)
    content = "This micropost really ties the room together"
    image = fixture_file_upload("kitten.png", "image/png")
    assert_difference "Micropost.count", 1 do
      post microposts_path, params: { micropost: { content: content, image: image } }
    end
    assert_redirected_to root_url
    follow_redirect!
    assert_match content, response.body
    assert Micropost.first.image.attached?
    assert_select "ol.microposts li span.content img"
  end

  test "an uploaded text file posing as a PNG is refused" do
    log_in_as(@user)
    fake = fixture_file_upload("notes.png", "image/png")
    assert_no_difference ["Micropost.count", "ActiveStorage::Attachment.count"] do
      post microposts_path, params: { micropost: { content: "hi", image: fake } }
    end
    assert_response :unprocessable_content
    assert_select "#error_explanation li", /JPEG, GIF, PNG or WebP/
  end

  test "content is escaped on output" do
    log_in_as(@user)
    post microposts_path, params: { micropost: { content: "<script>alert(1)</script>" } }
    follow_redirect!
    assert_not_includes response.body, "<script>alert(1)</script>"
    assert_includes response.body, "&lt;script&gt;alert(1)&lt;/script&gt;"
  end

  test "can delete own post but not someone else's" do
    log_in_as(@user)
    get root_path
    assert_select "form[action=?] input[name=_method][value=delete]", micropost_path(microposts(:most_recent))
    assert_difference "Micropost.count", -1 do
      delete micropost_path(microposts(:most_recent))
    end
    assert_no_difference "Micropost.count" do
      delete micropost_path(microposts(:ants))
    end
    assert_redirected_to root_url
  end

  test "no delete buttons on another user's profile" do
    log_in_as(@user)
    get user_path(users(:archer))
    assert_select "form[action^='/microposts/']", count: 0
  end

  test "sidebar micropost count" do
    log_in_as(@user)
    get root_path
    assert_match "#{@user.microposts.count} microposts", response.body
    other = users(:malory)
    log_in_as(other)
    get root_path
    assert_match "0 microposts", response.body
    other.microposts.create!(content: "A micropost")
    get root_path
    assert_match "1 micropost", response.body
  end
end
