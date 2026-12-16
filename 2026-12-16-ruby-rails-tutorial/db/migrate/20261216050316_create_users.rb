class CreateUsers < ActiveRecord::Migration[8.1]
  def change
    create_table :users do |t|
      t.string :name, null: false
      t.string :email, null: false
      t.string :password_digest, null: false
      t.string :remember_digest
      t.boolean :admin, null: false, default: false
      t.string :activation_digest
      t.boolean :activated, null: false, default: false
      t.datetime :activated_at
      t.string :reset_digest
      t.datetime :reset_sent_at

      t.timestamps
    end
    # The model downcases emails before saving, so a plain unique index is
    # enough to make "Foo@x.com" and "foo@x.com" collide even under a race.
    add_index :users, :email, unique: true
  end
end
