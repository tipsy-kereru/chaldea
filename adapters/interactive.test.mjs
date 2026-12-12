import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import interactive from './interactive.mjs';

test('a managed child registers neither controls nor standalone guidance', t => {
  const key = 'CHALDEA_MANAGED_TURN';
  const prior = process.env[key];
  t.after(() => {
    if (prior === undefined) delete process.env[key];
    else process.env[key] = prior;
  });
  process.env[key] = '1';
  const registered = [];
  interactive({ on: name => registered.push(name), registerCommand: name => registered.push(name) });
  assert.deepEqual(registered, []);
});

const binary = fileURLToPath(new URL('../target/release/chaldea-interactive' +
  (process.platform === 'win32' ? '.exe' : ''), import.meta.url));
function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), 'chaldea-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const dir = name => { const path = join(root, name); mkdirSync(path); return path; };
  const options = { binary, project: 'test', profile: 'personal',
    worktree: dir('project'), global: dir('user'), host: dir('machine') };
  const file = join(options.worktree, '.chaldea-settings.json');
  writeFileSync(file, '{"version":1,"mode":"auto"}');
  return { file, open(harness, sessionControls = true, branch = []) {
    const handlers = new Map();
    const notices = [];
    let id = 'original';
    const ctx = { mode: 'tui', hasUI: true, cwd: options.worktree,
      agent: harness === 'omp' ? { kind: 'main' } : undefined,
      ui: { confirm: async () => true, notify: text => notices.push(text) },
      sessionManager: { getSessionId: () => id, getBranch: () => branch,
        getLeafId: () => branch.at(-1)?.id ?? null } };
    interactive({
      on: (name, fn) => handlers.set(name, fn),
      registerCommand: (name, cmd) => handlers.set(name, cmd.handler),
      appendEntry: (customType, data) => branch.push({ type: 'custom', customType, data,
        id: `n${branch.length}`, parentId: ctx.sessionManager.getLeafId() }),
    }, { ...options, harness, sessionControls });
    const call = (name, args) => handlers.get(name)(args, ctx);
    return { branch, ctx, notices, call, switchTo: session => { id = session; call('session_start'); },
      prepare: event => call('before_agent_start', event) };
  } };
}

test('fresh native prompts preserve other extensions and isolate active branches', async t => {
  const { open, file } = fixture(t);
  const omp = open('omp');
  const pi = open('pi');
  const base = ['first', 'second'];
  const event = { systemPrompt: base, prompt: 'quoted chal:mode off' };
  await omp.call('chal-mode', 'supervised');
  const expected = omp.prepare(event).systemPrompt;
  assert.deepEqual(expected.slice(0, -1), base);
  assert.match(expected.at(-1), /Chaldea supervised/);
  assert.deepEqual(omp.prepare(event).systemPrompt, expected);
  const fork = omp.branch.slice();
  await omp.call('chal-mode', 'off');
  assert.equal(omp.prepare(event), undefined);
  const resumed = open('omp', true, fork);
  resumed.call('session_compact');
  assert.deepEqual(resumed.prepare(event).systemPrompt, expected);
  resumed.switchTo('new-session');
  assert.match(resumed.prepare(event).systemPrompt.at(-1), /Chaldea auto/);
  const sections = { foreign: 'keep' };
  const piEvent = { systemPromptOptions: { sections } };
  pi.prepare(piEvent);
  pi.prepare(piEvent);
  assert.match(sections.chaldea_interactive, /Chaldea auto/);
  writeFileSync(file, '{"version":1,"mode":"off"}');
  pi.prepare(piEvent);
  assert.deepEqual(sections, { foreign: 'keep' });
  assert.deepEqual(pi.branch, []);
});

test('session edits require a fresh dialog; durable operations only preview', async t => {
  const { open, file } = fixture(t);
  const pi = open('pi');
  const before = readFileSync(file);
  await pi.call('chal-mode', 'project off');
  assert.match(pi.notices.at(-1), /Preview only/);
  assert.deepEqual(readFileSync(file), before);
  pi.ctx.ui.confirm = async () => false;
  await pi.call('chal-mode', 'off');
  pi.ctx.ui.confirm = async () => { pi.call('session_tree'); return true; };
  await pi.call('chal-mode', 'manual');
  assert.match(pi.notices.at(-1), /Session changed/);
  assert.deepEqual(pi.branch, []);
  pi.ctx.ui.confirm = async () => true;
  await pi.call('chal-mode', 'off');
  pi.ctx.ui.confirm = async () => { writeFileSync(file, '{"version":1,"mode":"manual"}'); return true; };
  await pi.call('chal-settings', 'reset session mode');
  assert.match(pi.notices.at(-1), /stale reset/);
  pi.ctx.ui.confirm = async () => true;
  await pi.call('chal-settings', 'reset session mode');
  await pi.call('chal-status', '');
  const status = JSON.parse(pi.notices.at(-1));
  assert.equal(status.loaded.mode.value, 'manual');
  assert.equal(status.delivered, null);
  assert.equal(status.enforced, null);
});

test('a set rechecks the displayed inherited value and its source', async t => {
  const { open, file } = fixture(t);
  const pi = open('pi');
  let shown;
  pi.ctx.ui.confirm = async (_, message) => {
    shown = JSON.parse(message);
    writeFileSync(file, '{"version":1,"mode":"off"}');
    return true;
  };
  await pi.call('chal-mode', 'supervised');
  assert.deepEqual(shown, { scope: 'session', target: 'current_session', key: 'mode',
    old: null, new: 'supervised', before: { value: 'auto', sources: ['project'] },
    after: { value: 'supervised', sources: ['session'] } });
  assert.match(pi.notices.at(-1), /Stale preview/);
  assert.deepEqual(pi.branch, []);
});

test('only valid copied history can start clean; damaged latest records block edits', async t => {
  const { open } = fixture(t);
  const omp = open('omp');
  await omp.call('chal-mode', 'off');
  const event = { systemPrompt: ['base'] };
  omp.switchTo('fork');
  assert.match(omp.prepare(event).systemPrompt.at(-1), /Chaldea auto/);
  const entry = omp.branch.at(-1);
  const original = JSON.parse(entry.data);
  for (const damaged of [{ identity: {} }, { ...original, preferences: '{' },
    { ...original, identity: { ...original.identity, profile: 'another' } }]) {
    entry.data = JSON.stringify(damaged);
    assert.equal(omp.prepare(event), undefined);
    assert.match(omp.notices.at(-1), /Chaldea unavailable/);
    await omp.call('chal-mode', 'supervised');
    assert.match(omp.notices.at(-1), /Chaldea unavailable/);
    assert.deepEqual(omp.branch, [entry]);
  }
});

test('no authority from headless, child, read-only or broken inputs', async t => {
  const { open, file } = fixture(t);
  const omp = open('omp', false);
  await omp.call('chal-mode', 'supervised');
  assert.match(omp.notices.at(-1), /direct human control required/);
  for (const mode of ['print', 'rpc', 'json', 'tui']) {
    omp.ctx.mode = mode;
    if (mode === 'tui') omp.ctx.agent.kind = 'sub';
    assert.equal(omp.prepare({ systemPrompt: ['base'] }), undefined);
    await omp.call('chal-mode', 'auto');
  }
  assert.equal(omp.notices.length, 1);
  assert.deepEqual(omp.branch, []);
  const pi = open('pi');
  writeFileSync(file, '{');
  await pi.call('chal-status', '');
  assert.match(JSON.parse(pi.notices.at(-1)).conflicts[0], /invalid Project/);
  assert.equal(readFileSync(file, 'utf8'), '{');
});
