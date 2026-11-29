class TagsController < ApplicationController
  allow_unauthenticated_access
  before_action :resume_session

  def show
    @tag = Tag.find_by!(name: params[:id].to_s.downcase)
    @posts, @next_cursor = @tag.posts.for_cards.page_before(params[:before])
  end
end
