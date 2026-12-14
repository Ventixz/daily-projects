'use strict';

const app = require('../src/app');
const knex = require('../db/knex');

const port = Number(process.env.PORT) || 3000;
const server = app.listen(port, () => console.log(`TV shows API on http://localhost:${port}/api/v1/shows`));

function shutdown() {
  server.close(() => knex.destroy().then(() => process.exit(0)));
}
process.on('SIGINT', shutdown);
process.on('SIGTERM', shutdown);
