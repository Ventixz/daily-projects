require "test_helper"

class PhotogramFlowTest < ActionDispatch::IntegrationTest
  setup do
    @ada, @grace = users(:ada), users(:grace)
  end

  test "sign up, share a photo, see it in the feed and on the profile" do
    post registration_path, params: { user: { username: "Linus", email_address: "linus@example.com",
                                              password: "penguins!", password_confirmation: "penguins!" } }
    assert_redirected_to root_path
    assert cookies[:session_id].present?, "signing up also signs you in"

    post posts_path, params: { post: { image: photo, caption: "First! #hello @ada" } }
    shared = Post.last
    assert_redirected_to post_path(shared)
    assert_equal "linus", shared.user.username

    get root_path
    assert_select "article#post_#{shared.id}"
    assert_select "a.hashtag[href=?]", tag_path("hello"), text: "#hello"
    assert_select "a.mention[href=?]", user_profile_path("ada"), text: "@ada"

    get user_profile_path("linus")
    assert_select "h1", "@linus"
    assert_select ".grid__cell", 1
  end

  test "sign up with a taken username re-renders the form with errors" do
    post registration_path, params: { user: { username: "ADA", email_address: "x@example.com",
                                              password: "password1", password_confirmation: "password1" } }
    assert_response :unprocessable_entity
    assert_select ".errors li", /Username has already been taken/
  end

  test "guests can browse but must sign in to post, like or comment" do
    p = create_post(@ada, caption: "public")
    get root_path
    assert_response :success
    get post_path(p)
    assert_response :success
    assert_select "a[href=?]", new_session_path, text: "Sign in"

    get new_post_path
    assert_redirected_to new_session_path
    post post_like_path(p)
    assert_redirected_to new_session_path
    post post_comments_path(p), params: { comment: { body: "hi" } }
    assert_redirected_to new_session_path
    assert_equal 0, p.reload.likes_count + p.comments_count
  end

  test "an invalid upload is rejected and nothing is stored" do
    sign_in_as @ada
    assert_no_difference -> { Post.count } do
      assert_no_difference -> { ActiveStorage::Blob.count } do
        post posts_path, params: { post: { image: photo("not_an_image.jpg", "image/jpeg"), caption: "sneaky" } }
      end
    end
    assert_response :unprocessable_entity
    assert_select ".errors li", /must be a JPEG, PNG, GIF or WebP image/
  end

  test "liking is idempotent and unliking removes it" do
    p = create_post(@ada)
    sign_in_as @grace

    2.times { post post_like_path(p) }
    assert_equal 1, p.reload.likes_count

    get post_path(p)
    assert_select "button.heart--on[aria-label=Unlike]"
    assert_select ".likes strong", "1 like"

    delete post_like_path(p)
    assert_equal 0, p.reload.likes_count
    delete post_like_path(p) # unliking twice is harmless too
    assert_equal 0, p.reload.likes_count
  end

  test "the feed marks only the posts I liked" do
    liked = create_post(@ada)
    other = create_post(@ada)
    liked.likes.create!(user: @grace)
    sign_in_as @grace
    get root_path
    assert_select "#post_#{liked.id} button.heart--on"
    assert_select "#post_#{other.id} button.heart--on", 0
  end

  test "commenting, and who may delete a comment" do
    p = create_post(@ada)
    sign_in_as @grace
    post post_comments_path(p), params: { comment: { body: "Lovely <b>light</b>" } }
    c = Comment.last
    assert_redirected_to post_path(p, anchor: "comment-#{c.id}")

    get post_path(p)
    assert_select "#comment-#{c.id}", /Lovely <b>light<\/b>/ # escaped, shown as text
    assert_select "#comment-#{c.id} b", 0

    post post_comments_path(p), params: { comment: { body: "  " } }
    assert_response :unprocessable_entity

    stranger = User.create!(email_address: "s@example.com", username: "stranger", password: "password1")
    sign_in_as stranger
    delete post_comment_path(p, c)
    assert_response :forbidden

    sign_in_as @ada # the post owner can moderate
    delete post_comment_path(p, c)
    assert_redirected_to post_path(p)
    assert_equal 0, p.reload.comments_count
  end

  test "only the owner can delete a post" do
    p = create_post(@ada)
    sign_in_as @grace
    delete post_path(p)
    assert_response :not_found
    assert Post.exists?(p.id)

    sign_in_as @ada
    delete post_path(p)
    assert_redirected_to user_profile_path(@ada)
    assert_not Post.exists?(p.id)
  end

  test "captions are escaped even around links" do
    create_post(@ada, caption: "<script>alert(1)</script> #safe")
    get root_path
    assert_select "script", 0
    assert_includes response.body, "&lt;script&gt;alert(1)&lt;/script&gt;"
    assert_select "a.hashtag", "#safe"
  end

  test "tag pages list tagged posts, case-insensitively" do
    tagged = create_post(@ada, caption: "#Sunset")
    create_post(@ada, caption: "untagged")
    get tag_path("SUNSET")
    assert_response :success
    assert_select "h1", "#sunset"
    assert_select ".grid__cell", 1
    assert_select "a[href=?]", post_path(tagged)

    get tag_path("nope")
    assert_response :not_found
  end

  test "the feed pages with an older-posts cursor" do
    posts = (Post::PER_PAGE + 2).times.map { |i| create_post(@ada, caption: "n#{i}") }
    get root_path
    assert_select "article.card", Post::PER_PAGE
    assert_select "a[rel=next][href=?]", root_path(before: posts[2].id)

    get root_path(before: posts[2].id)
    assert_select "article.card", 2
    assert_select "a[rel=next]", 0
  end

  test "profiles resolve usernames with dots and 404 for unknown ones" do
    @grace.update!(username: "grace.hopper")
    get "/u/grace.hopper"
    assert_response :success
    assert_select "h1", "@grace.hopper"
    get "/u/GRACE.HOPPER"
    assert_response :success
    get "/u/nobody"
    assert_response :not_found
  end

  test "editing my profile; a rejected username does not leak into the nav" do
    sign_in_as @ada
    get edit_profile_path
    assert_response :success

    patch profile_path, params: { user: { username: "grace", bio: "x" } }
    assert_response :unprocessable_entity
    assert_select "header .me[href=?]", user_profile_path("ada")

    patch profile_path, params: { user: { username: "countess", bio: "Notes on the engine", avatar: photo } }
    assert_redirected_to user_profile_path("countess")
    @ada.reload
    assert_equal "countess", @ada.username
    assert @ada.avatar.attached?
    follow_redirect!
    assert_select ".bio", "Notes on the engine"
    assert_select "img.avatar"
  end

  test "sign in and sign out" do
    post session_path, params: { email_address: "ADA@example.com", password: "password" }
    assert_redirected_to root_path
    get root_path
    assert_select "header .me", /@ada/
    delete session_path
    get root_path
    assert_select "header a", "Sign in"
  end
end
