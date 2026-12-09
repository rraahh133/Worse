import { agentAvatar, agentGlyph } from '/assets/avatar.js';

let api = null;
let wrap = null;
let busy = false;
const pick = { workspace: '', agent: '', model: '', mode: '', effort: '', effortConfigId: '' };
let agentOpts = null;
let optsSeq = 0;

const FOLDER =
  '<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linejoin="round" aria-hidden="true"><path d="M3 7.5A1.5 1.5 0 0 1 4.5 6H9l2 2h8.5A1.5 1.5 0 0 1 21 9.5v8A1.5 1.5 0 0 1 19.5 19h-15A1.5 1.5 0 0 1 3 17.5Z"/></svg>';
const CHECK =
  '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m5 12.5 4.5 4.5L19 7.5"/></svg>';
const CHEV =
  '<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m6 9 6 6 6-6"/></svg>';

function last(path) {
  const parts = String(path || '').split(/[\\/]+/).filter(Boolean);
  const name = parts.length ? parts[parts.length - 1] : path;
  return name ? name.charAt(0).toUpperCase() + name.slice(1) : 'Project';
}

function shortAgent(agent) {
  const name = agent.displayName || agent.id;
  if (/claude/i.test(name)) return 'Claude';
  if (/antigravity/i.test(name)) return 'Agy';
  if (/codex/i.test(name)) return 'Codex';
  return name.length > 10 ? name.slice(0, 9) + '…' : name;
}

function usable(agent) {
  return !agent.availability || agent.availability.state === 'available';
}

async function loadProjects(sessions) {
  let list = [];
  try {
    const projects = await api.rpc('list_projects', {});
    if (Array.isArray(projects)) {
      list = projects
        .filter((p) => p && p.workspacePath)
        .sort((a, b) => (b.lastUsed || 0) - (a.lastUsed || 0))
        .map((p) => ({ path: p.workspacePath, count: p.sessions || 0 }));
    }
  } catch {
    list = [];
  }
  if (!list.length) {
    const seen = new Map();
    for (const s of sessions || []) {
      if (!s.workspacePath || s.parentId) continue;
      seen.set(s.workspacePath, (seen.get(s.workspacePath) || 0) + 1);
    }
    list = [...seen.entries()].map(([path, count]) => ({ path, count }));
  }
  return list;
}

function parseAgentOptions(data) {
  if (!data || typeof data !== 'object') return { models: [], modes: [], efforts: [], effortConfigId: '' };
  const rawModels = data.models && Array.isArray(data.models.available) ? data.models.available : [];
  const rawModes = data.modes && Array.isArray(data.modes.available) ? data.modes.available : [];
  const cfgList = data.configOptions && Array.isArray(data.configOptions.options) ? data.configOptions.options : [];
  const effOpt = cfgList.find((o) => o && (o.id === 'effort' || o.category === 'thought_level' || o.category === 'effort'));
  const efforts = effOpt && Array.isArray(effOpt.values) ? effOpt.values.map((v) => ({ id: v.value, name: v.name })) : [];
  return {
    models: rawModels.map((m) => ({ id: m.id, name: m.name || m.id })),
    currentModel: (data.models && data.models.current) || '',
    modes: rawModes.map((m) => ({ id: m.id, name: m.name || m.id })),
    currentMode: (data.modes && data.modes.current) || '',
    efforts,
    currentEffort: (effOpt && effOpt.current) || '',
    effortConfigId: (effOpt && effOpt.id) || '',
  };
}

function close() {
  if (!wrap) return;
  wrap.classList.remove('is-open');
  const node = wrap;
  wrap = null;
  setTimeout(() => node.remove(), 220);
}

function section(title) {
  const box = api.el('div', 'nc-sec');
  box.appendChild(api.el('p', 'nc-cap', title));
  return box;
}

function paintProjects(box, projects, onPick) {
  const card = api.el('div', 'nc-card');
  if (!projects.length) card.appendChild(api.el('p', 'nc-empty', 'No projects yet — open one on the desktop first.'));
  for (const project of projects) {
    const on = project.path === pick.workspace;
    const row = api.el('button', 'nc-row' + (on ? ' on' : ''));
    row.type = 'button';
    const tile = api.el('span', 'nc-tile');
    tile.innerHTML = FOLDER;
    row.appendChild(tile);
    const text = api.el('span', 'nc-text');
    text.appendChild(api.el('span', 'nc-name', last(project.path)));
    text.appendChild(api.el('span', 'nc-path', project.path));
    row.appendChild(text);
    const check = api.el('span', 'nc-check');
    if (on) check.innerHTML = CHECK;
    row.appendChild(check);
    row.addEventListener('click', () => onPick(project.path));
    card.appendChild(row);
  }
  box.appendChild(card);
}

function paintAgents(box, agents, onPick) {
  const grid = api.el('div', 'nc-agents');
  for (const agent of agents) {
    const on = agent.id === pick.agent;
    const chip = api.el('button', 'nc-agent' + (on ? ' on' : ''));
    chip.type = 'button';
    chip.setAttribute('aria-pressed', on ? 'true' : 'false');
    const name = agent.displayName || agent.id;
    chip.appendChild(agentAvatar(agent.id, name));
    chip.appendChild(api.el('span', 'nc-agent-t', shortAgent(agent)));
    chip.addEventListener('click', () => onPick(agent.id));
    grid.appendChild(chip);
  }
  box.appendChild(grid);
}

function openOptionsDialog(onPicked) {
  if (!agentOpts) return;
  const ov = api.el('div', 'nc-opt-ov');
  const pop = api.el('div', 'nc-opt-pop');
  const head = api.el('div', 'nc-opt-head');
  head.appendChild(api.el('h3', null, 'Model & options'));
  const done = api.el('button', 'nc-opt-done', 'Done');
  done.type = 'button';
  done.addEventListener('click', () => ov.remove());
  head.appendChild(done);
  pop.appendChild(head);

  const addGroup = (label, list, current, onChange) => {
    if (!list.length) return;
    pop.appendChild(api.el('p', 'nc-cap', label));
    const chips = api.el('div', 'nc-opt-chips');
    for (const item of list) {
      const btn = api.el('button', 'nc-opt-chip' + (item.id === current ? ' on' : ''), item.name);
      btn.type = 'button';
      btn.addEventListener('click', () => {
        onChange(item.id);
        ov.remove();
        onPicked();
      });
      chips.appendChild(btn);
    }
    pop.appendChild(chips);
  };

  addGroup('Model', agentOpts.models, pick.model, (v) => { pick.model = v; });
  addGroup('Effort', agentOpts.efforts, pick.effort, (v) => { pick.effort = v; });
  addGroup('Mode', agentOpts.modes, pick.mode, (v) => { pick.mode = v; });

  if (!agentOpts.models.length && !agentOpts.efforts.length && !agentOpts.modes.length) {
    pop.appendChild(api.el('p', 'nc-empty', 'Uses default options for this agent.'));
  }

  ov.addEventListener('click', (e) => { if (e.target === ov) ov.remove(); });
  ov.appendChild(pop);
  document.body.appendChild(ov);
}

async function start(textarea, button) {
  if (busy || !pick.workspace) return;
  busy = true;
  button.disabled = true;
  button.textContent = 'Starting…';
  try {
    const params = { workspacePath: pick.workspace };
    if (pick.agent) params.agent = pick.agent;
    const created = await api.rpc('create_session', params);
    const id = created && (created.id || (created.summary && created.summary.id));
    if (!id) throw new Error('The desktop did not return a session');
    if (pick.model) await api.rpcSoft('set_model', { sessionId: id, modelId: pick.model }, null);
    if (pick.mode) await api.rpcSoft('set_mode', { sessionId: id, modeId: pick.mode }, null);
    if (pick.effort && pick.effortConfigId) {
      await api.rpcSoft('set_config_option', { sessionId: id, configId: pick.effortConfigId, value: pick.effort }, null);
    }
    const text = textarea.value.trim();
    if (text) {
      const clientMessageId = 'm' + Date.now().toString(36) + Math.random().toString(36).slice(2, 8);
      await api.rpc('send_message', { sessionId: id, text, agent: null, clientMessageId, context: [] });
    }
    close();
    location.hash = api.sessionHash(id);
    api.reload();
  } catch (err) {
    api.toast(err && err.message ? err.message : 'Could not start a chat');
    button.disabled = false;
    button.textContent = 'Start chat';
  } finally {
    busy = false;
  }
}

export async function openNewChat(viewApi, options) {
  api = viewApi;
  if (wrap) return;
  const opts = options || {};
  const known = api.agents();
  const agents = [...(known instanceof Map ? known.values() : known || [])].filter(usable);
  if (!pick.agent || !agents.some((a) => a.id === pick.agent)) pick.agent = agents.length ? agents[0].id : '';
  if (opts.workspacePath) pick.workspace = opts.workspacePath;
  agentOpts = null;

  wrap = api.el('div', 'nc-wrap');
  const backdrop = api.el('div', 'nc-backdrop');
  backdrop.addEventListener('click', close);
  const sheet = api.el('div', 'nc-sheet');
  sheet.setAttribute('role', 'dialog');
  sheet.setAttribute('aria-modal', 'true');
  sheet.setAttribute('aria-label', 'New chat');
  sheet.appendChild(api.el('span', 'nc-grab'));

  const head = api.el('div', 'nc-head');
  const headL = api.el('div', 'nc-head-l');
  headL.appendChild(api.el('h2', 'nc-title', 'New chat'));
  headL.appendChild(api.el('p', 'nc-sub', 'Pick a desktop project and agent'));
  head.appendChild(headL);
  const x = api.el('button', 'nc-x');
  x.type = 'button';
  x.setAttribute('aria-label', 'Close');
  x.innerHTML =
    '<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18"/></svg>';
  x.addEventListener('click', close);
  head.appendChild(x);
  sheet.appendChild(head);

  const body = api.el('div', 'nc-body');
  const projBox = section('PROJECT');
  const agentBox = section('AGENT');
  const msgBox = section('FIRST MESSAGE & OPTIONS');

  const comp = api.el('div', 'nc-composer');
  const textarea = api.el('textarea', 'nc-input');
  textarea.rows = 3;
  textarea.placeholder = 'Optional — what should the agent do?';
  comp.appendChild(textarea);

  const compBar = api.el('div', 'nc-comp-bar');
  const optChip = api.el('button', 'nc-opt-btn');
  optChip.type = 'button';
  optChip.addEventListener('click', () => openOptionsDialog(paintChip));
  compBar.appendChild(optChip);
  comp.appendChild(compBar);
  msgBox.appendChild(comp);

  body.append(projBox, agentBox, msgBox);
  sheet.appendChild(body);

  const foot = api.el('div', 'nc-foot');
  const go = api.el('button', 'nc-go', 'Start chat');
  go.type = 'button';
  foot.appendChild(go);
  sheet.appendChild(foot);

  wrap.append(backdrop, sheet);
  document.body.appendChild(wrap);
  requestAnimationFrame(() => wrap && wrap.classList.add('is-open'));
  const onKey = (event) => {
    if (!wrap) document.removeEventListener('keydown', onKey);
    else if (event.key === 'Escape') close();
  };
  document.addEventListener('keydown', onKey);

  const paintChip = () => {
    optChip.textContent = '';
    optChip.appendChild(agentGlyph(pick.agent, 16));
    const mHit = agentOpts && agentOpts.models.find((m) => m.id === pick.model);
    const eHit = agentOpts && agentOpts.efforts.find((e) => e.id === pick.effort);
    const mdHit = agentOpts && agentOpts.modes.find((m) => m.id === pick.mode);
    const mainLbl = (mHit && mHit.name) || (mdHit && mdHit.name) || api.agentName(pick.agent);
    optChip.appendChild(api.el('span', 'nc-opt-m', mainLbl));
    if (eHit) optChip.appendChild(api.el('span', 'nc-opt-e', eHit.name));
    const chev = api.el('span', 'nc-opt-c');
    chev.innerHTML = CHEV;
    optChip.appendChild(chev);
  };

  const loadAgentOpts = async (agentId) => {
    const token = ++optsSeq;
    agentOpts = null;
    pick.model = '';
    pick.mode = '';
    pick.effort = '';
    pick.effortConfigId = '';
    paintChip();
    if (!agentId) return;
    const raw = await api.rpcSoft('agent_options', { agent: agentId }, null);
    if (token !== optsSeq || !wrap) return;
    agentOpts = parseAgentOptions(raw);
    pick.model = agentOpts.currentModel || (agentOpts.models[0] ? agentOpts.models[0].id : '');
    pick.mode = agentOpts.currentMode || (agentOpts.modes[0] ? agentOpts.modes[0].id : '');
    pick.effort = agentOpts.currentEffort || '';
    pick.effortConfigId = agentOpts.effortConfigId || '';
    paintChip();
  };

  let projects = [];
  let loaded = false;
  const repaint = () => {
    projBox.querySelector('.nc-card')?.remove();
    if (loaded) {
      paintProjects(projBox, projects, (path) => {
        pick.workspace = path;
        repaint();
      });
    }
    agentBox.querySelector('.nc-agents')?.remove();
    paintAgents(agentBox, agents, (id) => {
      if (pick.agent !== id) {
        pick.agent = id;
        loadAgentOpts(id);
      }
      repaint();
    });
    agentBox.hidden = agents.length < 1;
    go.disabled = !pick.workspace;
  };

  projBox.appendChild(api.el('p', 'nc-empty', 'Loading projects…'));
  repaint();
  loadAgentOpts(pick.agent);
  go.addEventListener('click', () => start(textarea, go));

  projects = await loadProjects(opts.sessions);
  loaded = true;
  projBox.querySelector('.nc-empty')?.remove();
  if (!projects.some((p) => p.path === pick.workspace)) pick.workspace = projects.length ? projects[0].path : '';
  if (wrap) repaint();
}
