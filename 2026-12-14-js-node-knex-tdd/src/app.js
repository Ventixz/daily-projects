'use strict';

const express = require('express');
const { router: shows, HttpError } = require('./shows');

const app = express();
app.disable('x-powered-by');

app.use(express.json({ limit: '10kb' }));
app.use('/api/v1/shows', shows);

app.use((req, res) => res.status(404).json({ error: 'not found' }));

// Express 5 forwards rejected promises from async handlers here, so routes just throw.
// eslint-disable-next-line no-unused-vars
app.use((err, req, res, next) => {
  if (err instanceof HttpError) {
    const body = { error: err.message };
    if (err.details) body.details = err.details;
    return res.status(err.status).json(body);
  }
  if (err.type === 'entity.parse.failed') return res.status(400).json({ error: 'malformed JSON body' });
  if (err.type === 'entity.too.large') return res.status(413).json({ error: 'body larger than 10 kB' });
  if (process.env.NODE_ENV !== 'test') console.error(err);
  return res.status(500).json({ error: 'internal server error' });
});

module.exports = app;
