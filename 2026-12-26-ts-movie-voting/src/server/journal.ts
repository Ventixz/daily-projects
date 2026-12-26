// Saves the tournament as the list of actions that made it, one JSON line each.
import fs from 'node:fs';
import path from 'node:path';
import { EMPTY, reduce, type Action, type State } from '../core.ts';

export class Journal {
  readonly #file: string;
  #fd: number;
  #size: number;
  readonly recovered: State;

  constructor(file: string) {
    this.#file = file;
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.rmSync(`${file}.tmp`, { force: true });
    const bytes = fs.existsSync(file) ? fs.readFileSync(file) : Buffer.alloc(0);

    // A crash in mid-write leaves a last line with no newline. It was never acknowledged, so drop it.
    // Anything else that doesn't replay is real damage: stop, rather than carry on with a wrong score.
    const end = bytes.lastIndexOf(0x0a) + 1;
    let state = EMPTY;
    const lines = bytes.subarray(0, end).toString('utf8').split('\n').slice(0, -1);
    lines.forEach((line, i) => {
      let result;
      try { result = reduce(state, JSON.parse(line) as Action); } catch { /* reported below */ }
      if (!result?.ok) throw new Error(`${file}:${i + 1} can't be replayed${result ? `: ${result.error}` : ''}`);
      state = result.state;
    });
    this.recovered = state;
    this.#fd = fs.openSync(file, 'a', 0o600);
    fs.ftruncateSync(this.#fd, end);
    this.#size = end;
  }

  /** Returns once the operating system has the line: safe if this process dies, not if the power goes. */
  append(action: Action): void {
    const line = Buffer.from(`${JSON.stringify(action)}\n`);
    if (action.type === 'start') return this.#replace(line);
    try {
      let done = 0;
      while (done < line.length) done += fs.writeSync(this.#fd, line, done);
    } catch (error) {
      // Half a line followed by a later good one would be unreadable, so take it back.
      fs.ftruncateSync(this.#fd, this.#size);
      throw error;
    }
    this.#size += line.length;
  }

  /** A new tournament needs none of the old lines. Renaming means there's never a half-written file. */
  #replace(line: Buffer): void {
    const temp = `${this.#file}.tmp`;
    fs.writeFileSync(temp, line, { mode: 0o600 });
    fs.closeSync(this.#fd); // Windows won't replace a file that's open
    try {
      fs.renameSync(temp, this.#file);
      this.#size = line.length;
    } finally {
      this.#fd = fs.openSync(this.#file, 'a');
    }
  }

  close(): void { fs.closeSync(this.#fd); }
}
