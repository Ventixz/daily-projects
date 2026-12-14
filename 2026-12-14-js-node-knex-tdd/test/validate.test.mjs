import { expect } from 'chai';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const { validateShow, parseId, parsePaging } = require('../src/validate.js');

const good = { name: 'Fargo', channel: 'FX', genre: 'Crime', rating: 5, explicit: true };

describe('validateShow', () => {
  describe('full (POST/PUT)', () => {
    it('accepts a complete show and trims the strings', () => {
      const r = validateShow({ ...good, name: '  Fargo  ' }, { partial: false });
      expect(r.errors).to.equal(null);
      expect(r.value).to.deep.equal(good);
    });

    it('reports every missing field at once', () => {
      const r = validateShow({}, { partial: false });
      expect(r.errors).to.have.all.keys('name', 'channel', 'genre', 'rating', 'explicit');
    });

    it('refuses blank and over-long strings', () => {
      expect(validateShow({ ...good, name: '   ' }).errors).to.have.key('name');
      expect(validateShow({ ...good, name: 'x'.repeat(101) }).errors).to.have.key('name');
      expect(validateShow({ ...good, name: 'x'.repeat(100) }).errors).to.equal(null);
      expect(validateShow({ ...good, channel: 'x'.repeat(51) }).errors).to.have.key('channel');
      expect(validateShow({ ...good, genre: 42 }).errors).to.have.key('genre');
    });

    it('wants rating as a whole number 1-5, not a string or a fraction', () => {
      for (const rating of [0, 6, 2.5, '4', null, true, Number.NaN]) {
        expect(validateShow({ ...good, rating }).errors, String(rating)).to.have.key('rating');
      }
      for (const rating of [1, 5]) expect(validateShow({ ...good, rating }).errors).to.equal(null);
    });

    it('wants explicit as a real boolean, not "false" or 0', () => {
      for (const explicit of ['false', 0, 1, null]) {
        expect(validateShow({ ...good, explicit }).errors, String(explicit)).to.have.key('explicit');
      }
      expect(validateShow({ ...good, explicit: false }).value.explicit).to.equal(false);
    });

    it('refuses an id and any field it does not know', () => {
      expect(validateShow({ ...good, id: 9 }).errors).to.deep.include({ id: 'id cannot be set or changed' });
      expect(validateShow({ ...good, created_at: 'x' }).errors).to.have.key('created_at');
      expect(validateShow({ ...good, __proto__x: 1 }).errors).to.have.key('__proto__x');
    });

    it('refuses a body that is not a JSON object', () => {
      for (const body of [null, [], 'Fargo', 3, undefined]) {
        expect(validateShow(body).errors).to.deep.equal({ body: 'expected a JSON object' });
      }
    });
  });

  describe('partial (PATCH)', () => {
    it('accepts any subset and returns only those fields', () => {
      const r = validateShow({ rating: 1 }, { partial: true });
      expect(r).to.deep.equal({ errors: null, value: { rating: 1 } });
    });

    it('still checks the fields that are present', () => {
      expect(validateShow({ rating: 9 }, { partial: true }).errors).to.have.key('rating');
    });

    it('refuses an empty change', () => {
      expect(validateShow({}, { partial: true }).errors).to.deep.equal({ body: 'nothing to update' });
    });
  });
});

describe('parseId', () => {
  it('accepts positive integers that fit in a Postgres integer', () => {
    expect(parseId('1')).to.equal(1);
    expect(parseId('2147483647')).to.equal(2147483647);
  });

  it('rejects everything else', () => {
    for (const s of ['0', '-1', '1.5', 'abc', '1e3', ' 1', '01', '2147483648', '']) {
      expect(parseId(s), JSON.stringify(s)).to.equal(null);
    }
  });
});

describe('parsePaging', () => {
  it('defaults to the first 50', () => {
    expect(parsePaging({})).to.deep.equal({ errors: null, value: { limit: 50, offset: 0 } });
  });

  it('accepts limit 1-100 and offset >= 0', () => {
    expect(parsePaging({ limit: '100', offset: '7' }).value).to.deep.equal({ limit: 100, offset: 7 });
  });

  it('rejects out-of-range or non-numeric values', () => {
    expect(parsePaging({ limit: '0' }).errors).to.have.key('limit');
    expect(parsePaging({ limit: '101' }).errors).to.have.key('limit');
    expect(parsePaging({ offset: '-1' }).errors).to.have.key('offset');
    expect(parsePaging({ offset: 'x' }).errors).to.have.key('offset');
    expect(parsePaging({ limit: ['1', '2'] }).errors).to.have.key('limit');
  });
});
