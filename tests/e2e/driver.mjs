// Thin Playwright adapter. Each request and reply occupies one line.
import { createInterface } from 'node:readline';
import { chromium, firefox, webkit } from 'playwright';

const browser = await ({ chromium, firefox, webkit })[process.argv[2]].launch();
try {
  const context = await browser.newContext();
  // Generous because several browsers may start at once on a small machine.
  context.setDefaultTimeout(30000);
  // Every error, warning and uncaught exception of every page, for the `problems` command.
  // The only expected ones are Chromium's notes about the 404 that a refused reveal gets.
  const problems = [];
  context.on('console', (message) => {
    if (!['error', 'warning'].includes(message.type())) return;
    const { url } = message.location();
    if (/responded with a status of 404/u.test(message.text()) && /\/api\/echoes\/[^/]+\/reveal$/u.test(url)) return;
    problems.push(`${message.type()}: ${message.text()} (${url})`);
  });
  context.on('weberror', (error) => problems.push(`exception: ${error.error().message}`));
  let page;
  for await (const line of createInterface({ input: process.stdin })) {
    const [method, target, arg] = line.split('\t');
    let result;
    switch (method) {
      case 'page':
        page = await context.newPage();
        break;
      case 'goto':
        await page.goto(target, { waitUntil: 'load' }).catch(error => {
          if (error.name !== 'TimeoutError') throw error;
          return page.goto(target, { waitUntil: 'load' });
        });
        break;
      case 'hash': await page.evaluate(hash => { location.hash = hash; }, target); break;
      case 'key': await page.keyboard.press(target); break;
      case 'evaluate': result = await page.evaluate(target); break;
      case 'problems': result = problems.splice(0).join('\n'); break;
      default: {
        const [kind, name] = target.split('|');
        const locator = !name ? page.locator(target)
          : kind === 'label' ? page.getByLabel(name)
          : kind === 'text' ? page.getByText(name)
          : page.getByRole(kind, { name, exact: kind === 'textbox' });
        result = await locator[method](arg);
      }
    }
    console.log(JSON.stringify(result ?? null));
  }
} finally {
  await browser.close();
}
