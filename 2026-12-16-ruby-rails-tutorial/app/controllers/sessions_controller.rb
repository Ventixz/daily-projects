class SessionsController < ApplicationController
  # Slows password guessing per IP. A process-local store keeps this
  # dependency-free; with several app servers it would need a shared cache.
  LOGIN_ATTEMPTS = ActiveSupport::Cache::MemoryStore.new
  rate_limit to: 10, within: 3.minutes, only: :create, store: LOGIN_ATTEMPTS,
             with: -> { redirect_to login_url, flash: { danger: "Too many login attempts. Try again in a few minutes." }, status: :see_other }

  def new; end

  def create
    user = User.authenticate_by(email: params.dig(:session, :email).to_s,
                                password: params.dig(:session, :password).to_s)
    if user&.activated?
      log_in user
      params.dig(:session, :remember_me) == "1" ? remember(user) : forget_cookies
      redirect_back_or user
    elsif user
      flash[:warning] = "Account not activated. Check your email for the activation link."
      redirect_to root_url, status: :see_other
    else
      flash.now[:danger] = "Invalid email/password combination"
      render :new, status: :unprocessable_content
    end
  end

  # Logging out twice (two tabs) must not crash on a nil current_user.
  def destroy
    log_out if logged_in?
    redirect_to root_url, status: :see_other
  end

  private

  def forget_cookies
    cookies.delete(:user_id)
    cookies.delete(:remember_token)
  end
end
