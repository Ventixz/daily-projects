class User < ApplicationRecord
  # Tokens Hartl's tutorial builds by hand: each is a random string sent to the
  # user (in a cookie or an email link) while only its bcrypt digest is stored,
  # so a leaked database doesn't hand out working links or cookies.
  attr_accessor :remember_token, :activation_token, :reset_token

  PASSWORD_RESET_TTL = 2.hours
  VALID_EMAIL_REGEX = /\A[\w+\-.]+@[a-z\d\-]+(\.[a-z\d\-]+)*\.[a-z]+\z/i

  has_many :microposts, dependent: :destroy
  has_many :active_relationships,  class_name: "Relationship", foreign_key: :follower_id,
                                   inverse_of: :follower, dependent: :destroy
  has_many :passive_relationships, class_name: "Relationship", foreign_key: :followed_id,
                                   inverse_of: :followed, dependent: :destroy
  has_many :following, through: :active_relationships,  source: :followed
  has_many :followers, through: :passive_relationships, source: :follower

  has_secure_password

  normalizes :email, with: ->(email) { email.strip.downcase }
  normalizes :name,  with: ->(name) { name.squish }

  before_create :create_activation_digest

  validates :name, presence: true, length: { maximum: 50 }
  validates :email, presence: true, length: { maximum: 255 },
                    format: { with: VALID_EMAIL_REGEX },
                    uniqueness: true
  # allow_nil lets a profile edit leave the password blank; has_secure_password
  # still insists on one when the record is created.
  # presence also refuses all-blank passwords like "        ".
  validates :password, presence: true, length: { minimum: 8, maximum: 72 }, allow_nil: true

  scope :activated, -> { where(activated: true) }

  class << self
    def digest(string)
      cost = ActiveModel::SecurePassword.min_cost ? BCrypt::Engine::MIN_COST : BCrypt::Engine.cost
      BCrypt::Password.create(string, cost: cost)
    end

    def new_token
      SecureRandom.urlsafe_base64(32)
    end
  end

  # True if +token+ matches the stored digest for +attribute+
  # (:remember, :activation or :reset).
  def authenticated?(attribute, token)
    digest = public_send("#{attribute}_digest")
    return false if digest.nil? || token.blank?

    BCrypt::Password.new(digest).is_password?(token)
  rescue BCrypt::Errors::InvalidHash
    false
  end

  # Remember-me: store the digest, hand the raw token to the cookie.
  # Returns the digest too, which doubles as the per-login session token.
  def remember
    self.remember_token = User.new_token
    update_column(:remember_digest, User.digest(remember_token))
    remember_digest
  end

  # A value tied to this login that the session stores; logging out clears
  # remember_digest so every session and cookie from it stops working.
  def session_token
    remember_digest || remember
  end

  def forget
    update_column(:remember_digest, nil)
  end

  def activate
    update_columns(activated: true, activated_at: Time.current, activation_digest: nil)
  end

  def send_activation_email
    UserMailer.account_activation(self).deliver_now
  end

  def create_reset_digest
    self.reset_token = User.new_token
    update_columns(reset_digest: User.digest(reset_token), reset_sent_at: Time.current)
  end

  def clear_reset_digest
    update_columns(reset_digest: nil, reset_sent_at: nil)
  end

  def send_password_reset_email
    UserMailer.password_reset(self).deliver_now
  end

  def password_reset_expired?
    reset_sent_at.nil? || reset_sent_at < PASSWORD_RESET_TTL.ago
  end

  # Posts by this user and everyone they follow. The subselect keeps the
  # follow list in the database instead of loading every id into Ruby.
  def feed
    following_ids = Relationship.where(follower_id: id).select(:followed_id)
    Micropost.where(user_id: following_ids).or(Micropost.where(user_id: id))
             .includes(:user, image_attachment: :blob)
  end

  def follow(other_user)
    return if other_user == self

    active_relationships.find_or_create_by!(followed: other_user)
  rescue ActiveRecord::RecordNotUnique, ActiveRecord::RecordInvalid
    # Two follow requests raced past the lookup (caught by the uniqueness
    # validation or, if closer still, the unique index): the other one won.
    # Any other invalidity leaves no row, so find_by! re-raises as not found.
    active_relationships.find_by!(followed: other_user)
  end

  def unfollow(other_user)
    active_relationships.where(followed: other_user).delete_all
  end

  def following?(other_user)
    following.exists?(other_user.id)
  end

  private

  def create_activation_digest
    self.activation_token  = User.new_token
    self.activation_digest = User.digest(activation_token)
  end
end
