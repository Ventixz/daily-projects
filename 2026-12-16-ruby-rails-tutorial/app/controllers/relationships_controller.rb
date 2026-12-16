class RelationshipsController < ApplicationController
  before_action :logged_in_user

  def create
    @user = User.activated.find(params[:followed_id])
    current_user.follow(@user)
    redirect_to @user, status: :see_other
  end

  # :id is the followed user's id, so the button doesn't need to know the
  # relationship row's id and unfollowing twice is harmless.
  def destroy
    @user = User.find(params[:id])
    current_user.unfollow(@user)
    redirect_to @user, status: :see_other
  end
end
