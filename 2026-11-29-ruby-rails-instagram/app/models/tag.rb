class Tag < ApplicationRecord
  has_many :taggings, dependent: :destroy
  has_many :posts, through: :taggings

  normalizes :name, with: ->(n) { n.downcase }
  # Deliberately no `uniqueness: true`: that validation SELECTs first and
  # raises RecordInvalid, which would stop Post#sync_tags' create_or_find_by!
  # from ever reaching the INSERT that the unique index arbitrates.
  validates :name, presence: true

  def to_param = name
end
