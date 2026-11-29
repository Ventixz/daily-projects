class CommentsController < ApplicationController
  before_action :set_post

  def create
    @comment = @post.comments.build(params.expect(comment: [:body]).merge(user: current_user))
    if @comment.save
      redirect_to post_path(@post, anchor: "comment-#{@comment.id}"), status: :see_other
    else
      @post = Post.includes(:user, image_attachment: :blob, comments: :user).find(@post.id)
      @liked_ids = liked_post_ids_for([@post])
      render "posts/show", status: :unprocessable_entity
    end
  end

  def destroy
    comment = @post.comments.find(params[:id])
    if comment.removable_by?(current_user)
      comment.destroy!
      redirect_to post_path(@post), notice: "Comment removed.", status: :see_other
    else
      head :forbidden
    end
  end

  private
    def set_post
      @post = Post.find(params[:post_id])
    end
end
