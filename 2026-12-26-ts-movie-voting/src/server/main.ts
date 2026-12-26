import path from 'node:path';
import { networkInterfaces } from 'node:os';
import { parseArgs } from 'node:util';
import { startServer } from './server.ts';

const { values } = parseArgs({
  options: {
    port: { type: 'string', default: '8090' },
    lan: { type: 'boolean', default: false },
    data: { type: 'string', default: path.join(import.meta.dirname, '../../data') },
  },
});
const port = Number(values.port);
if (!Number.isInteger(port) || port < 0 || port > 65535) {
  console.error(`--port must be a number from 0 to 65535, not "${values.port}"`);
  process.exit(2);
}

try {
  const running = await startServer({ dataDir: values.data, port, address: values.lan ? '0.0.0.0' : '127.0.0.1' });
  const lan = Object.values(networkInterfaces()).flat().find((a) => a?.family === 'IPv4' && !a.internal)?.address;
  const base = `http://${values.lan && lan ? lan : 'localhost'}:${running.port}/`;
  console.log(`Voters:  ${base}`);
  console.log(`Host:    ${base}#host=${running.hostKey}   (keep this one to yourself)`);
  const quit = () => { void running.close().then(() => process.exit(0)); };
  process.once('SIGINT', quit).once('SIGTERM', quit);
} catch (error) {
  console.error(`Could not start: ${(error as Error).message}`);
  process.exit(1);
}
