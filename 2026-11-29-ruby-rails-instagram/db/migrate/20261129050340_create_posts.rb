class CreatePosts < ActiveRecord::Migration[8.1]
  def change
    create_table :posts do |t|
      t.references :user, null: false, foreign_key: true
      t.text :caption
      # Counter caches: the feed shows "12 likes · 3 comments" on every card,
      # and these columns keep that from becoming two COUNT(*) queries per post.
      t.integer :likes_count, null: false, default: 0
      t.integer :comments_count, null: false, default: 0

      t.timestamps
    end
    # Profile grids page through one user's posts newest-first.
    add_index :posts, [:user_id, :id]
  end
end
