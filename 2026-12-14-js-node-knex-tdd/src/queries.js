'use strict';

// Every SQL statement the API runs. Routes never touch knex directly, which keeps them
// about HTTP and keeps this file about data.
const knex = require('../db/knex');

const COLUMNS = ['id', 'name', 'channel', 'genre', 'rating', 'explicit', 'created_at', 'updated_at'];

function filtered({ genre }) {
  const q = knex('shows');
  if (genre !== undefined) q.where({ genre });
  return q;
}

async function listShows({ genre, limit, offset }) {
  const [rows, [{ total }]] = await Promise.all([
    filtered({ genre }).select(COLUMNS).orderBy('id').limit(limit).offset(offset),
    filtered({ genre }).count('* as total'),
  ]);
  return { rows, total: Number(total) };
}

function getShow(id) {
  return knex('shows').select(COLUMNS).where({ id }).first();
}

async function createShow(show) {
  const [row] = await knex('shows').insert(show).returning(COLUMNS);
  return row;
}

// One UPDATE ... RETURNING: no read-then-write window, and "no row came back" means 404.
async function updateShow(id, changes) {
  const [row] = await knex('shows')
    .where({ id })
    .update({ ...changes, updated_at: knex.fn.now() })
    .returning(COLUMNS);
  return row;
}

async function deleteShow(id) {
  const [row] = await knex('shows').where({ id }).del().returning(COLUMNS);
  return row;
}

module.exports = { listShows, getShow, createShow, updateShow, deleteShow };
