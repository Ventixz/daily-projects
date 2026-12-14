'use strict';

const express = require('express');
const queries = require('./queries');
const { validateShow, parseId, parsePaging } = require('./validate');

const router = express.Router();

class HttpError extends Error {
  constructor(status, message, details) {
    super(message);
    this.status = status;
    this.details = details;
  }
}

function idFrom(req) {
  const id = parseId(req.params.id);
  if (id === null) throw new HttpError(400, 'id must be a positive integer');
  return id;
}

function showFrom(req, { partial }) {
  if (!req.is('application/json')) throw new HttpError(415, 'send the show as application/json');
  const { errors, value } = validateShow(req.body, { partial });
  if (errors) throw new HttpError(400, 'invalid show', errors);
  return value;
}

function found(row, id) {
  if (!row) throw new HttpError(404, `show ${id} not found`);
  return row;
}

// Postgres unique_violation on the name index → 409. The index, not a SELECT before
// the INSERT, is what makes this safe when two requests race.
async function uniqueName(name, write) {
  try {
    return await write();
  } catch (err) {
    if (err.code === '23505' && err.constraint === 'shows_name_unique') {
      throw new HttpError(409, `a show named "${name}" already exists`);
    }
    throw err;
  }
}

function methodNotAllowed(allow) {
  return (req, res) => res.set('Allow', allow).status(405).json({ error: `${req.method} not allowed here` });
}

router
  .route('/')
  .get(async (req, res) => {
    const { errors, value } = parsePaging(req.query);
    if (errors) throw new HttpError(400, 'invalid query', errors);
    const genre = typeof req.query.genre === 'string' ? req.query.genre : undefined;
    const { rows, total } = await queries.listShows({ genre, ...value });
    res.set('X-Total-Count', String(total)).json(rows);
  })
  .post(async (req, res) => {
    const show = showFrom(req, { partial: false });
    const row = await uniqueName(show.name, () => queries.createShow(show));
    res.status(201).location(`/api/v1/shows/${row.id}`).json(row);
  })
  .all(methodNotAllowed('GET, POST'));

router
  .route('/:id')
  .get(async (req, res) => {
    const id = idFrom(req);
    res.json(found(await queries.getShow(id), id));
  })
  .put(async (req, res) => {
    const id = idFrom(req);
    const show = showFrom(req, { partial: false });
    res.json(found(await uniqueName(show.name, () => queries.updateShow(id, show)), id));
  })
  .patch(async (req, res) => {
    const id = idFrom(req);
    const changes = showFrom(req, { partial: true });
    res.json(found(await uniqueName(changes.name, () => queries.updateShow(id, changes)), id));
  })
  .delete(async (req, res) => {
    const id = idFrom(req);
    res.json(found(await queries.deleteShow(id), id));
  })
  .all(methodNotAllowed('GET, PUT, PATCH, DELETE'));

module.exports = { router, HttpError };
