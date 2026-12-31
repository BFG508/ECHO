// Thin Playwright adapter. Each request and reply occupies one line.
import { createInterface } from 'node:readline';
import { chromium, firefox, webkit } from 'playwright';

const browser = await ({ chromium, firefox, webkit })[process.argv[2]].launch();
try {
  const context = await browser.newContext();
  // Up to four browsers run at once, and three of them may be hashing with Argon2id.
  // On a 4-core CI runner, one WebKit step needed more than 30 seconds.
  context.setDefaultTimeout(60000);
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
    try {
      switch (method) {
        case 'page':
          page = await context.newPage();
          break;
        case 'goto':
          // Firefox sometimes never fires `load` in a new tab, and a second navigation
          // works. The first try is short, so this costs 10 seconds instead of the
          // full timeout, which slowed the other browsers on a busy CI runner.
          await page.goto(target, { waitUntil: 'load', timeout: 10000 }).catch(error => {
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
    } catch (error) {
      // Standard error reaches the test output. It shows what the page showed instead.
      const text = await page?.locator('#app').innerText({ timeout: 1000 }).catch(() => '(unreadable)');
      console.error([
        `${process.argv[2]} failed at: ${method} ${target ?? ''}`,
        `URL: ${page?.url() ?? '(no page)'}`,
        `Page text: ${text ?? '(no page)'}`,
        `Console problems: ${problems.join(' | ') || 'none'}`,
      ].join('\n'));
      throw error;
    }
    console.log(JSON.stringify(result ?? null));
  }
} finally {
  await browser.close();
}
