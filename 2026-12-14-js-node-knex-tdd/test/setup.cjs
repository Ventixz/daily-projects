'use strict';

// Root hooks for every test file. Each test starts from the four seeded shows.
// The guard matters: the seed truncates the table, so never point this at a real database.
if (process.env.NODE_ENV !== 'test') {
  throw new Error('Run the tests with NODE_ENV=test (npm test does this) — the seed wipes the shows table');
}

const knex = require('../db/knex');

exports.mochaHooks = {
  // Rebuild the schema from the migration files on every run, so the tests always see
  // what a fresh deploy would get rather than whatever an older run left behind.
  async beforeAll() {
    await knex.migrate.rollback(undefined, true);
    await knex.migrate.latest();
  },
  async beforeEach() {
    await knex.seed.run();
  },
  async afterAll() {
    await knex.destroy();
  },
};
