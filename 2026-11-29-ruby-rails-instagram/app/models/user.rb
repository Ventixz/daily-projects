class User < ApplicationRecord
  USERNAME_FORMAT = /\A[a-z0-9_](?:[a-z0-9_.]*[a-z0-9_])?\z/
  # Paths like /u/new would be ambiguous or confusing as profile names.
  RESERVED_USERNAMES = %w[admin new edit settings session sessions signup posts tags u].freeze

  has_secure_password
  has_many :sessions, dependent: :destroy
  has_many :posts, dependent: :destroy
  has_many :comments, dependent: :destroy
  has_many :likes, dependent: :destroy
  has_one_attached :avatar do |attachable|
    attachable.variant :small, resize_to_fill: [64, 64]
  end

  normalizes :email_address, with: ->(e) { e.strip.downcase }
  normalizes :username, with: ->(u) { u.strip.downcase.delete_prefix("@") }

  validates :email_address, presence: true, uniqueness: true,
            format: { with: URI::MailTo::EMAIL_REGEXP }
  validates :username, presence: true, uniqueness: true, length: { maximum: 30 },
            format: { with: USERNAME_FORMAT,
                      message: "may use letters, numbers, underscores and inner dots" },
            exclusion: { in: RESERVED_USERNAMES, message: "is reserved" }
  validates :password, length: { minimum: 8, maximum: 72 }, allow_nil: true
  validates :bio, length: { maximum: 150 }
  validates :avatar, image: { max_size: 5.megabytes }

  def to_param = username

  def liked?(post) = likes.exists?(post: post)
end
