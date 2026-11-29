require "test_helper"

class PostTest < ActiveSupport::TestCase
  setup { @ada = users(:ada) }

  test "requires an image" do
    post = @ada.posts.build(caption: "no photo")
    assert_not post.valid?
    assert_includes post.errors[:image], "can't be blank"
  end

  test "accepts PNG and JPEG uploads" do
    assert create_post(@ada, file: "photo.png").persisted?
    assert create_post(@ada, file: "photo.jpg").persisted?
  end

  test "rejects a non-image even when it is named .jpg" do
    post = @ada.posts.build(image: { io: file_fixture("not_an_image.jpg").open,
                                     filename: "cat.jpg", content_type: "image/jpeg" })
    assert_not post.valid?
    assert_includes post.errors[:image], "must be a JPEG, PNG, GIF or WebP image"
  end

  test "rejects oversized images" do
    post = @ada.posts.build(image: { io: file_fixture("photo.png").open, filename: "p.png" })
    post.image.blob.byte_size = 11.megabytes
    assert_not post.valid?
    assert_includes post.errors[:image], "must be smaller than 10 MB"
  end

  test "caps captions at 2200 characters" do
    post = @ada.posts.build(caption: "x" * 2201, image: { io: file_fixture("photo.png").open, filename: "p.png" })
    assert_not post.valid?
  end

  test "extracts hashtags at word boundaries, case-insensitively, without duplicates" do
    text = "Sunset #Beach #beach #golden_hour c#sharp ##double email@x.com #日本 &#39; end#"
    assert_equal %w[beach golden_hour 日本], Post.hashtags_in(text)
  end

  test "saving a caption creates and links tags, editing it re-syncs them" do
    post = create_post(@ada, caption: "#sea and #sky")
    assert_equal %w[sea sky], post.tags.pluck(:name).sort

    post.update!(caption: "only #sky now, plus #Clouds")
    assert_equal %w[clouds sky], post.reload.tags.pluck(:name).sort
    assert Tag.exists?(name: "sea"), "old tags stay; they may label other posts"
  end

  test "two posts share one tag row" do
    create_post(@ada, caption: "#cats")
    create_post(users(:grace), caption: "more #CATS")
    assert_equal 1, Tag.where(name: "cats").count
    assert_equal 2, Tag.find_by(name: "cats").posts.count
  end

  test "keyset pagination walks every post once, newest first, while new posts arrive" do
    posts = 5.times.map { |i| create_post(@ada, caption: "p#{i}") }
    page1, cursor = Post.page_before(nil, per: 2)
    assert_equal posts.last(2).reverse.map(&:id), page1.map(&:id)

    create_post(@ada, caption: "arrives mid-scroll") # would shift an OFFSET-based page 2

    page2, cursor = Post.page_before(cursor, per: 2)
    page3, cursor = Post.page_before(cursor, per: 2)
    assert_nil cursor
    seen = (page1 + page2 + page3).map(&:id)
    assert_equal posts.reverse.map(&:id), seen
  end

  test "page_before reports no next page when the last page is exactly full" do
    2.times { create_post(@ada) }
    rows, cursor = Post.page_before(nil, per: 2)
    assert_equal 2, rows.size
    assert_nil cursor
  end

  test "generates feed and thumbnail variants" do
    post = create_post(@ada, file: "photo.jpg")
    thumb = Vips::Image.new_from_buffer(post.image.variant(:thumb).processed.download, "")
    feed = Vips::Image.new_from_buffer(post.image.variant(:feed).processed.download, "")
    assert_equal [320, 320], [thumb.width, thumb.height], "thumbnails are cropped square"
    assert_equal [64, 48], [feed.width, feed.height], "feed images are never upscaled"
  end
end
