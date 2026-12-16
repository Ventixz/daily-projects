module SessionsHelper
  # reset_session first: a session id an attacker planted before login
  # (session fixation) must not become a logged-in session.
  def log_in(user)
    return_to = session[:forwarding_url]
    reset_session
    session[:forwarding_url] = return_to if return_to
    session[:user_id] = user.id
    session[:session_token] = user.session_token
  end

  def remember(user)
    user.remember
    session[:session_token] = user.remember_digest
    cookies.permanent.encrypted[:user_id] = { value: user.id, httponly: true }
    cookies.permanent[:remember_token] = { value: user.remember_token, httponly: true }
  end

  def current_user
    return @current_user if defined?(@current_user)

    @current_user = user_from_session || user_from_remember_cookie
  end

  def current_user?(user)
    user && user == current_user
  end

  def logged_in?
    !current_user.nil?
  end

  def forget(user)
    user.forget
    cookies.delete(:user_id)
    cookies.delete(:remember_token)
  end

  def log_out
    forget(current_user)
    reset_session
    @current_user = nil
  end

  # Only GET requests are worth returning to; replaying a POST target after
  # login would show a 404 or resubmit a form.
  def store_location
    session[:forwarding_url] = request.original_url if request.get?
  end

  # Only a path on this site: request.original_url always is, but checking
  # keeps a tampered value from turning this into an open redirect.
  def redirect_back_or(default)
    url = session.delete(:forwarding_url)
    path = url && URI.parse(url).request_uri rescue nil
    redirect_to(path&.start_with?("/") && !path.start_with?("//") ? path : default)
  end

  private

  def user_from_session
    user_id = session[:user_id] or return
    user = User.find_by(id: user_id)
    # A session from before a logout (anywhere) carries a stale token.
    user if user && user.remember_digest.present? &&
            ActiveSupport::SecurityUtils.secure_compare(session[:session_token].to_s, user.remember_digest)
  end

  def user_from_remember_cookie
    user_id = cookies.encrypted[:user_id] or return
    user = User.find_by(id: user_id)
    return unless user&.activated? && user.authenticated?(:remember, cookies[:remember_token])

    log_in(user)
    user
  end
end
