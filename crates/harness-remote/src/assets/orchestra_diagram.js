import { agentAvatar } from '/assets/avatar.js';
import { agentDefaultModel, NO_LIMIT, roleTag } from '/assets/orchestra.js';

function childrenOf(graph, parentId, visited) {
  const out = [];
  for (const e of graph.edges || []) {
    let nextId = '';
    if (e.from === parentId) nextId = e.to;
    else if (e.to === parentId) nextId = e.from;
    if (!nextId || visited.has(nextId)) continue;
    const node = (graph.nodes || []).find((n) => n.id === nextId && n.role !== 'orchestrator');
    if (node) {
      visited.add(node.id);
      out.push(node);
    }
  }
  return out;
}

// 修复：手机图里卡片和电脑版不一致（帮手卡名字重复两遍、没有模型、没有用途行）。按电脑版的结构重画：
// 头像 + 名字/模型，分隔线，用途（说明第一句或角色默认），底部角色 + 数量。模型通过 agent_options 取并缓存。
const modelNames = new Map();
const modelPending = new Set();

function modelOf(api, agentId, paint) {
  if (modelNames.has(agentId)) return modelNames.get(agentId);
  if (!modelPending.has(agentId)) {
    modelPending.add(agentId);
    api.rpcSoft('agent_options', { agent: agentId }, null).then((raw) => {
      const models = raw && raw.models ? raw.models : null;
      const list = models && Array.isArray(models.available) ? models.available : [];
      const id = (models && models.current) || '';
      const hit = list.find((m) => m.id === id);
      modelNames.set(agentId, (hit && (hit.name || hit.id)) || id || '');
      paint();
    });
  }
  return agentDefaultModel(api, agentId);
}

const ROLE_HEADLINE = {
  orchestrator: 'Leads your chats',
  reviewer: 'Code review and checks',
  planner: 'Planning and research',
};

function headline(node) {
  const first = (node.instructions || '').split(/\r?\n/).map((l) => l.trim()).find(Boolean) || '';
  const stripped = first.replace(/^[-*# ]+/, '').trim() || first;
  const short = stripped.split('. ')[0].replace(/\.$/, '');
  if (short) return short.length > 64 ? short.slice(0, 63) + '…' : short;
  return ROLE_HEADLINE[node.role] || 'General delegated tasks';
}

function nodeCard(ctx, node, opts) {
  const { api, state, paint } = ctx;
  const card = api.el('div', 'oc-d-card ' + opts.cls + (state.selectedId === node.id ? ' is-sel' : ''));
  const top = api.el('div', 'oc-d-row');
  top.appendChild(agentAvatar(node.agent, api.agentName(node.agent), opts.small ? { small: true } : undefined));
  const info = api.el('div', 'oc-d-info');
  info.appendChild(api.el('div', 'oc-d-title', api.agentName(node.agent)));
  const model = modelOf(api, node.agent, paint);
  if (model) info.appendChild(api.el('div', 'oc-d-sub', model));
  top.appendChild(info);
  card.appendChild(top);
  card.appendChild(api.el('div', 'oc-d-rule'));
  card.appendChild(api.el('div', 'oc-d-head', headline(node)));
  const foot = api.el('div', 'oc-d-foot');
  foot.appendChild(api.el('span', 'oc-d-role', opts.role));
  if (opts.right) foot.appendChild(api.el('span', 'oc-d-sub', opts.right));
  card.appendChild(foot);
  card.addEventListener('click', () => {
    state.selectedId = state.selectedId === node.id ? '' : node.id;
    paint();
  });
  return card;
}

function countLabel(n) {
  return n ? n + (n === 1 ? ' sub-helper' : ' sub-helpers') : '';
}

export function renderDiagram(ctx) {
  const { api, state, saveGraph, saveSetting, openLeaderPicker, openHelper, setSubview, paint } = ctx;
  const graph = state.graph || { nodes: [], edges: [] };
  const cfg = state.config || {};
  const nestedOn = Boolean(cfg.nestedSubagents);
  const leaders = (graph.nodes || []).filter((n) => n.role === 'orchestrator');
  const leader = leaders[0] || null;
  const selected = (graph.nodes || []).find((n) => n.id === state.selectedId) || null;

  const page = api.el('div', 'oc-page oc-diag-page');

  const backRow = api.el('button', 'oc-back-link');
  backRow.type = 'button';
  backRow.innerHTML =
    '<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 12H5M12 19l-7-7 7-7"/></svg><span>Back to Orchestra list</span>';
  backRow.addEventListener('click', () => setSubview('list'));
  page.appendChild(backRow);

  const head = api.el('header', 'oc-diag-head');
  head.appendChild(api.el('h1', 'oc-h1', 'Team diagram'));
  const nestedChip = api.el(
    'button',
    'oc-nolim' + (nestedOn ? ' on' : ''),
    (nestedOn ? '✓ ' : '') + 'Nested delegation',
  );
  nestedChip.type = 'button';
  nestedChip.addEventListener('click', () => {
    saveSetting('orchestra.nestedSubagents', !nestedOn).catch((e) => api.toast(e.message));
  });
  head.appendChild(nestedChip);
  page.appendChild(head);

  const actions = api.el('div', 'oc-diag-acts');
  const addLeader = api.el('button', 'oc-act-sec', '+ Add leader');
  addLeader.type = 'button';
  addLeader.addEventListener('click', openLeaderPicker);
  const addHelper = api.el('button', 'oc-act-pri', '+ Add helper');
  addHelper.type = 'button';
  addHelper.addEventListener('click', () => openHelper({ node: null, parentId: leader ? leader.id : '' }));
  actions.append(addLeader, addHelper);
  page.appendChild(actions);

  const canvasWrap = api.el('div', 'oc-canvas-wrap');
  const canvas = api.el('div', 'oc-canvas');
  canvas.style.transform = `scale(${state.zoom})`;
  canvas.style.transformOrigin = 'top center';

  const topBar = api.el('div', 'oc-canvas-bar');
  topBar.appendChild(api.el('span', 'oc-cap-sm', 'LEADER'));
  if ((graph.nodes || []).length) {
    const clear = api.el('button', 'oc-clear-btn', 'Clear team');
    clear.type = 'button';
    clear.addEventListener('click', async () => {
      if (!window.confirm('Clear all agents from Orchestra?')) return;
      try {
        state.selectedId = '';
        await saveGraph({ nodes: [], edges: [] });
        api.toast('Team cleared');
      } catch (e) {
        api.toast(e.message || 'Clear failed');
      }
    });
    topBar.appendChild(clear);
  }
  canvas.appendChild(topBar);

  const visited = new Set(leaders.map((l) => l.id));
  if (leader) {
    const direct = childrenOf(graph, leader.id, visited);
    const unlinked = (graph.nodes || []).filter((n) => n.role !== 'orchestrator' && !visited.has(n.id));
    const allDirect = direct.concat(unlinked);
    const limTxt = cfg.maxConcurrent >= (cfg.noLimit || NO_LIMIT) ? 'No parallel limit' : 'Max ' + cfg.maxConcurrent + ' parallel';
    const lCard = nodeCard(ctx, leader, { cls: 'oc-d-leader', role: 'Leader', right: countLabel(allDirect.length) || limTxt });
    canvas.appendChild(lCard);

    if (allDirect.length) {
      canvas.appendChild(api.el('div', 'oc-branch-lbl', 'DIRECT HELPERS'));
      for (const h of allDirect) {
        visited.add(h.id);
        const subChildren = childrenOf(graph, h.id, visited);
        const hCard = nodeCard(ctx, h, { cls: 'oc-d-helper', role: roleTag(h.role) || 'Helper', right: countLabel(subChildren.length) });

        if (nestedOn && !subChildren.length) {
          const addSub = api.el('button', 'oc-add-sub', '+ Add sub-helper under ' + api.agentName(h.agent));
          addSub.type = 'button';
          addSub.addEventListener('click', (e) => {
            e.stopPropagation();
            openHelper({ node: null, parentId: h.id });
          });
          hCard.appendChild(addSub);
        }

        canvas.appendChild(hCard);

        for (const sub of subChildren) {
          const sRow = api.el('div', 'oc-sub-row');
          sRow.appendChild(api.el('span', 'oc-stem is-live'));
          const sCard = nodeCard(ctx, sub, { cls: 'oc-d-subcard', small: true, role: roleTag(sub.role) || 'Sub-helper', right: 'Depth 2' });
          sRow.appendChild(sCard);
          canvas.appendChild(sRow);
        }
      }
    }
  } else {
    canvas.appendChild(api.el('p', 'oc-empty', 'Tap + Add leader to start building your team diagram.'));
  }

  canvasWrap.appendChild(canvas);
  page.appendChild(canvasWrap);

  const foot = api.el('div', 'oc-diag-foot');
  if (selected) {
    const bar = api.el('div', 'oc-sel-bar');
    bar.appendChild(api.el('span', 'oc-sel-name', api.agentName(selected.agent)));
    const editBtn = api.el('button', 'oc-sel-act is-acc', 'Edit');
    editBtn.type = 'button';
    editBtn.addEventListener('click', () => {
      if (selected.role === 'orchestrator') openLeaderPicker();
      else openHelper({ node: selected, parentId: leader ? leader.id : '' });
    });
    const subBtn = api.el('button', 'oc-sel-act', 'Add sub-helper');
    subBtn.type = 'button';
    subBtn.addEventListener('click', () => openHelper({ node: null, parentId: selected.id }));
    const discBtn = api.el('button', 'oc-sel-act is-err', 'Disconnect');
    discBtn.type = 'button';
    discBtn.addEventListener('click', async () => {
      try {
        const nodes = (graph.nodes || []).filter((n) => n.id !== selected.id);
        const edges = (graph.edges || []).filter((e) => e.from !== selected.id && e.to !== selected.id);
        state.selectedId = '';
        await saveGraph({ nodes, edges });
        api.toast('Disconnected');
      } catch (e) {
        api.toast(e.message || 'Disconnect failed');
      }
    });
    bar.append(editBtn, subBtn, discBtn);
    foot.appendChild(bar);
  }

  const zoomBar = api.el('div', 'oc-zoom-bar');
  const zOut = api.el('button', 'oc-z-btn', '−');
  zOut.type = 'button';
  zOut.addEventListener('click', () => { state.zoom = Math.max(0.7, +(state.zoom - 0.1).toFixed(2)); paint(); });
  const zLbl = api.el('span', 'oc-z-val', Math.round(state.zoom * 100) + '%');
  const zIn = api.el('button', 'oc-z-btn', '+');
  zIn.type = 'button';
  zIn.addEventListener('click', () => { state.zoom = Math.min(1.3, +(state.zoom + 0.1).toFixed(2)); paint(); });
  const zFit = api.el('button', 'oc-z-fit', 'Fit');
  zFit.type = 'button';
  zFit.addEventListener('click', () => { state.zoom = 1; paint(); });
  zoomBar.append(zOut, zLbl, zIn, zFit);
  foot.appendChild(zoomBar);

  page.appendChild(foot);
  return page;
}
