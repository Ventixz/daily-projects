class StaticPagesController < ApplicationController
  include Paginated

  def home
    return unless logged_in?

    @micropost = current_user.microposts.build
    @feed_items = paginate(current_user.feed)
  end

  def help; end
  def about; end
  def contact; end
end
