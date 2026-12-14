'use strict';

// Hand-written validation: the rules are short enough that a schema library would be
// more code to read than this. Every function returns { errors, value } where errors is
// null or an object of field -> message, so a client sees all its mistakes at once.

const STRING_FIELDS = { name: 100, channel: 50, genre: 50 };
const FIELDS = [...Object.keys(STRING_FIELDS), 'rating', 'explicit'];
const PG_INT_MAX = 2147483647;

function isPlainObject(v) {
  return v !== null && typeof v === 'object' && !Array.isArray(v);
}

function validateShow(body, { partial = false } = {}) {
  if (!isPlainObject(body)) return { errors: { body: 'expected a JSON object' }, value: null };

  const errors = {};
  const value = {};

  for (const key of Object.keys(body)) {
    if (key === 'id') errors.id = 'id cannot be set or changed';
    else if (!FIELDS.includes(key)) errors[key] = 'unknown field';
  }

  for (const field of FIELDS) {
    if (!Object.hasOwn(body, field)) {
      if (!partial) errors[field] = 'is required';
      continue;
    }
    const v = body[field];
    if (field in STRING_FIELDS) {
      const max = STRING_FIELDS[field];
      if (typeof v !== 'string') errors[field] = 'must be a string';
      else if (v.trim() === '') errors[field] = 'must not be blank';
      else if (v.trim().length > max) errors[field] = `must be at most ${max} characters`;
      else value[field] = v.trim();
    } else if (field === 'rating') {
      if (!Number.isInteger(v) || v < 1 || v > 5) errors.rating = 'must be a whole number from 1 to 5';
      else value.rating = v;
    } else if (field === 'explicit') {
      if (typeof v !== 'boolean') errors.explicit = 'must be true or false';
      else value.explicit = v;
    }
  }

  if (partial && Object.keys(body).length === 0) return { errors: { body: 'nothing to update' }, value: null };
  if (Object.keys(errors).length) return { errors, value: null };
  return { errors: null, value };
}

// A path segment like "12". Anything Postgres would reject as an integer (or that
// JavaScript would quietly coerce, like "1e3" or " 1") is refused up front.
function parseId(raw) {
  if (typeof raw !== 'string' || !/^[1-9]\d{0,9}$/.test(raw)) return null;
  const n = Number(raw);
  return n <= PG_INT_MAX ? n : null;
}

function parseCount(raw, { min, max, fallback }) {
  if (raw === undefined) return fallback;
  if (typeof raw !== 'string' || !/^\d{1,6}$/.test(raw)) return null;
  const n = Number(raw);
  return n >= min && n <= max ? n : null;
}

function parsePaging(query) {
  const errors = {};
  const limit = parseCount(query.limit, { min: 1, max: 100, fallback: 50 });
  const offset = parseCount(query.offset, { min: 0, max: 999999, fallback: 0 });
  if (limit === null) errors.limit = 'must be a whole number from 1 to 100';
  if (offset === null) errors.offset = 'must be a whole number from 0';
  if (Object.keys(errors).length) return { errors, value: null };
  return { errors: null, value: { limit, offset } };
}

module.exports = { validateShow, parseId, parsePaging, FIELDS };
