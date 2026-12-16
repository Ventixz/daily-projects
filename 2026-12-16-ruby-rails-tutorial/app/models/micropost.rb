class Micropost < ApplicationRecord
  IMAGE_TYPES = %w[image/jpeg image/gif image/png image/webp].freeze
  MAX_IMAGE_SIZE = 5.megabytes

  belongs_to :user
  has_one_attached :image do |attachable|
    attachable.variant :display, resize_to_limit: [500, 500]
  end

  default_scope -> { order(created_at: :desc, id: :desc) }

  normalizes :content, with: ->(content) { content.strip }

  validates :content, presence: true, length: { maximum: 140 }
  validate :acceptable_image

  private

  # Active Storage's own type detection prefers magic bytes but falls back
  # to the filename and the browser's claim when the bytes match nothing, so
  # a text file called notes.png comes out as image/png. Sniffing the bytes
  # alone, and requiring the blob to agree, closes that gap.
  def acceptable_image
    return unless image.attached?

    sniffed = Marcel::MimeType.for(StringIO.new(image_head))
    unless IMAGE_TYPES.include?(sniffed) && image.blob.content_type == sniffed
      errors.add(:image, "must be a JPEG, GIF, PNG or WebP image")
    end
    if image.blob.byte_size > MAX_IMAGE_SIZE
      errors.add(:image, "should be less than #{MAX_IMAGE_SIZE / 1.megabyte} MB")
    end
  end

  # First bytes of the image, whether it is still a pending upload or an
  # already-stored blob.
  def image_head
    attachable = attachment_changes["image"]&.attachable
    io = case attachable
         when Hash then attachable[:io]
         when ActionDispatch::Http::UploadedFile, Rack::Test::UploadedFile then attachable.tempfile
         end
    return image.blob.download_chunk(0...512).to_s unless io

    io.rewind
    io.read(512).to_s.tap { io.rewind }
  end
end
