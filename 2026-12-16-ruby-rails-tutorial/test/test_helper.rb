ENV["RAILS_ENV"] ||= "test"
require_relative "../config/environment"
require "rails/test_help"

module ActiveSupport
  class TestCase
    parallelize(workers: :number_of_processors)
    fixtures :all

    def is_logged_in?
      !session[:user_id].nil?
    end

    def log_in_as(user)
      session[:user_id] = user.id
    end
  end
end

class ActionDispatch::IntegrationTest
  setup { SessionsController::LOGIN_ATTEMPTS.clear }

  def log_in_as(user, password: "password", remember_me: "1")
    post login_path, params: { session: { email: user.email, password: password,
                                          remember_me: remember_me } }
  end

  # The URL the last delivered email points at, as a path.
  def link_from_last_email
    body = ActionMailer::Base.deliveries.last.text_part.decoded
    URI.parse(body[%r{https?://\S+}]).request_uri
  end
end
