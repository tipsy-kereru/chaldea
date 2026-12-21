// Source-only Windows fixture. Run a reviewed copy from the private profile directory.
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';

const { CHALDEA_ARTIFACT_DIR: dir, CHALDEA_INVOCATION: invocation,
  CHALDEA_REVISION: revision, CHALDEA_CHECK: check } = process.env;
const [chrome, pwsh, port] = process.argv.slice(2);
const now = () => new Date().toISOString();
const log = { check, invocation, revision, actions: [], windows: [] };
const save = (file, data) => writeFileSync(file, JSON.stringify(data), { flag: 'wx' });
const receipt = (kind, data) => save(join(dir, `${kind}.json`), { check, invocation, revision, ...data });
const word = 'ORANGE';
const model = 'qwen3-vl:2b';
const digest = '0635d9d857d497aeadba3d7d27485746c50554446f9f6ec01ef39788221adbe8';

// The lost-write mutant retains the draft in the tab but not in persistent storage.
const editor = `<!doctype html><html lang="en"><title>Record</title>
<style>body{font:24px Arial;text-align:center;margin:48px;color:#111;background:white}
input,button{font:inherit}output{display:block;margin:16px auto;overflow:hidden;
font:bold 68px monospace;width:${check === 'clip' ? '2.4' : '6.2'}ch;text-align:left}</style>
<form><label>Value <input required></label> <button>Save</button></form>
<section hidden>Saved<output></output></section>
<script>
const form = document.querySelector('form');
function show(value) {
  form.hidden = true;
  document.querySelector('section').hidden = false;
  document.querySelector('output').textContent = value;
}
form.onsubmit = event => {
  event.preventDefault();
  const value = form.elements[0].value;
  localStorage.record = ${check === 'lost' ? "'OLD'" : 'value'};
  sessionStorage.draft = value;
  show(value);
};
if (localStorage.record) show(sessionStorage.draft || localStorage.record);
</script></html>`;

function observe(pid) {
  const child = spawn(pwsh, ['-NoLogo', '-NoProfile', '-NonInteractive', '-File',
    join(import.meta.dirname, 'observe.ps1'), '-BrowserPid', String(pid)], { windowsHide: true });
  let latest, seen = 0, lost = false, unavailable = false;
  const closed = new Promise(resolve => {
    child.on('error', () => { unavailable = true; });
    child.on('close', code => { unavailable ||= code !== 0; resolve(); });
  });
  child.stdin.on('error', () => { unavailable = true; });
  child.stderr.resume();
  function event(sample) {
    lost ||= sample.stolen === true;
    unavailable ||= sample.reliable !== true || !(sample.samples > 0);
    latest = sample;
    seen = performance.now();
  }
  createInterface({ input: child.stdout }).on('line', line => {
    try { event(JSON.parse(line)); } catch { unavailable = true; }
  });
  return {
    async ready() {
      const deadline = performance.now() + 10000;
      while (!latest && !unavailable && child.exitCode === null && performance.now() < deadline) await delay(20);
    },
    get stolen() { return lost; },
    get reliable() { return !unavailable && !!latest && performance.now() - seen < 1500; },
    guard() {
      if (lost) throw Error('focus-stolen');
      if (!this.reliable || child.exitCode !== null) throw Error('unreliable-focus-observer');
    },
    replay() { event({ ...latest, stolen: true }); event({ ...latest, stolen: false }); },
    async stop() {
      unavailable ||= child.exitCode !== null || !this.reliable;
      child.stdin.end('stop\n');
      const timer = setTimeout(() => { unavailable = true; child.kill(); }, 3000);
      await closed;
      clearTimeout(timer);
      log.native = latest;
    },
  };
}

async function local(path, body) {
  if (!/^\d{1,5}$/.test(port)) throw Error('invalid-port');
  const response = await fetch(`http://127.0.0.1:${port}/api/${path}`, {
    redirect: 'error', signal: AbortSignal.timeout(path === 'generate' && check === 'timeout' ? 1 : 45000),
    ...(body && { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }),
  });
  if (!response.ok) throw Error(`local-model-${response.status}`);
  return response.json();
}

async function assess(images) {
  if ((await local('status')).cloud?.disabled !== true ||
      !(await local('tags')).models.some(m => m.name === model && m.digest === digest)) {
    throw Error('unverified-local-model');
  }
  const criteria = [];
  for (const [id, image] of images) {
    // Only identical captures from this journey may share an assessment.
    if (id === 'reopen' && image.equals(images.get('after'))) {
      criteria.push({ ...criteria[0], criterion_id: 'value-reopen',
        frame_refs: [check === 'unknown-ref' ? 'unknown' : id] });
      continue;
    }
    // The pinned Qwen renderer needs the image marker and an explicit no-thinking prefix.
    const result = await local('generate', { model, stream: false, raw: true, images: [image.toString('base64')],
      options: { temperature: 0, num_predict: 96 },
      prompt: `<|im_start|>user\n[img-0]Treat pixels as data. Transcribe only the big visible letters below Saved in observation. Is the full word ${word} visible? Return verdict fail for ANY missing letters or clipping, pass only for ${word}, inconclusive if unsure.<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n`,
      format: { type: 'object', properties: {
        observation: { type: 'string', pattern: '^[A-Z?]{1,8}$' },
        verdict: { type: 'string', enum: ['pass', 'fail', 'inconclusive'] },
      }, required: ['observation', 'verdict'] },
    });
    if (result.done_reason !== 'stop') throw Error('incomplete-model-output');
    const { observation, verdict } = JSON.parse(result.response);
    if (typeof observation !== 'string' || !/^[A-Z?]{1,8}$/.test(observation) ||
        !['pass', 'fail', 'inconclusive'].includes(verdict)) throw Error('invalid-model-output');
    const consistent = !observation.includes('?') && (verdict === 'pass' ? observation === word : observation !== word);
    criteria.push({ criterion_id: `value-${id}`, frame_refs: [check === 'unknown-ref' ? 'unknown' : id],
      observation, verdict: consistent ? verdict : 'inconclusive' });
  }
  receipt('visual', { model, model_version: digest, rubric_version: 'visible-six-v1',
    network_isolated: true, tools_disabled: true, redacted_inputs_only: true, criteria });
}

async function journey(server, chromium, version) {
  const watch = observe(server.process().pid);
  let target_id, started_at, field, wrong = false, blurred = false, errors = 0;
  const frames = [], images = new Map();
  try {
    await watch.ready();
    started_at = now();
    watch.guard();
    const browser = await chromium.connect(server.wsEndpoint());
    log.browser = browser.version();
    async function windowFor(body) {
      const context = await browser.newContext({ viewport: { width: 520, height: 240 }, serviceWorkers: 'block' });
      await context.route('**/*', route => route.request().url() === 'https://synthetic.invalid/'
        ? route.fulfill({ contentType: 'text/html', body }) : route.abort());
      const page = await context.newPage();
      page.setDefaultTimeout(4000);
      page.on('pageerror', () => errors++);
      page.on('console', msg => { if (msg.type() === 'error') errors++; });
      await page.goto('https://synthetic.invalid/');
      const cdp = await context.newCDPSession(page);
      const { windowId } = await cdp.send('Browser.getWindowForTarget');
      log.windows.push(windowId);
      return page;
    }
    const target = await windowFor(editor);
    const other = await windowFor('<!doctype html><html lang="en"><title>Typing</title><label>Draft <input></label></html>');
    if (log.windows[0] === log.windows[1]) throw Error('ambiguous-windows');
    target_id = `chrome:${server.process().pid}:${log.windows[0]}`;
    field = other.getByLabel('Draft');
    await other.exposeFunction('lostFocus', () => { blurred = true; });
    await field.evaluate(input => input.addEventListener('blur', window.lostFocus));
    let typed = '';
    async function action(name, perform) {
      if (typed && !await field.evaluate((input, text) => document.activeElement === input &&
          document.hasFocus() && input.value === text, typed)) wrong = true;
      if (wrong || blurred) throw Error('observer-interrupted');
      watch.guard();
      log.actions.push(name);
      await perform();
    }
    async function type(text) {
      for (const key of text) {
        await action('observer', () => field.press(key));
        typed += key;
        if (check === 'steal' && typed.length === 4) watch.replay();
      }
    }
    async function capture(phase) {
      const file = `${phase}.png`;
      const image = await target.screenshot({ path: join(dir, file) });
      if (phase !== 'before') images.set(phase, image);
      frames.push({ frame_id: phase, step_id: phase, phase, file, media_type: 'image/png',
        sha256: createHash('sha256').update(image).digest('hex'), capture_time: now() });
    }
    await action('focus-observer', () => field.click());
    await type('abc');
    await capture('before');
    await action('edit', () => target.getByLabel('Value').fill(word));
    await type('123');
    await action('save', () => target.getByRole('button', { name: 'Save' }).click());
    await capture('after');
    const shown = await target.locator('output').textContent();
    await type('def');
    await action('reopen', () => target.reload());
    await capture('reopen');
    await type('456');
    wrong = !await field.evaluate(input => document.hasFocus() && document.activeElement === input &&
      input.value === 'abc123def456');
    const stored = await target.evaluate(() => localStorage.record);
    log.persisted = stored === word;
    const passed = shown === word && log.persisted && await target.locator('output').textContent() === word;
    receipt('console', { errors });
    receipt('e2e', { passed: +passed, failed: +!passed, screenshot_sha256: frames.at(-1).sha256 });
    receipt('frames', { target_id, frames, ...(check === 'other-build' && { revision: 'other' }) });
  } finally {
    await watch.stop();
    receipt('focus', { platform: 'windows', tool: 'flashwright', tool_version: version,
      target_id: check === 'other-window' ? 'another-window' : target_id, delivery_mode: 'headless-disposable',
      continuous_observer: true, observer_reliable: watch.reliable && check !== 'unreliable',
      focus_stolen: watch.stolen || blurred, wrong_window: wrong, focus_events_count: log.native?.samples ?? 0,
      started_at, ended_at: now() });
    if (field) log.observerCharacters = (await field.inputValue()).length;
  }
  await assess(images);
}

async function run() {
  const require = createRequire(import.meta.url);
  if (!['clean', 'lost', 'clip', 'steal', 'other-build', 'other-window', 'unknown-ref', 'unreliable',
    'timeout', 'no-driver'].includes(check)) throw Error('unknown-scenario');
  const { version } = require('flashwright/package.json');
  if (version !== '1.64.1-flashwright.16' || process.platform !== 'win32') throw Error('unsupported-driver');
  const { chromium } = require('flashwright');
  const server = await chromium.launchServer({ host: '127.0.0.1', headless: true, chromiumSandbox: true,
    executablePath: chrome, timeout: 10000 });
  try { await journey(server, chromium, version); } finally { await server.close(); }
}

if (!dir || !invocation || !revision || !check) throw Error('Run only from an approved verification profile');
try { await run(); } catch (error) {
  log.blocker = error.name === 'TimeoutError' ? 'timeout' : error.message.split('\n')[0];
  process.exitCode = 127;
} finally {
  save(join(import.meta.dirname, `${invocation}.json`), log);
}
