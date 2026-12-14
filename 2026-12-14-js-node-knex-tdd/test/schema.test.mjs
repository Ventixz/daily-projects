import { expect } from 'chai';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const knex = require('../db/knex.js');

const row = { name: 'Fargo', channel: 'FX', genre: 'Crime', rating: 5, explicit: true };

// The database refuses bad rows on its own, without the API's validator in front of it.
describe('shows table constraints', () => {
  async function rejects(values, code) {
    try {
      await knex('shows').insert(values);
    } catch (err) {
      expect(err.code).to.equal(code);
      return;
    }
    expect.fail(`insert of ${JSON.stringify(values)} should have failed`);
  }

  it('rating must be 1-5', () => rejects({ ...row, rating: 6 }, '23514'));
  it('name must not be blank', () => rejects({ ...row, name: '  ' }, '23514'));
  it('name must be unique', () => rejects({ ...row, name: 'Suits' }, '23505'));
  it('explicit is required', () => rejects({ ...row, explicit: null }, '23502'));
  it('name is at most 100 characters', () => rejects({ ...row, name: 'x'.repeat(101) }, '22001'));
});

describe('migrations', () => {
  it('roll back to nothing and forward again', async () => {
    await knex.migrate.rollback(undefined, true);
    expect(await knex.schema.hasTable('shows')).to.equal(false);
    await knex.migrate.latest();
    expect(await knex.schema.hasTable('shows')).to.equal(true);
  });
});
