class MicropostsController < ApplicationController
  include Paginated

  before_action :logged_in_user
  before_action :correct_user, only: :destroy

  def create
    @micropost = current_user.microposts.build(micropost_params)
    if @micropost.save
      flash[:success] = "Micropost created!"
      redirect_to root_url, status: :see_other
    else
      @feed_items = paginate(current_user.feed)
      render "static_pages/home", status: :unprocessable_content
    end
  end

  def destroy
    @micropost.destroy
    flash[:success] = "Micropost deleted"
    redirect_to root_url, status: :see_other
  end

  private

  def micropost_params
    params.expect(micropost: [:content, :image])
  end

  # Looking the post up through current_user means someone else's post is
  # simply not found, rather than found and then refused.
  def correct_user
    @micropost = current_user.microposts.find_by(id: params[:id])
    redirect_to(root_url, status: :see_other) if @micropost.nil?
  end
end
