class AccountActivationsController < ApplicationController
  # GET /account_activations/:token/edit?email=...
  # The email picks the user; the token is checked against its digest.
  def edit
    user = User.find_by(email: params[:email].to_s.downcase)
    if user && !user.activated? && user.authenticated?(:activation, params[:id])
      user.activate
      log_in user
      flash[:success] = "Account activated!"
      redirect_to user, status: :see_other
    else
      flash[:danger] = "Invalid activation link"
      redirect_to root_url, status: :see_other
    end
  end
end
