'use strict';

// The rules the API enforces are repeated here as constraints, so a bad row can't
// get in through a script, a psql session, or a bug in the validator.
exports.up = (knex) =>
  knex.schema.createTable('shows', (t) => {
    t.increments('id');
    t.string('name', 100).notNullable().unique();
    t.string('channel', 50).notNullable();
    t.string('genre', 50).notNullable();
    t.integer('rating').notNullable();
    t.boolean('explicit').notNullable();
    t.timestamps(true, true); // created_at, updated_at: timestamptz, default now()
    t.check('?? between 1 and 5', ['rating'], 'shows_rating_range');
    t.check("btrim(??) <> ''", ['name'], 'shows_name_not_blank');
  });

exports.down = (knex) => knex.schema.dropTable('shows');
