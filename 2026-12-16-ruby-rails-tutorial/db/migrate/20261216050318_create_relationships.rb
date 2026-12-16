class CreateRelationships < ActiveRecord::Migration[8.1]
  def change
    create_table :relationships do |t|
      t.references :follower, null: false, index: false,
                   foreign_key: { to_table: :users, on_delete: :cascade }
      t.references :followed, null: false,
                   foreign_key: { to_table: :users, on_delete: :cascade }

      t.timestamps
    end
    # Leading column follower_id also serves "who does X follow" lookups,
    # so no separate follower_id index is needed.
    add_index :relationships, [:follower_id, :followed_id], unique: true
    add_check_constraint :relationships, "follower_id <> followed_id", name: "no_self_follow"
  end
end
