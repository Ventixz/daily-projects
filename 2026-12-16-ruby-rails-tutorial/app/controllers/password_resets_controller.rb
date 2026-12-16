class PasswordResetsController < ApplicationController
  before_action :get_user,         only: [:edit, :update]
  before_action :valid_user,       only: [:edit, :update]
  before_action :check_expiration, only: [:edit, :update]

  def new; end

  # The reply is the same whether or not the address has an account, so the
  # form can't be used to find out who is registered.
  def create
    user = User.find_by(email: params.dig(:password_reset, :email).to_s.strip.downcase)
    if user&.activated?
      user.create_reset_digest
      user.send_password_reset_email
    end
    flash[:info] = "If that address has an account, an email with reset instructions is on its way."
    redirect_to root_url, status: :see_other
  end

  def edit; end

  def update
    if params.dig(:user, :password).blank?
      # has_secure_password allows nil on update, so blank must be caught here.
      @user.errors.add(:password, "can't be empty")
      render :edit, status: :unprocessable_content
    elsif @user.update(params.expect(user: [:password, :password_confirmation]))
      # The link is single-use, and a new password ends every other session
      # and remember-me cookie (whoever knew the old one is logged out).
      @user.clear_reset_digest
      @user.forget
      log_in @user
      flash[:success] = "Password has been reset."
      redirect_to @user, status: :see_other
    else
      render :edit, status: :unprocessable_content
    end
  end

  private

  def get_user
    @user = User.find_by(email: params[:email].to_s.downcase)
  end

  def valid_user
    return if @user&.activated? && @user.authenticated?(:reset, params[:id])

    flash[:danger] = "Invalid password reset link"
    redirect_to root_url, status: :see_other
  end

  def check_expiration
    return unless @user.password_reset_expired?

    flash[:danger] = "Password reset has expired."
    redirect_to new_password_reset_url, status: :see_other
  end
end
