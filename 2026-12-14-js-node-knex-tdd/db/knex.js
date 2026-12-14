'use strict';

const knex = require('knex');
const config = require('../knexfile');

const environment = process.env.NODE_ENV || 'development';
if (!config[environment]) throw new Error(`No knex config for NODE_ENV=${environment}`);
if (environment === 'production' && !config.production.connection) {
  throw new Error('DATABASE_URL must be set in production');
}

module.exports = knex(config[environment]);
