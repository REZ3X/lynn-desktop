import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.LYNN_PLAYWRIGHT_TEST_MODULE || 'playwright');

const browser = await chromium.launch({ executablePath: process.env.LYNN_TEST_CHROMIUM || undefined });
try {
  const page = await browser.newPage({ viewport: { width: 328, height: 360 }, deviceScaleFactor: Number(process.env.LYNN_TASK_SCREENSHOT_SCALE || 1) });
  await page.addInitScript(() => {
    globalThis.isTauri = true;
    const callbacks = new Map();
    const listeners = new Map();
    const turns = [];
    const taskAccess = { connectors: [], folders: [] };
    const calls = [];
    let callback = 0;
    let run = JSON.parse(sessionStorage.getItem('fixture-task') || 'null');
    const publish = () => {
      sessionStorage.setItem('fixture-task', JSON.stringify(run));
      notify('agent-progress', run);
    };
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
        if (command === 'task_access_status') return structuredClone(taskAccess);
        if (command === 'task_connector_add') {
          taskAccess.connectors.push({ id: 'echo-fixture', configuration: args.configuration, status: 'disconnected', tools: [] });
          return 'echo-fixture';
        }
        if (command === 'task_connector_connect') {
          const connector = taskAccess.connectors.find(entry => entry.id === args.id);
          connector.status = 'connected';
          connector.tools = ['echo'];
        }
        if (command === 'task_connector_disconnect') {
          const connector = taskAccess.connectors.find(entry => entry.id === args.id);
          connector.status = 'disconnected';
          connector.tools = [];
        }
        if (command === 'task_folder_pick') {
          taskAccess.folders.push({ id: 'documents-fixture', label: 'Notes', path: '/home/fixture/Notes', writable: args.writable });
          return true;
        }
        if (command === 'task_folder_revoke') taskAccess.folders = taskAccess.folders.filter(folder => folder.id !== args.id);
        if (command === 'agent_start') {
          const previous = run;
          const turn = args.resumeId ? previous.turn : (previous?.turn ?? 0) + 1;
          run = { id: `fixture-task-${turn}`, turn, objective: args.objective || previous.objective,
            status: 'waiting_for_approval', model_calls: 2, tool_calls: 2, message: '',
            plan: [{ id: 1, description: 'Find a tutorial', evidence: 1 }, { id: 2, description: 'Open and verify the application', evidence: null }],
            records: [{ id: 1, label: 'Search YouTube', dispatched: true, observation: { effect: 'verified', summary: 'Found a beginner tutorial.' } }],
            approval: { id: 'fixture-approval', label: 'Open Blender (installed application)' },
            chibi_revision: args.resumeId ? previous.chibi_revision + 1 : 1, chibis: [
              { id: 'tutorial', objective: 'Research the tutorial', status: 'running', progress: 'Reading results', result: '' },
              { id: 'app', objective: 'Locate Blender', status: 'running', progress: 'Checking launchers', result: '' },
            ] };
          publish();
          await new Promise(resolve => { finish = resolve; });
          return turns;
        }
        if (command === 'agent_stop_chibi') {
          if (args.task !== run.id || args.child !== 'tutorial') throw Error('Child mismatch');
          const older = run;
          run = { ...run, chibi_revision: 2, chibis: run.chibis.map(child =>
            child.id === args.child ? { ...child, status: 'cancelled', result: 'Assignment stopped.' } : child) };
          sessionStorage.setItem('fixture-task', JSON.stringify(run));
          notify('agent-chibis', { ...run, task: run.id });
          notify('agent-progress', older);
        }
        if (command === 'agent_decide') {
          if (args.task !== run.id || args.approval !== run.approval.id) throw Error('Approval mismatch');
          run = { ...run, approval: null, status: args.accept ? 'succeeded' : 'partial',
            message: args.accept ? 'Blender is open.' : 'Application launch was denied.',
            plan: run.plan.map(step => args.accept ? { ...step, evidence: 1 } : step) };
          turns.splice(0, turns.length, { id: 1, prompt: run.objective, reply: run.message });
          publish();
          finish?.();
        }
        if (command === 'agent_stop') {
          run = { ...run, approval: null, status: args.pause ? 'paused' : 'cancelled', message: 'Task paused.' };
          publish();
          finish?.();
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
  const children = page.getByRole('region', { name: 'Chibi Lynn assignments' });
  await children.getByText('Research the tutorial').waitFor();
  await children.getByRole('button', { name: 'Stop Chibi 1' }).click();
  await children.getByText('Assignment stopped.', { exact: true }).waitFor();
  await children.getByRole('button', { name: 'Stop Chibi 2' }).waitFor();
  await page.reload();
  await children.getByText('Assignment stopped.', { exact: true }).waitFor();
  await children.getByRole('button', { name: 'Stop Chibi 2' }).waitFor();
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
  assert.equal(commands.filter(command => command === 'agent_start').length, 2);
  assert.ok(commands.includes('agent_decide'));
  assert.equal(commands.filter(command => command === 'agent_stop').length, 2);
  await page.getByRole('button', { name: 'Options', exact: true }).click();
  const access = page.getByRole('region', { name: 'Task access' });
  await access.getByRole('button', { name: 'Add MCP connector' }).click();
  await access.getByLabel('Name', { exact: true }).fill('Reference server');
  await access.getByLabel('Executable path').fill('/usr/bin/node');
  await access.getByLabel('Arguments, one per line').fill('/opt/reference/dist/index.js');
  await access.getByRole('button', { name: 'Save connector' }).click();
  await access.getByRole('button', { name: 'Connect', exact: true }).click();
  await access.getByText('1 available tool').click();
  await access.getByText('echo', { exact: true }).waitFor();
  await access.getByRole('button', { name: 'Disconnect' }).click();
  await access.getByText('Disconnected', { exact: true }).waitFor();
  await access.getByLabel('Allow writing').check();
  await access.getByRole('button', { name: 'Choose folder' }).click();
  await access.getByText('Read and write', { exact: true }).waitFor();
  await access.getByRole('button', { name: 'Revoke access to Notes' }).click();
  await access.getByText('Notes', { exact: true }).waitFor({ state: 'detached' });
  console.log('Task UI: approvals, Chibi cancellation, pause, resume, connector connection and folder revocation verified.');
} finally {
  await browser.close();
}
