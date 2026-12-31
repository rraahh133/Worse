import { drawerButton } from '/assets/drawer.js';
import { agentAvatar } from '/assets/avatar.js';
import { openHelperSheet } from '/assets/orchestra_sheet.js';
import { renderDiagram } from '/assets/orchestra_diagram.js';
import { renderRouting } from '/assets/orchestra_routing.js';

let root = null;
let api = null;
let seq = 0;

export const NO_LIMIT = 65535;
const AFTER_UNLIMITED = 8;
const state = {
  subview: 'list',
  loading: false,
  graph: { nodes: [], edges: [] },
  config: null,
  selectedId: '',
  zoom: 1,
};

export function agentDefaultModel(apiRef, agentId) {
  const map = apiRef.agents();
  const info = map && map.get ? map.get(agentId) : null;
  if (!info) return '';
  return (info.runtime && (info.runtime.defaultModel || info.runtime.model)) || info.defaultModel || '';
}

function leadersOf(graph) {
  return (graph.nodes || []).filter((n) => n.role === 'orchestrator');
}

function helpersOf(graph, leaderId) {
  const nodes = graph.nodes || [];
  const edges = graph.edges || [];
  const direct = [];
  for (const e of edges) {
    if (e.from === leaderId) {
      const hit = nodes.find((n) => n.id === e.to && n.role !== 'orchestrator');
      if (hit && !direct.includes(hit)) direct.push(hit);
    } else if (e.to === leaderId) {
      const hit = nodes.find((n) => n.id === e.from && n.role !== 'orchestrator');
      if (hit && !direct.includes(hit)) direct.push(hit);
    }
  }
  const rest = nodes.filter((n) => n.role !== 'orchestrator' && !direct.includes(n));
  return direct.concat(rest);
}

/** Display name of a helper role; plain helpers ("subagent") get none. */
export function roleTag(role) {
  if (role === 'reviewer') return 'Reviewer';
  if (role === 'planner') return 'Planner';
  return '';
}

async function saveGraph(nextGraph) {
  await api.rpc('set_orchestra', nextGraph);
  state.graph = nextGraph;
  paint();
}

async function saveSetting(path, value) {
  await api.rpc('set_setting', { path, value });
  await refreshConfig();
  paint();
}

async function saveDecision(patch) {
  await api.rpc('set_decision', patch);
  await refreshConfig();
  paint();
}

async function refreshConfig() {
  const cfg = await api.rpcSoft('orchestra_config', {}, null);
  if (cfg && typeof cfg === 'object') state.config = cfg;
}

function openLeaderPicker() {
  const allAgents = [...(api.agents().values ? api.agents().values() : [])];
  if (!allAgents.length) {
    api.toast('No agents available');
    return;
  }
  const leader = leadersOf(state.graph)[0] || null;
  const ov = api.el('div', 'oc-ov');
  const sheet = api.el('div', 'oc-sheet');
  sheet.appendChild(api.el('span', 'oc-grab'));
  const head = api.el('div', 'oc-shead');
  head.appendChild(api.el('h3', null, leader ? 'Change leader' : 'Choose leader'));
  const closeBtn = api.el('button', 'oc-x', '×');
  closeBtn.type = 'button';
  closeBtn.addEventListener('click', () => ov.remove());
  head.appendChild(closeBtn);
  sheet.appendChild(head);

  const list = api.el('div', 'oc-pick-list');
  for (const ag of allAgents) {
    const isCur = leader && leader.agent === ag.id;
    const row = api.el('button', 'oc-pick-row' + (isCur ? ' on' : ''));
    row.type = 'button';
    row.appendChild(agentAvatar(ag.id, ag.displayName || ag.id, { small: true }));
    row.appendChild(api.el('span', 'oc-pick-name', ag.displayName || ag.id));
    if (isCur) row.appendChild(api.el('span', 'oc-pick-tag', 'Current'));
    row.addEventListener('click', async () => {
      ov.remove();
      try {
        const nodes = (state.graph.nodes || []).map((n) => ({ ...n }));
        let edges = (state.graph.edges || []).map((e) => ({ ...e }));
        const existing = nodes.find((n) => n.agent === ag.id);
        if (leader) {
          if (existing && existing.id !== leader.id) {
            existing.role = 'orchestrator';
            const old = nodes.find((n) => n.id === leader.id);
            if (old) old.role = 'subagent';
            edges = edges.map((e) =>
              e.from === leader.id && e.to === existing.id
                ? { from: existing.id, to: leader.id }
                : e.from === leader.id
                  ? { from: existing.id, to: e.to }
                  : e,
            );
          } else {
            const target = nodes.find((n) => n.id === leader.id);
            if (target) target.agent = ag.id;
          }
        } else {
          const id = 'n-' + Date.now().toString(36);
          if (existing) existing.role = 'orchestrator';
          else nodes.unshift({ id, agent: ag.id, role: 'orchestrator', x: 0, y: 0, instructions: '' });
        }
        await saveGraph({ nodes, edges });
        api.toast('Leader updated');
      } catch (err) {
        api.toast(err && err.message ? err.message : 'Could not change leader');
      }
    });
    list.appendChild(row);
  }
  sheet.appendChild(list);
  ov.addEventListener('click', (e) => { if (e.target === ov) ov.remove(); });
  ov.appendChild(sheet);
  document.body.appendChild(ov);
}

function makeSwitch(on, onToggle) {
  const btn = api.el('button', 'oc-switch' + (on ? ' on' : ''));
  btn.type = 'button';
  btn.setAttribute('role', 'switch');
  btn.setAttribute('aria-checked', on ? 'true' : 'false');
  btn.appendChild(api.el('span', 'oc-knob'));
  btn.addEventListener('click', onToggle);
  return btn;
}

function makeStepper(value, unit, min, onChange) {
  const box = api.el('div', 'oc-stepper');
  const minus = api.el('button', 'oc-step-btn', '−');
  minus.type = 'button';
  minus.disabled = value <= min;
  minus.addEventListener('click', () => onChange(Math.max(min, value - 1)));
  const val = api.el('span', 'oc-step-val', unit ? value + ' ' + unit : String(value));
  const plus = api.el('button', 'oc-step-btn', '+');
  plus.type = 'button';
  plus.addEventListener('click', () => onChange(Math.min(100, value + 1)));
  box.append(minus, val, plus);
  return box;
}

function paintList() {
  const page = api.el('div', 'oc-page');
  const head = api.el('header', 'oc-head');
  head.appendChild(drawerButton());
  head.appendChild(api.el('h1', 'oc-h1', 'Orchestra'));
  const headActs = api.el('div', 'oc-head-acts');
  const diagBtn = api.el('button', 'oc-diag-btn', 'Diagram');
  diagBtn.type = 'button';
  diagBtn.addEventListener('click', () => { state.subview = 'diagram'; paint(); });
  const addBtn = api.el('button', 'icon-btn oc-add-btn');
  addBtn.type = 'button';
  addBtn.setAttribute('aria-label', 'Add helper');
  addBtn.innerHTML = '<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" aria-hidden="true"><path d="M12 5v14M5 12h14"/></svg>';
  const leadNow = leadersOf(state.graph)[0] || null;
  addBtn.addEventListener('click', () => openHelperSheet(ctx(), { node: null, parentId: leadNow ? leadNow.id : '' }));
  headActs.append(diagBtn, addBtn);
  head.appendChild(headActs);
  page.appendChild(head);

  const body = api.el('div', 'oc-body');
  body.appendChild(
    api.el('p', 'oc-lead', 'Your main agent hands specialized tasks to helper agents in parallel.'),
  );

  const leader = leadersOf(state.graph)[0] || null;
  const helpers = leader ? helpersOf(state.graph, leader.id) : (state.graph.nodes || []).filter((n) => n.role !== 'orchestrator');

  const teamCard = api.el('section', 'oc-team-card');
  const leaderRow = api.el('div', 'oc-leader-row');
  if (leader) {
    leaderRow.appendChild(agentAvatar(leader.agent, api.agentName(leader.agent)));
    const info = api.el('div', 'oc-leader-info');
    const model = agentDefaultModel(api, leader.agent);
    const tLine = api.el('div', 'oc-leader-name');
    tLine.appendChild(api.el('b', null, api.agentName(leader.agent)));
    if (model) tLine.appendChild(api.el('span', 'oc-dim', ' · ' + model));
    info.appendChild(tLine);
    info.appendChild(
      api.el(
        'div',
        'oc-leader-sub',
        'Leads your chats · ' + helpers.length + (helpers.length === 1 ? ' helper below' : ' helpers below'),
      ),
    );
    leaderRow.appendChild(info);
  } else {
    const info = api.el('div', 'oc-leader-info');
    info.appendChild(api.el('b', null, 'No leader set'));
    info.appendChild(api.el('div', 'oc-leader-sub', 'Choose a main agent to lead helper agents'));
    leaderRow.appendChild(info);
  }
  const changeBtn = api.el('button', 'oc-change-btn', leader ? 'Change leader' : 'Pick leader');
  changeBtn.type = 'button';
  changeBtn.addEventListener('click', openLeaderPicker);
  leaderRow.appendChild(changeBtn);
  teamCard.appendChild(leaderRow);

  if (helpers.length) {
    const tree = api.el('div', 'oc-tree');
    for (const node of helpers) {
      const row = api.el('button', 'oc-helper-row');
      row.type = 'button';
      const stem = api.el('span', 'oc-stem');
      row.appendChild(stem);
      const card = api.el('div', 'oc-helper-box');
      card.appendChild(agentAvatar(node.agent, api.agentName(node.agent)));
      const info = api.el('div', 'oc-helper-info');
      const title = (node.instructions || '').split('\n')[0].trim() || api.agentName(node.agent);
      info.appendChild(api.el('div', 'oc-helper-title', title.slice(0, 48)));
      const meta = api.el('div', 'oc-helper-meta');
      const m = agentDefaultModel(api, node.agent);
      meta.appendChild(api.el('span', null, [api.agentName(node.agent), m].filter(Boolean).join(' · ')));
      const tag = roleTag(node.role);
      if (tag) meta.appendChild(api.el('span', 'oc-role-tag', ' · ' + tag));
      info.appendChild(meta);
      card.appendChild(info);
      card.appendChild(api.el('span', 'oc-helper-state', 'Idle'));
      row.appendChild(card);
      row.addEventListener('click', () => openHelperSheet(ctx(), { node, parentId: leader ? leader.id : '' }));
      tree.appendChild(row);
    }
    teamCard.appendChild(tree);
  } else {
    teamCard.appendChild(api.el('p', 'oc-empty', 'Tap + Add helper to assign your first helper agent.'));
  }
  body.appendChild(teamCard);

  // 修复：配置还没加载时不再用写死的默认值（显示 "No limit" 等假数据），先显示加载中。
  if (!state.config) {
    body.appendChild(api.el('p', 'oc-empty', 'Loading limits…'));
    return finishPage(page, body, leader);
  }
  const cfg = state.config;
  const noLimVal = cfg.noLimit || NO_LIMIT;
  // Value picked when "No limit" is switched off; the desktop uses the same one (OrLimit.after-unlimited).
  const afterUnlimited = cfg.afterUnlimited || AFTER_UNLIMITED;
  const maxNoLimit = cfg.maxConcurrent >= noLimVal;

  const limSec = api.el('section', 'oc-sec');
  limSec.appendChild(api.el('p', 'oc-sec-cap', 'Limits'));

  const r1 = api.el('div', 'oc-limit-row');
  const r1Top = api.el('div', 'oc-limit-top');
  const r1Text = api.el('div', 'oc-limit-text');
  r1Text.append(
    api.el('div', 'oc-limit-title', 'Helpers running at once'),
    api.el('div', 'oc-limit-sub', maxNoLimit ? 'Your main agent can run any number of helper tasks in parallel' : 'Up to ' + cfg.maxConcurrent + ' helper tasks running at once'),
  );
  const noLimBtn = api.el('button', 'oc-nolim' + (maxNoLimit ? ' on' : ''), (maxNoLimit ? '✓ ' : '') + 'No limit');
  noLimBtn.type = 'button';
  noLimBtn.addEventListener('click', () => saveSetting('orchestra.maxConcurrent', maxNoLimit ? afterUnlimited : noLimVal).catch((e) => api.toast(e.message)));
  r1Top.append(r1Text, noLimBtn);
  r1.appendChild(r1Top);
  if (!maxNoLimit) {
    const c = api.el('div', 'oc-limit-ctrl');
    c.appendChild(makeStepper(Math.max(1, cfg.maxConcurrent), '', 1, (n) => saveSetting('orchestra.maxConcurrent', n).catch((e) => api.toast(e.message))));
    r1.appendChild(c);
  }
  limSec.appendChild(r1);

  const nestedOn = Boolean(cfg.nestedSubagents);
  const nestedNoLim = cfg.maxNestedPerSubagent >= noLimVal;
  const r2 = api.el('div', 'oc-limit-row');
  const r2Top = api.el('div', 'oc-limit-top');
  const r2Text = api.el('div', 'oc-limit-text');
  r2Text.append(
    api.el('div', 'oc-limit-title', 'Let helpers start their own helpers'),
    api.el('div', 'oc-limit-sub', nestedOn ? (nestedNoLim ? 'Split large work further, with no sub-helper limit' : 'Split large work further, up to ' + cfg.maxNestedPerSubagent + ' sub-helpers each') : 'Only your main agent can start helpers'),
  );
  r2Top.append(r2Text, makeSwitch(nestedOn, () => saveSetting('orchestra.nestedSubagents', !nestedOn).catch((e) => api.toast(e.message))));
  r2.appendChild(r2Top);
  if (nestedOn) {
    const c = api.el('div', 'oc-limit-ctrl');
    if (!nestedNoLim) {
      c.appendChild(makeStepper(Math.max(1, cfg.maxNestedPerSubagent), 'each', 1, (n) => saveSetting('orchestra.maxNestedPerSubagent', n).catch((e) => api.toast(e.message))));
    }
    const nb = api.el('button', 'oc-nolim' + (nestedNoLim ? ' on' : ''), (nestedNoLim ? '✓ ' : '') + 'No limit');
    nb.type = 'button';
    nb.addEventListener('click', () => saveSetting('orchestra.maxNestedPerSubagent', nestedNoLim ? afterUnlimited : noLimVal).catch((e) => api.toast(e.message)));
    c.appendChild(nb);
    r2.appendChild(c);
  }
  limSec.appendChild(r2);

  const row3 = api.el('button', 'oc-expand-row');
  row3.type = 'button';
  const r3Text = api.el('div', 'oc-limit-text');
  r3Text.append(
    api.el('div', 'oc-limit-title', 'Routing & advanced rules'),
    api.el('div', 'oc-limit-sub', 'Default helper, permission mode, auto-claim, router, instructions'),
  );
  row3.append(r3Text, api.el('span', 'oc-expand-lbl', 'Expand ∨'));
  row3.addEventListener('click', () => { state.subview = 'routing'; paint(); });
  limSec.appendChild(row3);

  body.appendChild(limSec);
  return finishPage(page, body, leader);
}

function finishPage(page, body) {
  page.appendChild(body);
  return page;
}

function ctx() {
  return {
    api,
    state,
    saveGraph,
    saveSetting,
    saveDecision,
    openLeaderPicker,
    openHelper: (opts) => openHelperSheet(ctx(), opts),
    setSubview: (view) => { state.subview = view; paint(); },
    paint,
  };
}

function paint() {
  if (!root || !api) return;
  root.textContent = '';
  if (state.loading && !state.config && !(state.graph.nodes || []).length) {
    root.appendChild(api.el('p', 'oc-empty', 'Loading Orchestra…'));
    return;
  }
  if (state.subview === 'diagram') {
    root.appendChild(renderDiagram(ctx()));
  } else if (state.subview === 'routing') {
    root.appendChild(renderRouting(ctx()));
  } else {
    root.appendChild(paintList());
  }
}

async function load() {
  seq += 1;
  const token = seq;
  state.loading = true;
  paint();
  const [graph, cfg] = await Promise.all([
    api.rpcSoft('get_orchestra', {}, { nodes: [], edges: [] }),
    api.rpcSoft('orchestra_config', {}, null),
  ]);
  if (token !== seq) return;
  state.graph = graph && Array.isArray(graph.nodes) ? graph : { nodes: [], edges: [] };
  if (cfg && typeof cfg === 'object') state.config = cfg;
  state.loading = false;
  paint();
}

export function initOrchestra(node, viewApi) {
  root = node;
  api = viewApi;
}

export function showOrchestra(sub) {
  if (!root || !api) return;
  if (sub === 'diagram' || sub === 'routing') state.subview = sub;
  else state.subview = 'list';
  load();
}
