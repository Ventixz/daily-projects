class ApplicationController < ActionController::Base
  include Authentication
  allow_browser versions: :modern

  helper_method :current_user

  private
    def current_user = Current.user

    # Post IDs (among +posts+) that the signed-in user has liked, fetched in
    # one query so a feed of 12 cards does not ask "did I like this?" 12 times.
    def liked_post_ids_for(posts)
      return Set.new unless authenticated?
      current_user.likes.where(post_id: posts.map(&:id)).pluck(:post_id).to_set
    end
end
