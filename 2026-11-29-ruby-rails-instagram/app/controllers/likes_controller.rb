class LikesController < ApplicationController
  before_action :set_post

  def create
    @post.likes.create!(user: current_user)
  rescue ActiveRecord::RecordNotUnique, ActiveRecord::RecordInvalid
    # Already liked (double click, two tabs, a retried request). Liking is
    # idempotent, so this is success, not an error.
  ensure
    redirect_back_to_post
  end

  def destroy
    @post.likes.where(user: current_user).destroy_all
    redirect_back_to_post
  end

  private
    def set_post
      @post = Post.find(params[:post_id])
    end

    def redirect_back_to_post
      redirect_back fallback_location: post_path(@post), status: :see_other
    end
end
