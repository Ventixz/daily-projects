class CreateMicroposts < ActiveRecord::Migration[8.1]
  def change
    create_table :microposts do |t|
      t.text :content, null: false
      t.references :user, null: false, index: false, foreign_key: { on_delete: :cascade }

      t.timestamps
    end
    # Profile pages and the feed both read "this user's posts, newest first";
    # the composite index also covers plain user_id lookups.
    add_index :microposts, [:user_id, :created_at]
  end
end
