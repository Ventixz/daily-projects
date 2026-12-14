'use strict';

// One knexfile, three environments. Connection strings come from the environment;
// the defaults match the local setup in LEARNING.md so `npm test` works out of the box.
const shared = {
  client: 'pg',
  migrations: { directory: `${__dirname}/db/migrations` },
  seeds: { directory: `${__dirname}/db/seeds` },
  pool: { min: 0, max: 10 },
};

module.exports = {
  development: {
    ...shared,
    connection: process.env.DATABASE_URL || 'postgres://shows:shows@localhost:5432/tv_shows',
  },
  test: {
    ...shared,
    connection: process.env.TEST_DATABASE_URL || 'postgres://shows:shows@localhost:5432/tv_shows_test',
  },
  production: {
    ...shared,
    connection: process.env.DATABASE_URL,
  },
};
