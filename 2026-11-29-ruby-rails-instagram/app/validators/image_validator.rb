# Validates an Active Storage attachment is a real, reasonably sized image.
#
# The content type checked here is the one Active Storage *sniffs from the
# file's bytes* when the blob is built (via Marcel), not the browser-supplied
# Content-Type header, so renaming evil.html to cat.jpg does not get past it.
class ImageValidator < ActiveModel::EachValidator
  CONTENT_TYPES = %w[image/jpeg image/png image/gif image/webp].freeze

  def validate_each(record, attribute, attachment)
    return unless attachment.attached?

    blob = attachment.blob
    unless CONTENT_TYPES.include?(blob.content_type)
      record.errors.add(attribute, "must be a JPEG, PNG, GIF or WebP image")
    end

    max = options.fetch(:max_size)
    if blob.byte_size > max
      record.errors.add(attribute, "must be smaller than #{max / 1.megabyte} MB")
    end
  end
end
