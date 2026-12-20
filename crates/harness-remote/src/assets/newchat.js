// New chat on the phone: a full-screen start page (logo, greeting, composer at the bottom). The project
// and the agent / model / effort are picked from chips that open bottom sheets; sending the first
// message creates the session and opens it.
import { agentAvatar, agentGlyph } from '/assets/avatar.js';
import { openSheet, icon } from '/assets/newchat_sheet.js';

let api = null;
let wrap = null;
let busy = false;
const pick = { workspace: '', agent: '', model: '', mode: '', effort: '', effortConfigId: '' };
let agentOpts = null;
let optsSeq = 0;

function last(path) {
  const parts = String(path || '').split(/[\\/]+/).filter(Boolean);
  const name = parts.length ? parts[parts.length - 1] : path;
  return name ? name.charAt(0).toUpperCase() + name.slice(1) : 'Project';
}

function usable(agent) {
  return !agent.availability || agent.availability.state === 'available';
}

function greeting() {
  const h = new Date().getHours();
  if (h < 5) return 'Up late';
  if (h < 12) return 'Good morning';
  if (h < 18) return 'Good afternoon';
  return 'Good evening';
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
  const node = wrap;
  wrap = null;
  node.classList.remove('is-open');
  node.classList.add('is-closing');
  setTimeout(() => node.remove(), 260);
}

/** A tappable list row for the sheets. */
function row(label, sub, on, lead, onTap) {
  const btn = api.el('button', 'nh-row' + (on ? ' on' : ''));
  btn.type = 'button';
  if (lead) btn.appendChild(lead);
  const text = api.el('span', 'nh-row-text');
  text.appendChild(api.el('span', 'nh-row-name', label));
  if (sub) text.appendChild(api.el('span', 'nh-row-sub', sub));
  btn.appendChild(text);
  const check = api.el('span', 'nh-row-check');
  if (on) check.innerHTML = icon('check');
  btn.appendChild(check);
  btn.addEventListener('click', onTap);
  return btn;
}

function chips(list, current, onPick) {
  const box = api.el('div', 'nh-chips');
  for (const item of list) {
    const b = api.el('button', 'nh-chip' + (item.id === current ? ' on' : ''), item.name);
    b.type = 'button';
    b.addEventListener('click', () => onPick(item.id));
    box.appendChild(b);
  }
  return box;
}

async function start(input, send) {
  const text = input.value.trim();
  if (busy || !pick.workspace || !text) return;
  busy = true;
  send.classList.add('is-busy');
  wrap.classList.add('is-starting');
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
    const clientMessageId = 'm' + Date.now().toString(36) + Math.random().toString(36).slice(2, 8);
    await api.rpc('send_message', { sessionId: id, text, agent: null, clientMessageId, context: [] });
    close();
    location.hash = api.sessionHash(id);
    api.reload();
  } catch (err) {
    api.toast(err && err.message ? err.message : 'Could not start a chat');
    if (wrap) wrap.classList.remove('is-starting');
  } finally {
    busy = false;
    send.classList.remove('is-busy');
  }
}

// 输入框高度用影子 textarea 测量，避免整页因 height:auto 塌缩而跳动。
function grower(input) {
  const mirror = input.cloneNode(false);
  mirror.setAttribute('aria-hidden', 'true');
  mirror.tabIndex = -1;
  mirror.style.cssText =
    'position:absolute;left:0;top:0;box-sizing:border-box;visibility:hidden;pointer-events:none;height:0;min-height:0;overflow:hidden';
  input.parentNode.appendChild(mirror);
  return () => {
    const lineH = parseFloat(getComputedStyle(input).lineHeight) || 22;
    mirror.style.width = input.getBoundingClientRect().width + 'px';
    mirror.value = input.value || input.placeholder || '';
    const cap = Math.round(lineH * 6 + 8);
    const h = Math.min(mirror.scrollHeight, cap) + 'px';
    if (input.style.height !== h) input.style.height = h;
    input.style.overflowY = mirror.scrollHeight > cap ? 'auto' : 'hidden';
  };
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
  let projects = [];

  wrap = api.el('div', 'nh-wrap');
  wrap.setAttribute('role', 'dialog');
  wrap.setAttribute('aria-modal', 'true');
  wrap.setAttribute('aria-label', 'New chat');

  const top = api.el('header', 'nh-top');
  const x = api.el('button', 'nh-icon-btn');
  x.type = 'button';
  x.setAttribute('aria-label', 'Close');
  x.innerHTML = icon('close');
  x.addEventListener('click', close);
  const projChip = api.el('button', 'nh-proj');
  projChip.type = 'button';
  top.append(x, projChip, api.el('span', 'nh-top-pad'));

  const hero = api.el('main', 'nh-hero');
  const logo = api.el('img', 'nh-logo');
  logo.src = '/assets/icon.svg';
  logo.alt = '';
  const title = api.el('h1', 'nh-greet', greeting());
  const sub = api.el('p', 'nh-sub');
  hero.append(logo, title, sub);

  const dock = api.el('footer', 'nh-dock');
  const comp = api.el('div', 'nh-comp');
  const input = api.el('textarea', 'nh-input');
  input.rows = 1;
  input.placeholder = 'Ask anything';
  input.setAttribute('aria-label', 'First message');
  input.setAttribute('enterkeyhint', 'enter');
  comp.appendChild(input);
  const bar = api.el('div', 'nh-bar');
  const modelChip = api.el('button', 'nh-model');
  modelChip.type = 'button';
  const send = api.el('button', 'nh-send');
  send.type = 'button';
  send.setAttribute('aria-label', 'Start chat');
  send.innerHTML = icon('up');
  bar.append(modelChip, api.el('span', 'nh-bar-pad'), send);
  comp.appendChild(bar);
  dock.appendChild(comp);

  wrap.append(top, hero, dock);
  document.body.appendChild(wrap);
  const grow = grower(input);
  requestAnimationFrame(() => requestAnimationFrame(() => wrap && wrap.classList.add('is-open')));

  const paint = () => {
    const name = pick.workspace ? last(pick.workspace) : 'Choose a project';
    projChip.innerHTML = icon('folder');
    projChip.appendChild(api.el('span', 'nh-proj-t', name));
    projChip.insertAdjacentHTML('beforeend', icon('chev'));
    sub.textContent = pick.workspace
      ? 'What should we work on in ' + last(pick.workspace) + '?'
      : 'Open a project on the desktop to start.';
    modelChip.textContent = '';
    modelChip.appendChild(agentGlyph(pick.agent, 16));
    const mHit = agentOpts && agentOpts.models.find((m) => m.id === pick.model);
    const eHit = agentOpts && agentOpts.efforts.find((e) => e.id === pick.effort);
    modelChip.appendChild(api.el('span', 'nh-model-m', (mHit && mHit.name) || api.agentName(pick.agent) || 'Agent'));
    if (eHit) modelChip.appendChild(api.el('span', 'nh-model-e', eHit.name));
    modelChip.insertAdjacentHTML('beforeend', icon('chev'));
    send.disabled = !pick.workspace || !input.value.trim();
    send.classList.toggle('is-ready', !send.disabled);
  };

  const loadAgentOpts = async (agentId, after) => {
    const token = ++optsSeq;
    agentOpts = null;
    Object.assign(pick, { model: '', mode: '', effort: '', effortConfigId: '' });
    paint();
    if (!agentId) return;
    const raw = await api.rpcSoft('agent_options', { agent: agentId }, null);
    if (token !== optsSeq || !wrap) return;
    agentOpts = parseAgentOptions(raw);
    pick.model = agentOpts.currentModel || (agentOpts.models[0] ? agentOpts.models[0].id : '');
    pick.mode = agentOpts.currentMode || (agentOpts.modes[0] ? agentOpts.modes[0].id : '');
    pick.effort = agentOpts.currentEffort || '';
    pick.effortConfigId = agentOpts.effortConfigId || '';
    paint();
    if (after) after();
  };

  projChip.addEventListener('click', () => {
    openSheet(api, 'Project', (body, done) => {
      if (!projects.length) body.appendChild(api.el('p', 'nh-empty', 'No projects yet. Open one on the desktop first.'));
      for (const p of projects) {
        const lead = api.el('span', 'nh-row-tile');
        lead.innerHTML = icon('folder');
        body.appendChild(row(last(p.path), p.path, p.path === pick.workspace, lead, () => {
          pick.workspace = p.path;
          paint();
          done();
        }));
      }
    });
  });

  modelChip.addEventListener('click', () => {
    openSheet(api, 'Model', (body, done, repaint) => {
      if (agents.length > 1) {
        body.appendChild(api.el('p', 'nh-cap', 'Agent'));
        for (const a of agents) {
          const name = a.displayName || a.id;
          body.appendChild(row(name, '', a.id === pick.agent, agentAvatar(a.id, name), () => {
            if (a.id === pick.agent) return;
            pick.agent = a.id;
            loadAgentOpts(a.id, repaint);
            repaint();
          }));
        }
      }
      if (!agentOpts) {
        body.appendChild(api.el('p', 'nh-empty', 'Loading models…'));
        return;
      }
      if (agentOpts.models.length) {
        body.appendChild(api.el('p', 'nh-cap', 'Model'));
        for (const m of agentOpts.models) {
          body.appendChild(row(m.name, '', m.id === pick.model, null, () => {
            pick.model = m.id;
            paint();
            done();
          }));
        }
      }
      const set = (key) => (id) => {
        pick[key] = id;
        paint();
        repaint();
      };
      if (agentOpts.efforts.length) {
        body.appendChild(api.el('p', 'nh-cap', 'Effort'));
        body.appendChild(chips(agentOpts.efforts, pick.effort, set('effort')));
      }
      if (agentOpts.modes.length) {
        body.appendChild(api.el('p', 'nh-cap', 'Mode'));
        body.appendChild(chips(agentOpts.modes, pick.mode, set('mode')));
      }
    });
  });

  input.addEventListener('input', () => {
    grow();
    paint();
  });
  input.addEventListener('keydown', (event) => {
    if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) start(input, send);
  });
  send.addEventListener('click', () => start(input, send));
  const onKey = (event) => {
    if (!wrap) document.removeEventListener('keydown', onKey);
    else if (event.key === 'Escape' && !document.querySelector('.nh-sheet-wrap')) close();
  };
  document.addEventListener('keydown', onKey);

  paint();
  grow();
  loadAgentOpts(pick.agent);
  projects = await loadProjects(opts.sessions);
  if (!projects.some((p) => p.path === pick.workspace)) pick.workspace = projects.length ? projects[0].path : '';
  if (wrap) paint();
}
