class ProfilesController < ApplicationController
  allow_unauthenticated_access only: :show
  before_action :resume_session, only: :show

  def show
    @user = User.find_by!(username: params[:username].downcase)
    @posts, @next_cursor = @user.posts.for_cards.page_before(params[:before])
  end

  def edit
    @user = current_user
  end

  def update
    # A separate instance from current_user: if the save fails, the layout's
    # links must keep using the saved username, not the rejected one.
    @user = User.find(current_user.id)
    if @user.update(params.expect(user: %i[username bio avatar]))
      redirect_to user_profile_path(@user), notice: "Profile updated.", status: :see_other
    else
      render :edit, status: :unprocessable_entity
    end
  end
end
