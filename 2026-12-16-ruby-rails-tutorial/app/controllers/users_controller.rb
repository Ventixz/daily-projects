class UsersController < ApplicationController
  include Paginated

  before_action :logged_in_user, only: [:index, :edit, :update, :destroy, :following, :followers]
  before_action :set_user,       only: [:show, :edit, :update, :destroy, :following, :followers]
  before_action :correct_user,   only: [:edit, :update]
  before_action :admin_user,     only: :destroy

  def index
    @users = paginate(User.activated.order(:id))
  end

  def show
    # Unactivated accounts are invisible, as in the tutorial's chapter 11.
    raise ActiveRecord::RecordNotFound unless @user.activated?

    @microposts = paginate(@user.microposts.with_attached_image)
  end

  def new
    @user = User.new
  end

  def create
    @user = User.new(user_params)
    if @user.save
      @user.send_activation_email
      flash[:info] = "Please check your email to activate your account."
      redirect_to root_url, status: :see_other
    else
      render :new, status: :unprocessable_content
    end
  rescue ActiveRecord::RecordNotUnique
    # Two signups with one email racing past the uniqueness validation:
    # the unique index catches the loser.
    @user.errors.add(:email, :taken)
    render :new, status: :unprocessable_content
  end

  def edit; end

  def update
    if @user.update(user_params)
      flash[:success] = "Profile updated"
      redirect_to @user, status: :see_other
    else
      render :edit, status: :unprocessable_content
    end
  end

  def destroy
    if current_user?(@user)
      flash[:danger] = "Admins can't delete themselves here."
    else
      @user.destroy
      flash[:success] = "User deleted"
    end
    redirect_to users_url, status: :see_other
  end

  def following
    @title = "Following"
    @users = paginate(@user.following.order(:id))
    render :show_follow
  end

  def followers
    @title = "Followers"
    @users = paginate(@user.followers.order(:id))
    render :show_follow
  end

  private

  # admin isn't listed, so "user[admin]=1" in a PATCH is silently dropped.
  def user_params
    params.expect(user: [:name, :email, :password, :password_confirmation])
  end

  def set_user
    @user = User.find(params[:id])
  end

  def correct_user
    redirect_to(root_url, status: :see_other) unless current_user?(@user)
  end

  def admin_user
    redirect_to(root_url, status: :see_other) unless current_user.admin?
  end
end
