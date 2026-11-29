class CreateLikes < ActiveRecord::Migration[8.1]
  def change
    create_table :likes do |t|
      t.references :post, null: false, foreign_key: true
      t.references :user, null: false, foreign_key: true

      t.timestamps
    end
    # The real guard against double-liking. The model validation gives a nice
    # error message, but two simultaneous requests can both pass it; only the
    # index makes the second INSERT fail.
    add_index :likes, [:user_id, :post_id], unique: true
  end
end
