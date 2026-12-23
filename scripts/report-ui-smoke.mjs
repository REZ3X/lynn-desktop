import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.LYNN_PLAYWRIGHT_TEST_MODULE || 'playwright');

const browser = await chromium.launch({ executablePath: process.env.LYNN_TEST_CHROMIUM || undefined });
try {
  const page = await browser.newPage({ viewport: { width: 540, height: 700 } });
  await page.addInitScript(() => {
    globalThis.reportFixture = { attempts: 0, payload: null };
    globalThis.isTauri = true;
    globalThis.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'report' }, currentWebview: { label: 'report', windowLabel: 'report' } },
      async invoke(command, args) {
        if (command === 'report_environment') return { version: '0.2.1', platform: 'Ubuntu 22.04 (x86_64)', provider: 'Signed-out preview' };
        if (command === 'report_open') return null;
        if (command === 'report_submit') {
          const fixture = globalThis.reportFixture;
          fixture.attempts++;
          fixture.payload = args.report;
          if (fixture.attempts === 1) throw Error('Lynn Grow is unavailable. Retry shortly.');
          return { number: 42, url: 'https://github.com/REZ3X/lynn-desktop/issues/42' };
        }
        return null;
      }
    };
  });
  await page.goto(process.env.LYNN_TASK_TEST_URL || 'http://127.0.0.1:15319/');
  await page.getByRole('heading', {name:'Report an issue'}).waitFor();
  await page.getByLabel('Issue title').fill('Fixture report');
  await page.getByLabel('Steps to reproduce').fill('Open the report window');
  await page.getByLabel('What happened?').fill('Synthetic error');
  await page.getByLabel('What did you expect?').fill('Success');
  assert.equal(await page.locator('input[type=file]').count(), 0);
  await page.getByText(/For screenshots or recordings/).waitFor();
  assert.equal(await page.getByRole('button', {name:'Submit report'}).isEnabled(), false);
  await page.getByLabel(/I reviewed the report/).check();
  await page.getByRole('button', {name:'Submit report'}).click();
  await page.getByText(/Lynn Grow is unavailable/).waitFor();
  const first = await page.evaluate(() => globalThis.reportFixture.payload);
  assert.equal(first.provider, 'Signed-out preview');
  assert.equal(first.publicConsent, true);
  assert.equal(first.title, 'Fixture report');
  assert.equal('attachments' in first, false);
  await page.reload();
  await page.getByRole('button', {name:'Retry submission'}).waitFor();
  assert.equal(await page.getByLabel('Issue title').inputValue(), 'Fixture report');
  // Reload resets mocked transport, so prepare its second response.
  await page.evaluate(() => { globalThis.reportFixture.attempts = 1; });
  await page.getByLabel(/I reviewed the report/).check();
  await page.getByRole('button', {name:'Retry submission'}).click();
  await page.getByRole('heading', {name:'Issue #42 submitted'}).waitFor();
  const replay = await page.evaluate(() => globalThis.reportFixture.payload);
  assert.equal(replay.id, first.id);
  assert.equal(replay.submittedAt, first.submittedAt);
  assert.deepEqual(replay, first);
  console.log('Report UI: signed-out fields, text-only fields, consent, persistent failed draft and idempotent retry verified.');
} finally {
  await browser.close();
}
