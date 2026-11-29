class AddProfileToUsers < ActiveRecord::Migration[8.1]
  def change
    add_column :users, :username, :string, null: false
    add_column :users, :bio, :text
    # Usernames are normalized to lowercase in the model, so a plain unique
    # index is enough to stop "Ada" and "ada" from both existing.
    add_index :users, :username, unique: true
  end
end
