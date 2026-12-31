// Renders social-preview.html to .github/assets/social-preview.png at 1280 by 640 pixels.
// It uses the Playwright copy of the browser tests:
//   npm ci --prefix tests/e2e
//   node brand/social-preview/render.mjs
import { createRequire } from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { dirname, join } from 'node:path';

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..');
const require = createRequire(join(root, 'tests', 'e2e', 'package.json'));
const { chromium } = require('playwright');

const output = join(root, '.github', 'assets', 'social-preview.png');
const browser = await chromium.launch();
try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 640 }, deviceScaleFactor: 1 });
  await page.goto(pathToFileURL(join(here, 'social-preview.html')).href);
  await page.evaluate(() => document.fonts.ready);
  if (!(await page.evaluate(() => document.fonts.check('700 128px "Atkinson Next"')))) {
    throw new Error('Atkinson Next did not load');
  }
  await page.screenshot({ path: output, clip: { x: 0, y: 0, width: 1280, height: 640 } });
  console.log(`Wrote ${output}`);
} finally {
  await browser.close();
}
