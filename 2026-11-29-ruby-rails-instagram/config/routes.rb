Rails.application.routes.draw do
  resource :session
  resources :passwords, param: :token
  resource :registration, only: %i[new create], path: "signup", path_names: { new: "" }

  resources :posts, only: %i[new create show destroy] do
    resource :like, only: %i[create destroy]
    resources :comments, only: %i[create destroy]
  end

  resources :tags, only: :show
  resource :profile, only: %i[edit update], path: "settings/profile", path_names: { edit: "" }
  get "u/:username", to: "profiles#show", as: :user_profile,
      constraints: { username: /[a-z0-9_.]+/i }

  get "up" => "rails/health#show", as: :rails_health_check

  root "posts#index"
end
