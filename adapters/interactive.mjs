// Import from a trusted private launcher, never from project discovery.
import { spawnSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { isAbsolute } from 'node:path';

const entryType = 'org.chaldea.interactive.v1';
const section = 'chaldea_interactive';
const skills = new Set(`run route init context discover plan investigate implement debug refactor
  verify review security-review review-triage ci-gate risk recovery review-eval respond update
  harness optimize persistent ratchet ruminate meditate`.split(/\s+/));

function progress(phases) {
  if (!Array.isArray(phases)) return;
  const index = phases.findIndex(p => Array.isArray(p?.tasks) && p.tasks.some(t => t?.status === 'in_progress'));
  const name = phases[index]?.name;
  if (typeof name !== 'string') return;
  const match = /^chal:([a-z-]+)( R[1-3])?$/.exec(name);
  if (!match || !skills.has(match[1]) || (match[2] && !['review', 'security-review'].includes(match[1]))) return;
  return `${match[1]}${match[2] ?? ''} ${index + 1}/${phases.length}`;
}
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
  if (process.env.CHALDEA_MANAGED_TURN === '1') return;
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
      data.branch = entry.parentId ?? 'root';
      data.checkpoint = entry.data;
    }
    return data;
  }

  let footer;
  let stage;
  let focused = true;

  function render(ctx) {
    if (harness !== 'omp' || !active(ctx)) return;
    const text = focused && footer ? `Chaldea: ${stage ? `${stage} · ` : ''}${footer}` : undefined;
    ctx.ui.setStatus?.('chaldea', text);
  }

  function display(ctx, mode, memory, version) {
    if (harness !== 'omp') return;
    footer = mode && `${mode.toUpperCase()} · ${memory} · v${version}`;
    if (!footer) stage = undefined;
    render(ctx);
  }

  function prepare(ctx, data) {
    const reply = request(binary, data);
    display(ctx, reply.mode, reply.memory, reply.version);
    return reply.section;
  }

  if (harness === 'omp') {
    pi.on('agent_view_changed', ({ agentId }, ctx) => {
      focused = agentId === undefined;
      render(ctx);
    });
    pi.on('tool_result', (event, ctx) => {
      if (!active(ctx) || event.toolName !== 'todo' || event.isError || !footer) return;
      stage = progress(event.details?.phases);
      render(ctx);
    });
    pi.on('agent_end', (_, ctx) => {
      stage = undefined;
      render(ctx);
    });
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
      stage = footer = undefined;
      try { prepare(ctx, view(ctx)); } catch (error) { render(ctx); warn(ctx, error); }
    });
  }
  pi.on('session_shutdown', (_, ctx) => {
    generation++;
    stage = footer = undefined;
    render(ctx);
  });

  pi.on('before_agent_start', (event, ctx) => {
    if (!active(ctx) || event.reason === 'revive') return;
    try {
      const data = view(ctx);
      data.explicit = /^\s*\/?chal[:-][a-z-]+(?:\s|$)/i.test(event.prompt);
      const text = prepare(ctx, data);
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
    } catch (error) {
      stage = footer = undefined;
      render(ctx);
      warn(ctx, error);
    }
  });

  async function control(line, ctx) {
    if (!active(ctx)) return;
    if (pending) return warn(ctx, Error('A confirmation is pending'));
    const opened = generation;
    const query = line.trim();
    try {
      const data = view(ctx);
      const input = { ...data, command: line, editable: sessionControls === true };
      let reply = request(binary, input);
      const preview = reply.result.preview;
      if (preview && preview.scope !== 'session') {
        ctx.ui.notify(`Preview only (no writer isolation): ${JSON.stringify(preview)}`, 'info');
        return;
      }
      if (reply.checkpoint || preview) {
        pending = true;
        const change = preview ?? reply.result.change;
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
      const loaded = query === 'chal:status' ? reply.result.loaded
        : query === 'chal:settings' ? reply.result : reply.result.effective;
      if (loaded !== undefined) {
        display(ctx, loaded?.mode.value, loaded?.memory_sources.value, reply.version);
      }
      ctx.ui.notify(JSON.stringify(reply.result), 'info');
    } catch (error) {
      if (generation === opened && (query === 'chal:status' || query === 'chal:settings')) display(ctx);
      warn(ctx, error);
    } finally { pending = false; }
  }

  for (const name of ['mode', 'settings', 'status']) {
    pi.registerCommand(`chal-${name}`, {
      description: `Chaldea ${name} (standalone interactive session)`,
      handler: (args, ctx) => control(`chal:${name} ${args}`, ctx),
    });
  }
}
