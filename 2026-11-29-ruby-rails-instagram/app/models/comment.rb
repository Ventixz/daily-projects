class Comment < ApplicationRecord
  belongs_to :post, counter_cache: true
  belongs_to :user

  normalizes :body, with: ->(b) { b.strip }
  validates :body, presence: true, length: { maximum: 500 }

  # The comment's author and the owner of the photo may both remove it.
  def removable_by?(someone)
    someone.present? && (user_id == someone.id || post.user_id == someone.id)
  end
end
