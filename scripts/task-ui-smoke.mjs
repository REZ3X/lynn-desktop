import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.LYNN_PLAYWRIGHT_TEST_MODULE || 'playwright');

const browser = await chromium.launch();
try {
  const page = await browser.newPage({ viewport: { width: 328, height: 360 }, deviceScaleFactor: Number(process.env.LYNN_TASK_SCREENSHOT_SCALE || 1) });
  await page.addInitScript(() => {
    globalThis.isTauri = true;
    const callbacks = new Map();
    const listeners = new Map();
    const turns = [];
    const calls = [];
    let callback = 0;
    let run = null;
    let finish;
    const notify = (event, payload) => listeners.get(event)?.forEach(id => callbacks.get(id)?.({ payload }));
    globalThis.taskFixture = { calls };
    globalThis.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'chat' }, currentWebview: { label: 'chat', windowLabel: 'chat' } },
      transformCallback(fn) { callbacks.set(++callback, fn); return callback; },
      async invoke(command, args) {
        calls.push([command, args]);
        if (command === 'plugin:event|listen') {
          listeners.set(args.event, [...(listeners.get(args.event) ?? []), args.handler]);
          return args.handler;
        }
        if (command === 'preview_status') return { connected: true, account: 'fixture', chatgpt: true, gemini: false, provider: 'chatgpt', screenSharing: false };
        if (command === 'chat_history') return turns;
        if (command === 'agent_status') return run;
        if (command === 'window_sharing_status') return { title: null, notice: null, kind: null };
        if (command === 'agent_start') {
          run = { id: 'fixture-task', turn: 1, objective: args.objective || run.objective,
            status: 'waiting_for_approval', model_calls: 2, tool_calls: 2, message: '',
            plan: [{ id: 1, description: 'Find a tutorial', evidence: 1 }, { id: 2, description: 'Open and verify the application', evidence: null }],
            records: [{ id: 1, label: 'Search YouTube', dispatched: true, observation: { effect: 'verified', summary: 'Found a beginner tutorial.' } }],
            approval: { id: 'fixture-approval', label: 'Open Blender (installed application)' } };
          notify('agent-progress', run);
          await new Promise(resolve => { finish = resolve; });
          return turns;
        }
        if (command === 'agent_decide') {
          if (args.task !== run.id || args.approval !== run.approval.id) throw Error('Approval mismatch');
          run = { ...run, approval: null, status: args.accept ? 'succeeded' : 'partial',
            message: args.accept ? 'Blender is open.' : 'Application launch was denied.',
            plan: run.plan.map(step => args.accept ? { ...step, evidence: 1 } : step) };
          turns.splice(0, turns.length, { id: 1, prompt: run.objective, reply: run.message });
          notify('agent-progress', run);
          finish();
        }
        if (command === 'agent_stop') {
          run = { ...run, approval: null, status: args.pause ? 'paused' : 'cancelled', message: 'Task paused.' };
          notify('agent-progress', run);
          finish();
        }
        return null;
      }
    };
  });
  await page.goto(process.env.LYNN_TASK_TEST_URL || 'http://127.0.0.1:15319/');
  await page.getByRole('button', { name: 'Task', exact: true }).click();
  await page.getByRole('textbox', { name: 'Message Lynn' }).fill('Find a tutorial and open Blender');
  await page.getByRole('button', { name: 'Send' }).click();
  await page.getByRole('region', { name: 'Lynn task' }).getByText('Waiting for approval').waitFor();
  await page.getByRole('button', { name: 'Approve', exact: true }).scrollIntoViewIfNeeded();
  if (process.env.LYNN_TASK_SCREENSHOT) await page.screenshot({ path: process.env.LYNN_TASK_SCREENSHOT, omitBackground: true });
  await page.getByRole('button', { name: 'Approve', exact: true }).click();
  await page.getByRole('region', { name: 'Lynn task' }).getByText('Completed', { exact: true }).waitFor();
  assert.equal(await page.getByRole('region', { name: 'Lynn task' }).getByText('Blender is open.').count(), 1);
  await page.getByRole('textbox', { name: 'Message Lynn' }).fill('Find another tutorial');
  await page.getByRole('button', { name: 'Send' }).click();
  await page.getByRole('button', { name: 'Pause', exact: true }).click();
  await page.getByRole('button', { name: 'Resume task' }).waitFor();
  await page.getByRole('button', { name: 'Resume task' }).click();
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
  await page.getByRole('region', { name: 'Lynn task' }).getByText('Stopped', { exact: true }).waitFor();
  const commands = await page.evaluate(() => globalThis.taskFixture.calls.map(([command]) => command));
  assert.equal(commands.filter(command => command === 'agent_start').length, 3);
  assert.ok(commands.includes('agent_decide'));
  assert.equal(commands.filter(command => command === 'agent_stop').length, 2);
  console.log('Task UI: plan, approval, result, pause, resume and stop verified.');
} finally {
  await browser.close();
}
