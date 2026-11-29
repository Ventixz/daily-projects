class PostsController < ApplicationController
  allow_unauthenticated_access only: %i[index show]
  before_action :resume_session, only: %i[index show]

  def index
    @posts, @next_cursor = Post.for_cards.page_before(params[:before])
    @liked_ids = liked_post_ids_for(@posts)
  end

  def show
    @post = Post.includes(:user, image_attachment: :blob, comments: :user).find(params[:id])
    @liked_ids = liked_post_ids_for([@post])
    @comment = Comment.new
  end

  def new
    @post = Post.new
  end

  def create
    @post = current_user.posts.build(params.expect(post: %i[image caption]))
    if @post.save
      redirect_to @post, notice: "Shared."
    else
      render :new, status: :unprocessable_entity
    end
  end

  def destroy
    # Scoping the lookup through current_user makes someone else's post a
    # 404 rather than something we have to remember to check for.
    post = current_user.posts.find(params[:id])
    post.destroy!
    redirect_to user_profile_path(current_user), notice: "Post deleted.", status: :see_other
  end
end
