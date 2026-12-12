// Import from a trusted private launcher, never from project discovery.
import { spawnSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { isAbsolute } from 'node:path';

const entryType = 'org.chaldea.interactive.v1';
const section = 'chaldea_interactive';
const canonical = path => {
  if (!isAbsolute(path)) throw Error('Expected a trusted absolute path');
  return realpathSync(path);
};

function request(binary, data) {
  const child = spawnSync(binary, [], {
    input: JSON.stringify(data), encoding: 'utf8', windowsHide: true,
    timeout: 5000, maxBuffer: 512 * 1024,
  });
  if (child.error) throw child.error;
  if (child.status !== 0) throw Error(child.stderr.trim() || 'Settings unavailable');
  return JSON.parse(child.stdout);
}

export default function interactive(pi, options) {
  const { harness, project, profile, sessionControls = false } = options;
  if (harness !== 'omp' && harness !== 'pi') throw Error('Unknown Chaldea host');
  const binary = canonical(options.binary);
  const worktree = canonical(options.worktree);
  const roots = { harness, project, profile, worktree,
    global: canonical(options.global), host: canonical(options.host) };
  let generation = 0;
  let pending = false;

  function active(ctx) {
    return ctx.mode === 'tui' && ctx.hasUI &&
      (harness === 'omp' ? ctx.agent?.kind === 'main' : ctx.agent === undefined);
  }

  // Only the selected native path can supply state. New session IDs (including
  // copied forks) start clean. Never walk back past a corrupt latest record.
  function view(ctx) {
    if (!active(ctx) || canonical(ctx.cwd) !== worktree) throw Error('Inactive Chaldea project');
    const sm = ctx.sessionManager;
    const session = sm.getSessionId();
    const leaf = sm.getLeafId() ?? 'root';
    const entry = sm.getBranch().findLast(e => e.type === 'custom' && e.customType === entryType);
    const data = { ...roots, session, leaf, branch: leaf, explicit: false };
    if (entry) {
      if (typeof entry.data !== 'string') throw Error('Invalid Chaldea checkpoint');
      const record = JSON.parse(entry.data);
      if (record.identity.native_session === session) {
        data.branch = entry.parentId ?? 'root';
        data.checkpoint = entry.data;
      }
    }
    return data;
  }

  function warn(ctx, error) {
    ctx.ui.notify(`Chaldea unavailable: ${JSON.stringify(error.message)}`, 'warning');
  }

  // Do not cache a prior branch's effective values, including on load failure.
  for (const name of ['session_start', 'session_tree', 'session_compact',
    ...(harness === 'omp' ? ['session_switch', 'session_branch', 'session_clear'] : [])]) {
    pi.on(name, (_, ctx) => {
      generation++;
      if (!active(ctx)) return;
      try { request(binary, view(ctx)); } catch (error) { warn(ctx, error); }
    });
  }
  pi.on('session_shutdown', () => { generation++; });

  pi.on('before_agent_start', (event, ctx) => {
    if (!active(ctx) || event.reason === 'revive') return;
    try {
      const data = view(ctx);
      data.explicit = /^\s*\/?chal[:-][a-z-]+(?:\s|$)/i.test(event.prompt);
      const { section: text } = request(binary, data);
      if (harness === 'pi') {
        const opts = event.systemPromptOptions;
        if (!opts?.sections || opts.forceSystemPrompt) throw Error('Cannot compose Pi prompt');
        if (text) opts.sections[section] = text;
        else delete opts.sections[section];
      } else if (text) {
        const base = event.systemPrompt;
        if (Array.isArray(base)) return { systemPrompt: [...base, text] };
        if (typeof base === 'string') return { systemPrompt: `${base}\n\n${text}` };
        throw Error('Unknown OMP prompt shape');
      }
    } catch (error) { warn(ctx, error); }
  });

  async function control(line, ctx) {
    if (!active(ctx)) return;
    if (pending) return warn(ctx, Error('A confirmation is pending'));
    const opened = generation;
    try {
      const data = view(ctx);
      const input = { ...data, command: line };
      if (sessionControls === true) {
        input.event = data.checkpoint ? JSON.parse(data.checkpoint).last_event + 1 : 1;
      }
      let reply = request(binary, input);
      const preview = reply.result.preview;
      if (preview && preview.scope !== 'session') {
        ctx.ui.notify(`Preview only (no writer isolation): ${JSON.stringify(preview)}`, 'info');
        return;
      }
      if (reply.checkpoint || preview) {
        pending = true;
        const change = preview ?? { scope: 'session', command: line, after: reply.result.effective.mode };
        if (!await ctx.ui.confirm('Change Chaldea session?', JSON.stringify(change))) return;
        if (generation !== opened || JSON.stringify(view(ctx)) !== JSON.stringify(data)) {
          throw Error('Session changed during confirmation');
        }
        const fresh = request(binary, { ...input, confirmed_reset: preview });
        if (!preview && JSON.stringify(fresh) !== JSON.stringify(reply)) throw Error('Stale preview');
        reply = fresh;
        if (reply.checkpoint) {
          pi.appendEntry(entryType, reply.checkpoint);
          if (view(ctx).checkpoint !== reply.checkpoint) throw Error('Session entry not accepted');
        }
      }
      ctx.ui.notify(JSON.stringify(reply.result), 'info');
    } catch (error) { warn(ctx, error); }
    finally { pending = false; }
  }

  for (const name of ['mode', 'settings', 'status']) {
    pi.registerCommand(`chal-${name}`, {
      description: `Chaldea ${name} (standalone interactive session)`,
      handler: (args, ctx) => control(`chal:${name} ${args}`, ctx),
    });
  }
}
