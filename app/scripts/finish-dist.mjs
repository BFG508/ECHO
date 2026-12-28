// Completes dist/ after compilation: adds the static files and gzip variants.
// Output depends only on file contents, so identical sources give identical builds.
import { cp, readdir, readFile, writeFile } from 'node:fs/promises';
import { dirname, extname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { gzipSync } from 'node:zlib';

const app = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const dist = resolve(app, 'dist');

for (const name of ['index.html', 'styles.css']) {
  await cp(resolve(app, 'public', name), resolve(dist, name));
}

for (const entry of await readdir(dist, { recursive: true, withFileTypes: true })) {
  if (!entry.isFile() || !['.css', '.html', '.js'].includes(extname(entry.name))) continue;
  const path = resolve(entry.parentPath, entry.name);
  await writeFile(`${path}.gz`, gzipSync(await readFile(path), { level: 9 }));
}
