// Checks that an ECHO server sends exactly the client of a local build.
//
//   npm run build --prefix app
//   node app/scripts/verify-client.mjs https://echo.example.com
//
// Build from the release tag that the server reports in its footer. Exit status 0
// means every file matched.
import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const base = process.argv[2];
if (base === undefined || !/^https?:\/\//u.test(base)) {
  console.error('Usage: node app/scripts/verify-client.mjs <server URL>');
  process.exit(2);
}

const dist = resolve(dirname(fileURLToPath(import.meta.url)), '..', 'dist');
const sums = (await readFile(resolve(dist, 'SHA256SUMS'), 'utf8')).trim().split('\n');
let mismatches = 0;
for (const line of sums) {
  const expected = line.slice(0, 64);
  const name = line.slice(66);
  const path = name === 'index.html' ? '/' : `/${name}`;
  const response = await fetch(new URL(path, base), {
    headers: { 'Accept-Encoding': 'identity' },
    cache: 'no-store',
  });
  const actual = createHash('sha256').update(Buffer.from(await response.arrayBuffer())).digest('hex');
  if (!response.ok || actual !== expected) {
    mismatches += 1;
    console.log(`DIFFERENT  ${name} (HTTP ${response.status})`);
  } else {
    console.log(`ok         ${name}`);
  }
}
if (mismatches > 0) {
  console.error(`${mismatches} of ${sums.length} files differ from this build.`);
  process.exit(1);
}
console.log(`All ${sums.length} files match this build.`);
