ENV["RAILS_ENV"] ||= "test"
require_relative "../config/environment"
require "rails/test_help"
require_relative "test_helpers/session_test_helper"

module ActiveSupport
  class TestCase
    parallelize(workers: :number_of_processors)
    fixtures :all

    def photo(name = "photo.png", type = "image/png")
      Rack::Test::UploadedFile.new(file_fixture(name), type)
    end

    def create_post(user, caption: nil, file: "photo.png")
      user.posts.create!(caption: caption,
                         image: { io: file_fixture(file).open, filename: file })
    end
  end
end
