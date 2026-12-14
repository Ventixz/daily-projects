import { expect } from 'chai';
import request from 'supertest';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const app = require('../src/app.js');
const knex = require('../db/knex.js');

const fields = ['id', 'name', 'channel', 'genre', 'rating', 'explicit', 'created_at', 'updated_at'];
const fargo = { name: 'Fargo', channel: 'FX', genre: 'Crime', rating: 5, explicit: true };

describe('GET /api/v1/shows', () => {
  it('lists every show in id order with all fields', async () => {
    const res = await request(app).get('/api/v1/shows').expect(200).expect('Content-Type', /json/);
    expect(res.body).to.be.an('array').with.length(4);
    expect(res.body.map((s) => s.name)).to.deep.equal(['Suits', 'Game of Thrones', 'South Park', 'Mad Men']);
    expect(res.body[0]).to.have.all.keys(...fields);
    expect(res.body[1]).to.include({ id: 2, channel: 'HBO', genre: 'Fantasy', rating: 5, explicit: true });
    expect(res.headers['x-total-count']).to.equal('4');
  });

  it('keeps id order after an update moves a row on disk', async () => {
    await knex('shows').where({ id: 1 }).update({ rating: 1 });
    const res = await request(app).get('/api/v1/shows').expect(200);
    expect(res.body.map((s) => s.id)).to.deep.equal([1, 2, 3, 4]);
  });

  it('filters by genre', async () => {
    const res = await request(app).get('/api/v1/shows?genre=Drama').expect(200);
    expect(res.body.map((s) => s.name)).to.deep.equal(['Suits', 'Mad Men']);
    expect(res.headers['x-total-count']).to.equal('2');
  });

  it('pages with limit and offset; the total stays the full count', async () => {
    const res = await request(app).get('/api/v1/shows?limit=2&offset=1').expect(200);
    expect(res.body.map((s) => s.id)).to.deep.equal([2, 3]);
    expect(res.headers['x-total-count']).to.equal('4');
  });

  it('rejects a bad limit with 400', async () => {
    const res = await request(app).get('/api/v1/shows?limit=1000').expect(400);
    expect(res.body.details).to.have.key('limit');
  });

  it('returns an empty list, not an error, when there are no shows', async () => {
    await knex('shows').del();
    const res = await request(app).get('/api/v1/shows').expect(200);
    expect(res.body).to.deep.equal([]);
  });
});

describe('GET /api/v1/shows/:id', () => {
  it('returns one show', async () => {
    const res = await request(app).get('/api/v1/shows/3').expect(200);
    expect(res.body).to.include({ id: 3, name: 'South Park', channel: 'Comedy Central', rating: 4 });
  });

  it('404s on an id that does not exist', async () => {
    const res = await request(app).get('/api/v1/shows/999').expect(404);
    expect(res.body).to.deep.equal({ error: 'show 999 not found' });
  });

  it('400s on an id that is not a positive integer, before touching the database', async () => {
    for (const id of ['abc', '0', '-2', '1.5', '99999999999']) {
      const res = await request(app).get(`/api/v1/shows/${id}`).expect(400);
      expect(res.body.error).to.equal('id must be a positive integer');
    }
  });
});

describe('POST /api/v1/shows', () => {
  it('creates a show: 201, Location, and the stored row', async () => {
    const res = await request(app).post('/api/v1/shows').send(fargo).expect(201);
    expect(res.body).to.include({ id: 5, ...fargo });
    expect(res.headers.location).to.equal('/api/v1/shows/5');
    const row = await knex('shows').where({ id: 5 }).first();
    expect(row).to.include(fargo);
  });

  it('400s with every problem listed, and stores nothing', async () => {
    const res = await request(app).post('/api/v1/shows').send({ name: '', rating: 7 }).expect(400);
    expect(res.body.error).to.equal('invalid show');
    expect(res.body.details).to.have.all.keys('name', 'channel', 'genre', 'rating', 'explicit');
    expect(await knex('shows').count('* as n').first()).to.deep.equal({ n: '4' });
  });

  it('refuses a client-chosen id', async () => {
    const res = await request(app).post('/api/v1/shows').send({ ...fargo, id: 77 }).expect(400);
    expect(res.body.details).to.have.key('id');
  });

  it('409s on a duplicate name', async () => {
    const res = await request(app).post('/api/v1/shows').send({ ...fargo, name: 'Suits' }).expect(409);
    expect(res.body).to.deep.equal({ error: 'a show named "Suits" already exists' });
  });

  it('lets the unique index settle a race: of 5 parallel identical POSTs, exactly one wins', async () => {
    const results = await Promise.all(
      Array.from({ length: 5 }, () => request(app).post('/api/v1/shows').send(fargo)),
    );
    expect(results.map((r) => r.status).sort()).to.deep.equal([201, 409, 409, 409, 409]);
    expect(await knex('shows').where({ name: 'Fargo' }).count('* as n').first()).to.deep.equal({ n: '1' });
  });

  it('400s on malformed JSON with a JSON error body', async () => {
    const res = await request(app)
      .post('/api/v1/shows')
      .set('Content-Type', 'application/json')
      .send('{"name": "Fargo",')
      .expect(400)
      .expect('Content-Type', /json/);
    expect(res.body).to.deep.equal({ error: 'malformed JSON body' });
  });

  it('415s when the body is not JSON', async () => {
    await request(app).post('/api/v1/shows').type('form').send('name=Fargo').expect(415);
  });

  it('413s on a body over 10 kB', async () => {
    await request(app).post('/api/v1/shows').send({ ...fargo, name: 'x'.repeat(20_000) }).expect(413);
  });
});

describe('PATCH /api/v1/shows/:id', () => {
  it('changes only the fields sent and moves updated_at', async () => {
    const before = await knex('shows').where({ id: 1 }).first();
    const res = await request(app).patch('/api/v1/shows/1').send({ rating: 4 }).expect(200);
    expect(res.body).to.include({ id: 1, name: 'Suits', channel: 'USA Network', rating: 4 });
    expect(new Date(res.body.updated_at)).to.be.above(before.updated_at);
    expect(new Date(res.body.created_at).getTime()).to.equal(before.created_at.getTime());
  });

  it('will not change the id', async () => {
    const res = await request(app).patch('/api/v1/shows/1').send({ id: 20 }).expect(400);
    expect(res.body.details).to.deep.equal({ id: 'id cannot be set or changed' });
    expect(await knex('shows').where({ id: 1 }).first()).to.include({ name: 'Suits' });
  });

  it('400s on an empty change', async () => {
    await request(app).patch('/api/v1/shows/1').send({}).expect(400);
  });

  it('404s on a missing show', async () => {
    await request(app).patch('/api/v1/shows/999').send({ rating: 1 }).expect(404);
  });

  it('409s when renaming onto another show', async () => {
    await request(app).patch('/api/v1/shows/1').send({ name: 'Mad Men' }).expect(409);
  });
});

describe('PUT /api/v1/shows/:id', () => {
  it('replaces the whole show', async () => {
    const res = await request(app).put('/api/v1/shows/4').send(fargo).expect(200);
    expect(res.body).to.include({ id: 4, ...fargo });
  });

  it('requires every field', async () => {
    const res = await request(app).put('/api/v1/shows/4').send({ rating: 2 }).expect(400);
    expect(res.body.details).to.have.all.keys('name', 'channel', 'genre', 'explicit');
  });

  it('can keep its own name (no false 409)', async () => {
    await request(app).put('/api/v1/shows/1').send({ ...fargo, name: 'Suits' }).expect(200);
  });

  it('404s on a missing show', async () => {
    await request(app).put('/api/v1/shows/999').send(fargo).expect(404);
  });
});

describe('DELETE /api/v1/shows/:id', () => {
  it('deletes and returns the deleted show', async () => {
    const res = await request(app).delete('/api/v1/shows/2').expect(200);
    expect(res.body).to.include({ id: 2, name: 'Game of Thrones' });
    await request(app).get('/api/v1/shows/2').expect(404);
    const list = await request(app).get('/api/v1/shows');
    expect(list.body).to.have.length(3);
  });

  it('404s the second time', async () => {
    await request(app).delete('/api/v1/shows/2').expect(200);
    await request(app).delete('/api/v1/shows/2').expect(404);
  });
});

describe('everything else', () => {
  it('404s unknown routes as JSON', async () => {
    const res = await request(app).get('/api/v1/movies').expect(404).expect('Content-Type', /json/);
    expect(res.body).to.deep.equal({ error: 'not found' });
  });

  it('405s a method the collection does not support, with Allow', async () => {
    const res = await request(app).delete('/api/v1/shows').expect(405);
    expect(res.headers.allow).to.equal('GET, POST');
  });

  it('does not advertise Express', async () => {
    const res = await request(app).get('/api/v1/shows');
    expect(res.headers).not.to.have.property('x-powered-by');
  });

  it('turns a database failure into a bare 500, without leaking the error', async () => {
    await knex.schema.renameTable('shows', 'shows_away');
    try {
      const res = await request(app).get('/api/v1/shows/1').expect(500);
      expect(res.body).to.deep.equal({ error: 'internal server error' });
    } finally {
      await knex.schema.renameTable('shows_away', 'shows');
    }
  });
});
