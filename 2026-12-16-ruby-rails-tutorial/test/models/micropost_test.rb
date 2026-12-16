require "test_helper"

class MicropostTest < ActiveSupport::TestCase
  def setup
    @user = users(:michael)
    @micropost = @user.microposts.build(content: "Lorem ipsum")
  end

  def attach(name, content_type)
    @micropost.image.attach(io: file_fixture(name).open, filename: name, content_type: content_type)
  end

  test "should be valid" do
    assert @micropost.valid?
  end

  test "user id should be present" do
    @micropost.user_id = nil
    assert_not @micropost.valid?
  end

  test "content should be present and at most 140 characters" do
    @micropost.content = "   "
    assert_not @micropost.valid?
    @micropost.content = "a" * 141
    assert_not @micropost.valid?
    @micropost.content = "a" * 140
    assert @micropost.valid?
  end

  test "content is stripped before the length check" do
    @micropost.content = "  " + "a" * 140 + "  \n"
    assert @micropost.valid?
  end

  test "order should be most recent first" do
    assert_equal microposts(:most_recent), Micropost.first
  end

  test "a real PNG is accepted" do
    attach("kitten.png", "image/png")
    assert @micropost.valid?, @micropost.errors.full_messages.inspect
  end

  test "a text file named .png and claiming image/png is refused" do
    attach("notes.png", "image/png")
    assert_not @micropost.valid?
    assert_includes @micropost.errors[:image], "must be a JPEG, GIF, PNG or WebP image"
  end

  test "a Windows executable named .png is refused" do
    attach("program.png", "image/png")
    assert_not @micropost.valid?
  end

  test "images over 5 MB are refused" do
    @micropost.image.attach(io: StringIO.new("\x89PNG\r\n\x1a\n".b + "\0".b * (5.megabytes + 1)),
                            filename: "huge.png", content_type: "image/png")
    assert_not @micropost.valid?
    assert @micropost.errors[:image].any? { |m| m.include?("less than 5 MB") }
  end

  test "the display variant fits in 500x500" do
    attach("big.jpg", "image/jpeg")
    @micropost.save!
    variant = @micropost.image.variant(:display).processed
    width, height = MiniMagick::Image.read(variant.download).dimensions
    assert_equal [500, 375], [width, height]
  end
end
