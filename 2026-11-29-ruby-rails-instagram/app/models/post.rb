class Post < ApplicationRecord
  PER_PAGE = 12
  # A hashtag starts at a word boundary (so "c#sharp" and "##" do not count)
  # and runs over letters, digits and underscores, Unicode included.
  HASHTAG = /(?<![[:alnum:]_#&])#([[:alnum:]_]{1,50})/
  MENTION = /(?<![[:alnum:]_@.])@([a-z0-9_](?:[a-z0-9_.]*[a-z0-9_])?)/i

  belongs_to :user
  has_many :comments, -> { order(:id) }, dependent: :destroy
  has_many :likes, dependent: :destroy
  has_many :taggings, dependent: :destroy
  has_many :tags, through: :taggings
  has_one_attached :image do |attachable|
    attachable.variant :thumb, resize_to_fill: [320, 320]
    attachable.variant :feed, resize_to_limit: [1080, 1080]
  end

  validates :image, presence: true, image: { max_size: 10.megabytes }
  validates :caption, length: { maximum: 2200 }

  after_save :sync_tags, if: :saved_change_to_caption?

  scope :newest_first, -> { order(id: :desc) }
  scope :for_cards, -> { includes(:user, image_attachment: :blob) }

  # Keyset ("seek") pagination: "the 12 posts older than id N" stays correct
  # while new posts arrive, where OFFSET would shift and repeat items.
  # Returns [posts, next_cursor]; next_cursor is nil on the last page.
  def self.page_before(cursor, per: PER_PAGE)
    scope = newest_first
    scope = scope.where(id: ...cursor.to_i) if cursor.present?
    rows = scope.limit(per + 1).to_a
    more = rows.size > per
    rows = rows.first(per)
    [rows, (rows.last.id if more)]
  end

  def self.hashtags_in(text)
    text.to_s.scan(HASHTAG).flatten.map(&:downcase).uniq
  end

  private
    def sync_tags
      names = self.class.hashtags_in(caption)
      # create_or_find_by! leans on the unique index: if two posts introduce
      # the same new tag at once, the loser's INSERT fails and it reads the
      # winner's row instead of creating a duplicate.
      self.tags = names.map { |name| Tag.create_or_find_by!(name: name) }
    end
end
