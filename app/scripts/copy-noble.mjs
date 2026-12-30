// Copies the part of @noble/hashes that Argon2id needs next to the compiled client.
// The browser loads these files from the ECHO server, like the rest of the page.
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const app = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const source = resolve(app, 'node_modules', '@noble', 'hashes');
const output = resolve(app, 'dist', 'assets', 'vendor', 'noble-hashes');
// argon2.js and every module it imports, directly or not.
const files = ['argon2.js', 'blake2.js', '_blake.js', '_md.js', '_u64.js', 'utils.js'];

const { version } = JSON.parse(await readFile(resolve(source, 'package.json'), 'utf8'));
const license = (await readFile(resolve(source, 'LICENSE'), 'utf8')).replace(/\r\n/g, '\n');

await mkdir(output, { recursive: true });
for (const name of files) {
  const code = (await readFile(resolve(source, name), 'utf8')).replace(/\r\n/g, '\n');
  const imports = [...code.matchAll(/from '\.\/([^']+)'/g)].map((match) => match[1]);
  const missing = imports.filter((file) => !files.includes(file));
  if (missing.length > 0) {
    throw new Error(`${name} imports ${missing.join(', ')}, which copy-noble.mjs does not copy.`);
  }
  await writeFile(resolve(output, name), `/*! @noble/hashes ${version}, MIT License. See LICENSE in this folder. */\n${code}`);
}
await writeFile(resolve(output, 'LICENSE'), license);
