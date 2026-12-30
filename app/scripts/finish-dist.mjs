// Completes dist/ after compilation: adds the static files, module preloads, and gzip
// and Brotli variants.
// Output depends only on file contents, so identical sources give identical builds.
import { createHash } from 'node:crypto';
import { cp, readdir, readFile, writeFile } from 'node:fs/promises';
import { dirname, extname, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { brotliCompressSync, constants, gzipSync } from 'node:zlib';

const app = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const dist = resolve(app, 'dist');

await cp(resolve(app, 'public'), dist, { recursive: true });

const { version } = JSON.parse(await readFile(resolve(app, 'package.json'), 'utf8'));
const index = resolve(dist, 'index.html');

// Every module that main.js imports statically, at any depth. The page asks for all of
// them at once instead of discovering them one level at a time. Modules imported with
// import() load only when a feature needs them.
const assets = resolve(dist, 'assets');
const graph = new Set();
const pending = [resolve(assets, 'main.js')];
while (pending.length > 0) {
  const file = pending.pop();
  if (graph.has(file)) continue;
  graph.add(file);
  const code = await readFile(file, 'utf8');
  for (const [, target] of code.matchAll(/^\s*(?:import|export)\b[^'"()]*?\bfrom\s*'(\.[^']+)'/gmu)) {
    pending.push(resolve(dirname(file), target));
  }
}
const preloads = [...graph]
  .filter((file) => file !== resolve(assets, 'main.js'))
  .map((file) => `/${relative(dist, file).split(sep).join('/')}`)
  .sort()
  .map((href) => `  <link rel="modulepreload" href="${href}">`)
  .join('\n');
const page = (await readFile(index, 'utf8')).replace('%VERSION%', version);
const entry = '  <script type="module" src="/assets/main.js"></script>';
if (!page.includes(entry)) throw new Error('index.html no longer loads /assets/main.js.');
await writeFile(index, page.replace(entry, `${preloads}\n${entry}`));

for (const entry of await readdir(dist, { recursive: true, withFileTypes: true })) {
  if (!entry.isFile() || !['.css', '.html', '.js', '.svg'].includes(extname(entry.name))) continue;
  const path = resolve(entry.parentPath, entry.name);
  const content = await readFile(path);
  await writeFile(`${path}.gz`, gzipSync(content, { level: 9 }));
  await writeFile(`${path}.br`, brotliCompressSync(content, {
    params: {
      [constants.BROTLI_PARAM_QUALITY]: constants.BROTLI_MAX_QUALITY,
      [constants.BROTLI_PARAM_SIZE_HINT]: content.byteLength,
    },
  }));
}

// Lists the SHA-256 of every file, so anyone can compare what a server sends with a
// build of the same release. scripts/verify-client.mjs does the comparison.
const sums = [];
for (const entry of await readdir(dist, { recursive: true, withFileTypes: true })) {
  // Compressed output depends on the zlib build, so only the original files are listed.
  if (!entry.isFile() || entry.name === 'SHA256SUMS' || /\.(?:gz|br)$/u.test(entry.name)) continue;
  const path = resolve(entry.parentPath, entry.name);
  const name = relative(dist, path).split(sep).join('/');
  sums.push(`${createHash('sha256').update(await readFile(path)).digest('hex')}  ${name}`);
}
sums.sort((a, b) => (a.slice(66) < b.slice(66) ? -1 : 1));
await writeFile(resolve(dist, 'SHA256SUMS'), `${sums.join('\n')}\n`);
