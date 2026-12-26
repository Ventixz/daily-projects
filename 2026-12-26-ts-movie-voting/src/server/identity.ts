// Voter tokens the server can check without storing them: "<random id>.<signature of that id>".
import { createHash, createHmac, randomBytes, timingSafeEqual } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

const digest = (text: string) => createHash('sha256').update(text).digest();
/** Hashing first gives equal lengths, which timingSafeEqual insists on. */
const same = (a: string, b: string) => timingSafeEqual(digest(a), digest(b));

export class Identity {
  readonly hostKey: string;
  readonly #secret: string;

  constructor(secret: string) {
    this.#secret = secret;
    this.hostKey = this.#sign('host');
  }

  /** Kept on disk so that a restart doesn't turn everyone into a new voter with a second vote. */
  static load(file: string): Identity {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    try {
      fs.writeFileSync(file, randomBytes(32).toString('hex'), { flag: 'wx', mode: 0o600 });
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== 'EEXIST') throw error;
    }
    const secret = fs.readFileSync(file, 'utf8').trim();
    if (!/^[0-9a-f]{64}$/.test(secret)) throw new Error(`${file} is damaged. Delete it to make a new one.`);
    return new Identity(secret);
  }

  #sign(text: string): string {
    return createHmac('sha256', this.#secret).update(text).digest('base64url');
  }

  issue(): { voter: string; token: string } {
    const voter = randomBytes(12).toString('base64url');
    return { voter, token: `${voter}.${this.#sign(`voter:${voter}`)}` };
  }

  /** The voter id inside a token this server signed, or null. */
  check(token: string): string | null {
    const dot = token.indexOf('.');
    if (dot < 1) return null;
    const voter = token.slice(0, dot);
    return same(token.slice(dot + 1), this.#sign(`voter:${voter}`)) ? voter : null;
  }

  isHost(key: string): boolean { return same(key, this.hostKey); }
}
